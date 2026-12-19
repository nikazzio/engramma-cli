use crate::{
    Error, Result, archive,
    config::{self, Config},
    git::Repository,
    log::RunLog,
    profile::ComputerProfile,
    project_destinations,
    style::Style,
    workspace_checks::{self, Audit},
    workspace_environment::SshProbes,
};
use serde_json::json;
use std::path::Path;

pub(crate) fn run(
    explicit: Option<&str>,
    args: &[&str],
    config: &Config,
    style: &Style,
    json_output: bool,
) -> Result<()> {
    let refresh = args.contains(&"--refresh");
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
    let mut log = RunLog::start(config);
    let directory = match archive::select(explicit) {
        Ok(directory) => directory,
        Err(error) => {
            log.line("Engramma · check · archive unavailable");
            if json_output {
                let suggestion = "eng init creates a new archive; eng setup <address or directory> links an existing one";
                println!(
                    "{:#}",
                    json!({
                        "format": "engramma.check", "version": 1, "ok": false, "exit_status": 1,
                        "problems": 1, "results": [{
                            "section": "engramma", "detail": null, "repo": null, "status": "problem",
                            "message": error.message, "suggestion": suggestion
                        }], "repos": []
                    })
                );
                return Err(Error::fail(""));
            }
            crate::report::header(
                "check",
                "local check",
                None,
                None,
                config,
                style,
                args.contains(&"-v"),
            );
            let mut audit = crate::workstation::unavailable(
                &error.message,
                config,
                style,
                false,
                workspace_checks::Mode::Check,
            )?;
            crate::report::audit(&audit, style, &mut log, args.contains(&"-v"));
            audit.notice(None, "problem", error.message);
            crate::report::summary(&[audit], style, &mut log, false, args.contains(&"-v"), true);
            return Err(Error::fail(""));
        }
    };
    let dir = directory.as_path();
    let progress = crate::project_progress::Progress::start(config, style, json_output);
    progress.line("check", "archive", 0, 1);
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
    let destinations_ok = groups.iter().all(|(name, _)| *name != "destinations");
    let mut audits = Vec::new();
    let _guard = if refresh {
        Some(archive::lock(dir)?)
    } else {
        None
    };
    if destinations_ok && (check_computer || refresh) {
        audits.push(archive_state(dir, config, refresh, check_computer)?);
        if check_computer {
            let mut audit = crate::workstation::inspect(
                dir,
                config,
                &profile,
                workspace_checks::Mode::Check,
                false,
            )?;
            if crate::project_destinations::agent(&profile.agents, "claude") {
                crate::session::inspect(&mut audit, dir, &config.get("session_start"))?;
            }
            crate::removed_links::check(dir, &mut audit)?;
            audits.push(audit);
        }
    }
    if destinations_ok && names != ["global"] {
        let mut repos = Vec::new();
        if refresh {
            for name in &names {
                repos.extend(config::Workspace::repositories(
                    &dir.join("workspaces").join(name),
                )?);
            }
        }
        let probes = SshProbes::run(repos.iter());
        let inspector = workspace_checks::Inspector {
            archive: dir,
            config,
            paths: &paths,
            agents: &profile.agents,
            probes: &probes,
            mode: workspace_checks::Mode::Check,
            review: None,
        };
        for &name in &names {
            audits.push(inspector.workspace(name, None)?);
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
    let incomplete = "The check is incomplete for this configuration in the Rust build.";
    let pending = audits.iter().any(|audit| {
        audit
            .items
            .iter()
            .any(|notice| notice.status == "incomplete")
    });
    log.line("Engramma · check");
    for (name, problems) in &groups {
        log.line(name);
        for problem in problems {
            log.line(&format!("   problem · {problem}"));
        }
    }
    for audit in &audits {
        log.line(&format!(
            "{} · {}",
            audit.name,
            config::short(&audit.directory)
        ));
        for notice in &audit.items {
            let message = notice.safe_message.as_deref().unwrap_or(&notice.message);
            log.line(&format!("   {} · {message}", notice.status));
        }
    }
    if pending {
        log.line(incomplete);
    }
    let failed = problem_count > 0 || pending;
    progress.clear();
    if json_output {
        let mut results = groups.iter().flat_map(|(section, problems)| problems.iter().map(move |message| {
            json!({"section": section, "detail": null, "repo": null, "status": "problem", "message": message, "suggestion": null})
        })).collect::<Vec<_>>();
        let mut repos = Vec::new();
        for audit in &audits {
            let detail = config::short(&audit.directory);
            results.extend(audit.items.iter().filter(|notice| notice.safe_message.as_deref() != Some("")).map(|notice| {
                json!({
                    "section": audit.name, "detail": detail, "repo": notice.repo,
                    "status": notice.status, "message": style.message(&notice.message), "suggestion": notice.suggestion
                })
            }));
            repos.extend(audit.repos.iter().map(|notice| json!({
                "section": audit.name, "repo": notice.repo, "status": notice.status, "message": style.message(&notice.message)
            })));
        }
        if pending {
            results.push(json!({
                "section": "check", "detail": null, "repo": null, "status": "warning",
                "message": incomplete, "suggestion": null
            }));
        }
        println!(
            "{:#}",
            json!({
                "format": "engramma.check", "version": 1, "ok": !failed, "exit_status": u8::from(failed),
                "problems": problem_count, "results": results, "repos": repos,
            })
        );
    } else {
        let verbose = crate::report::verbose(
            config,
            args.iter().any(|arg| matches!(*arg, "-v" | "--verbose")),
        );
        crate::report::header(
            "check",
            if refresh {
                "check with remote refresh"
            } else {
                "local check"
            },
            Some(dir),
            Some(&profile),
            config,
            style,
            verbose,
        );
        let width = crate::report::width(config);
        if check_computer {
            println!(" THIS COMPUTER");
        }
        for (section, problems) in groups {
            let mut item = Audit {
                mode: workspace_checks::Mode::Check,
                review: None,
                name: section.into(),
                directory: dir.to_owned(),
                items: Vec::new(),
                repos: Vec::new(),
                memory: Vec::new(),
            };
            for problem in problems {
                item.notice(None, "problem", problem);
            }
            audits.push(item);
        }
        if names == ["global"] {
            println!(" global files");
        }
        let mut project_heading = false;
        for audit in &audits {
            if audit.name == "configuration" {
                println!(" AGENTS");
            }
            if available.contains(&audit.name) && !project_heading {
                println!(" WORKSPACE");
                project_heading = true;
            }
            let problems = audit
                .items
                .iter()
                .filter(|item| item.status == "problem")
                .count();
            let warnings = audit
                .items
                .iter()
                .filter(|item| matches!(item.status, "warning" | "local"))
                .count();
            let path = config::short(&audit.directory);
            let outcome = if problems > 0 {
                let detail = format!("  · {problems} to fix ");
                let padding = width
                    .saturating_sub(
                        unicode_width::UnicodeWidthStr::width(path.as_str())
                            + audit.name.len()
                            + detail.len()
                            + 13,
                    )
                    .max(1);
                format!("{detail}{} [ FAIL ]", "·".repeat(padding))
            } else if warnings > 0 {
                format!(
                    "  · {warnings} warning{}",
                    if warnings == 1 { "" } else { "s" }
                )
            } else {
                String::new()
            };
            let header =
                if !verbose && problems == 0 && warnings == 0 && available.contains(&audit.name) {
                    let checks = audit
                        .items
                        .iter()
                        .filter(|item| item.status == "fine")
                        .count();
                    format!(
                        " {} {} {checks} checks ok  {}",
                        style.ok_icon(),
                        audit.name,
                        path
                    )
                } else {
                    format!(" {}  {}{outcome}", audit.name, path)
                };
            println!("{}", style.title(&header));
            if !verbose && check_computer {
                for notice in &audit.items {
                    if notice.status == "info"
                        || (notice.status == "fine" && notice.message.contains("missing, optional"))
                    {
                        println!("   {}", style.message(&notice.message));
                    }
                }
            }
            if verbose || !check_computer {
                for notice in &audit.items {
                    if notice.status == "problem" && !verbose {
                        continue;
                    }
                    let label = notice
                        .repo
                        .as_ref()
                        .map_or_else(String::new, |repo| format!("{repo}: "));
                    let text = format!("     {label}{}", style.message(&notice.message));
                    println!("{}", crate::report::badge(&text, notice.status, width));
                }
            }
        }
        if check_computer && !args.contains(&"global") {
            let missing = available
                .iter()
                .filter(|name| !audits.iter().any(|audit| &audit.name == *name))
                .collect::<Vec<_>>();
            if !missing.is_empty() {
                println!(" not yet on this computer");
                for name in missing {
                    println!("   {name}  {} eng sync {name}", style.arrow());
                }
            }
        }
        if pending {
            eprintln!("{incomplete}");
        }
        crate::report::summary_at(&audits, style, &mut log, false, verbose, failed, width);
    }
    if failed { Err(Error::fail("")) } else { Ok(()) }
}

pub(crate) fn archive_state(
    dir: &Path,
    config: &Config,
    refresh: bool,
    unsaved: bool,
) -> Result<Audit> {
    let git = Repository::new(dir);
    let mut audit = Audit {
        mode: workspace_checks::Mode::Check,
        review: None,
        name: "engramma".into(),
        directory: dir.to_owned(),
        items: Vec::new(),
        repos: Vec::new(),
        memory: Vec::new(),
    };
    if let Some(revision) = git.probe(&["log", "-1", "--format=%h · %cs"])? {
        audit.notice(None, "info", String::from_utf8_lossy(&revision).trim_end());
    }
    workspace_checks::report_lock(&mut audit, None, dir);
    let upstream = git.has_upstream()?;
    if !upstream {
        audit.notice(
            None,
            "info",
            "no remote branch configured for engramma: automatic update not available",
        );
    } else {
        let fetched =
            refresh && git.fetch_archive(config.get("fetch_timeout").parse().unwrap_or(30));
        if refresh && !fetched {
            audit.notice(None, "warning", "git fetch failed: cannot check for engramma updates; using the local copy (check network and SSH key)");
        } else {
            let behind = git.commit_count("HEAD..@{upstream}")?;
            let ahead = git.commit_count("@{upstream}..HEAD")?;
            let remote = if fetched {
                "on the remote"
            } else {
                "in the local Git reference"
            };
            let suffix = if fetched { "" } else { " · last known state" };
            if behind > 0 && ahead > 0 {
                audit.notice(None, "problem", format!("engramma: {} only on this computer and {behind} only {remote}; a rebase is needed{suffix}", plural(ahead, "commit")));
            } else if behind > 0 {
                audit.notice(None, "warning", format!("engramma: {} {remote} to download (eng sync updates the local copy{suffix})", plural(behind, "commit")));
            } else {
                audit.notice(
                    None,
                    "fine",
                    format!("in line with the remote reference{suffix}"),
                );
            }
        }
    }
    if unsaved {
        let changed = git.changed_files()?;
        if changed != 0 {
            let pronoun = if changed == 1 { "it" } else { "them" };
            audit.notice(
                None,
                "local",
                format!(
                    "{} (other computers cannot see {pronoun})",
                    plural(changed, "uncommitted file")
                ),
            );
            let names = archive::workspaces(dir)?;
            for name in names {
                if git
                    .probe(&[
                        "status",
                        "--porcelain",
                        "--",
                        &format!(":(literal)workspaces/{name}"),
                    ])?
                    .is_some_and(|changed| !changed.is_empty())
                {
                    audit.suggest(format!("eng save {name}"));
                    break;
                }
            }
        }
        if upstream {
            let ahead = git.commit_count("@{upstream}..HEAD")?;
            if ahead > 0 {
                audit.notice(
                    None,
                    "local",
                    format!("{} not pushed to the remote", plural(ahead, "commit")),
                );
                audit.suggest(format!(
                    "push engramma: git -C {} push",
                    crate::style::shell_path(dir)
                ));
            }
        }
    }
    Ok(audit)
}

fn plural(count: usize, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}
