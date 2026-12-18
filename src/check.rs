use crate::{
    Error, Result, archive,
    config::{self, Config},
    profile::ComputerProfile,
    project_destinations,
    style::Style,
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
    if names.is_empty() {
        let paths = config::workspace_paths()?;
        for name in &available {
            let manifest = dir.join("workspaces").join(name);
            if config::Workspace::directory(&manifest, name, config, &paths)?.is_dir() {
                names.push(name);
            }
        }
    }
    if !names.is_empty() && names != ["global"] {
        let problems = project_destinations::validate(dir, &names, config, &profile.agents)?;
        if !problems.is_empty() {
            if json_output {
                let results = problems
                    .iter()
                    .map(|message| {
                        json!({
                            "section": "destinations",
                            "detail": null,
                            "repo": null,
                            "status": "problem",
                            "message": message,
                            "suggestion": null
                        })
                    })
                    .collect::<Vec<_>>();
                println!(
                    "{:#}",
                    json!({
                        "format": "engramma.check",
                        "version": 1,
                        "ok": false,
                        "exit_status": 1,
                        "problems": problems.len(),
                        "results": results,
                        "repos": [],
                    })
                );
            } else {
                eprintln!(" {}", style.title("destinations"));
                for problem in problems {
                    eprintln!("   {} {problem}", style.error("✗"));
                }
            }
            return Err(Error::fail(""));
        }
    }
    Err(Error::fail(
        "The remaining checks are not yet available in the Rust build.",
    ))
}
