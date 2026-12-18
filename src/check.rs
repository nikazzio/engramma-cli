use crate::{
    Error, Result, archive,
    config::{self, Config},
    global_settings,
    json_merge::{Kind, Mode},
    profile::ComputerProfile,
    project_destinations,
    style::Style,
    workspace_checks,
};
use serde_json::json;
use std::path::Path;

pub(crate) fn run(
    dir: &Path,
    args: &[&str],
    config: &Config,
    style: &Style,
    json_output: bool,
) -> Result<()> {
    let check_computer = args.iter().all(|arg| arg.starts_with('-')) || args.contains(&"global");
    let mut names = Vec::new();
    for &arg in args {
        match arg {
            "--refresh" | "-v" | "--verbose" => {}
            "--" => return Err(Error::usage("check", "Unexpected --")),
            flag if flag.starts_with('-') => {
                return Err(Error::usage("check", format!("Unknown option: {flag}")));
            }
            name => names.push(name),
        }
    }
    let profile = ComputerProfile::load(dir, config, style)?;
    let available = archive::workspaces(dir)?;
    if names.contains(&"global") && names.len() != 1 {
        return Err(Error::usage(
            "check",
            "global must be used alone: eng check global",
        ));
    }
    for &name in &names {
        if name != "global"
            && (!archive::valid_workspace(name) || !available.iter().any(|entry| entry == name))
        {
            let available = if available.is_empty() {
                "none".into()
            } else {
                available.join(" ")
            };
            return Err(Error::usage(
                "check",
                format!("Unknown workspace: '{name}' (available: {available})"),
            ));
        }
    }
    let paths = if names == ["global"] {
        config::WorkspacePaths::new()
    } else {
        config::workspace_paths()?
    };
    if names.is_empty() {
        for name in &available {
            let manifest = dir.join("workspaces").join(name);
            if config::Workspace::directory(&manifest, name, config, &paths)?.is_dir() {
                names.push(name);
            }
        }
    }
    let mut groups = Vec::new();
    if !names.is_empty() && names != ["global"] {
        let problems =
            project_destinations::validate(dir, &names, config, &paths, &profile.agents)?;
        if !problems.is_empty() {
            groups.push(("destinations", problems));
        }
    }
    if check_computer && groups.is_empty() {
        let mut problems = Vec::new();
        for outcome in global_settings::reconcile(dir, &profile, Mode::Dry, false)? {
            let source = outcome.source;
            match outcome.events {
                Err(error) => problems.push(format!(
                    "{source}: settings merge failed ({}). Try again with eng setup",
                    error.message
                )),
                Ok(events) => {
                    for event in events {
                        let message = match event.kind {
                            Kind::Applied => {
                                format!("{source} {} ← engramma, to apply", event.path)
                            }
                            Kind::Adopted => {
                                format!("{source} {} → engramma, to adopt", event.path)
                            }
                            Kind::Conflict => {
                                format!("{source} {}: changed on both sides", event.path)
                            }
                            Kind::Invalid | Kind::Blocked => format!("{source}: {}", event.detail),
                        };
                        problems.push(message);
                    }
                }
            }
        }
        if !problems.is_empty() {
            groups.push(("configuration", problems));
        }
    }
    let mut audits = Vec::new();
    if groups.iter().all(|(name, _)| *name != "destinations") && names != ["global"] {
        for name in names {
            audits.push(workspace_checks::inspect(
                dir,
                name,
                config,
                &paths,
                &profile.agents,
            )?);
        }
    }
    let problem_count = groups
        .iter()
        .map(|(_, problems)| problems.len())
        .sum::<usize>()
        + audits
            .iter()
            .flat_map(|audit| &audit.items)
            .filter(|notice| notice.status == "problem")
            .count();
    if problem_count > 0 {
        if json_output {
            let mut results = groups.iter().flat_map(|(section, problems)| problems.iter().map(move |message| {
                json!({"section": section, "detail": null, "repo": null, "status": "problem", "message": message, "suggestion": null})
            })).collect::<Vec<_>>();
            let mut repos = Vec::new();
            for audit in audits {
                let detail = config::short(&audit.directory);
                results.extend(audit.items.iter().map(|notice| {
                    json!({
                        "section": audit.name, "detail": detail, "repo": notice.repo,
                        "status": notice.status, "message": notice.message, "suggestion": null
                    })
                }));
                repos.extend(audit.repos.iter().map(|notice| json!({
                    "section": audit.name, "repo": notice.repo, "status": notice.status, "message": notice.message
                })));
            }
            println!(
                "{:#}",
                json!({
                    "format": "engramma.check", "version": 1, "ok": false, "exit_status": 1,
                    "problems": problem_count, "results": results, "repos": repos,
                })
            );
        } else {
            for (section, problems) in groups {
                eprintln!(" {}", style.title(section));
                for problem in problems {
                    eprintln!("   {} {problem}", style.error("✗"));
                }
            }
            for audit in audits {
                eprintln!(
                    " {}  {}",
                    style.title(&audit.name),
                    style.dim(&config::short(&audit.directory))
                );
                for notice in audit
                    .items
                    .into_iter()
                    .filter(|notice| notice.status != "fine")
                {
                    if notice.status == "problem" {
                        eprintln!("   {} {}", style.error("✗"), notice.message);
                    } else {
                        let label = notice
                            .repo
                            .map_or_else(String::new, |repo| format!("{repo}: "));
                        println!("   {} {label}{}", style.warning(), notice.message);
                    }
                }
            }
        }
        return Err(Error::fail(""));
    }
    Err(Error::fail(
        "The remaining checks are not yet available in the Rust build.",
    ))
}
