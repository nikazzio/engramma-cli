//! Points a checkout at the address registered in the archive. The CLI and the
//! app run the same check and the same change.
use crate::{
    Error, Result, archive, archive_push,
    cancellation::Cancellation,
    checkout::{self, Blocked, Problem, display_url},
    config::{self, Config},
    git::Repository,
    log::RunLog,
    picker::{self, Line, Pane},
    style::Style,
};
use std::{path::Path, process::Stdio};

/// Returns None when the checkout already uses the registered address.
fn inspect(
    archive: &Path,
    name: &str,
    repo: &str,
    config: &Config,
    style: &Style,
) -> Result<Option<Blocked>> {
    if !archive::valid_workspace(name) || !archive.join("workspaces").join(name).is_dir() {
        return Err(Error::usage(
            "repair",
            archive::unknown_workspace(archive, name, false)?,
        ));
    }
    let paths = config::workspace_paths()?;
    let notes = archive.join("workspaces").join(name);
    if !config::Workspace::repositories(&notes)?
        .iter()
        .any(|entry| entry.folder == repo)
    {
        return Err(Error::usage(
            "repair",
            format!("Unknown repository: '{repo}' in {name}"),
        ));
    }
    // The manifest comes from the archive. Sync applies the same checks before
    // it uses a folder or an address.
    let profile = crate::profile::ComputerProfile::load(archive, config, style)?;
    let mut validation = crate::project_destinations::validate_selected(
        archive,
        &[name],
        config,
        &paths,
        &profile.agents,
        Some(repo),
    )?;
    if !validation.problems.is_empty() {
        return Err(Error::fail(crate::log::sanitize(
            &validation.problems.join("\n"),
        )));
    }
    let path = config::Workspace::directory(&notes, name, config, &paths)?.join(repo);
    if !path.join(".git").exists() {
        return Err(Error::fail(format!(
            "{name}/{repo} is not cloned. Clone it with eng sync {name} --repo {repo}"
        )));
    }
    Ok(validation.checkouts.remove(&format!("{name}/{repo}")))
}

/// A push address set on its own, for example a fork. Repair leaves it alone.
fn separate_push(blocked: &Blocked) -> Result<Option<String>> {
    Ok(Repository::new(&blocked.path)
        .probe(&["config", "--get-all", "remote.origin.pushurl"])?
        .map(|urls| {
            String::from_utf8_lossy(&urls)
                .lines()
                .map(display_url)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|urls| !urls.is_empty()))
}

fn apply(blocked: &Blocked, cancel: &Cancellation) -> Result<()> {
    let git = Repository::new(&blocked.path);
    // An address change is safe only when both sides are the same project.
    picker::phase("Comparing the history with the registered repository");
    if git.probe(&["rev-parse", "--verify", "HEAD"])?.is_some() {
        let mut fetch = std::process::Command::new("timeout");
        fetch
            .args(["120", "git", "-C"])
            .arg(&blocked.path)
            .args([
                "fetch",
                "--quiet",
                "--no-tags",
                "--",
                &blocked.expected,
                "HEAD",
            ])
            .env("GIT_TERMINAL_PROMPT", "0")
            .env(
                "GIT_SSH_COMMAND",
                "ssh -o BatchMode=yes -o ConnectTimeout=10",
            )
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(socket) = archive_push::agent_socket() {
            fetch.env("SSH_AUTH_SOCK", socket);
        }
        let reached = cancel.run(&mut fetch).is_ok_and(|status| status.success());
        cancel.check()?;
        if !reached {
            return Err(Error::fail(
                "The registered repository cannot be reached. Nothing changed. Check network and access.",
            ));
        }
        if git.probe(&["merge-base", "HEAD", "FETCH_HEAD"])?.is_none() {
            return Err(Error::fail(format!(
                "The two repositories share no history, so this folder may hold another project. Nothing changed. Move {} elsewhere and sync to clone the registered one.",
                config::short(&blocked.path)
            )));
        }
    }
    picker::phase("Updating the address");
    let changed = match &blocked.problem {
        Problem::MissingOrigin => {
            git.probe(&["remote", "add", "origin", "--", &blocked.expected])?
        }
        Problem::DifferentOrigin(_) => {
            git.probe(&["remote", "set-url", "origin", "--", &blocked.expected])?
        }
        _ => None,
    };
    if changed.is_none() || checkout::validate(&blocked.path, &blocked.expected)?.is_some() {
        return Err(Error::fail("Git could not update the origin address."));
    }
    Ok(())
}

fn recorded(
    name: &str,
    repo: &str,
    config: &Config,
    operation: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let mut log = RunLog::start(config);
    log.line("Engramma · repair");
    log.record_scope(&[&format!("{name}/{repo}")]);
    let outcome = operation();
    if let Err(error) = &outcome {
        log.line(&format!("   {}", error.message));
    }
    log.line(&format!(
        "Engramma · repair · result {}",
        outcome.as_ref().err().map_or(0, |error| error.code)
    ));
    outcome
}

fn refuse(blocked: &Blocked, name: &str, repo: &str) -> Error {
    Error::fail(format!(
        "{}. Next step: {}",
        blocked.message(),
        blocked.suggestion(name, repo)
    ))
}

pub(crate) fn run(
    explicit: Option<&str>,
    words: &[&str],
    config: &Config,
    style: &Style,
    json: bool,
) -> Result<()> {
    let mut dry = false;
    let mut names = Vec::new();
    for &word in words {
        match word {
            "-n" | "--dry-run" => dry = true,
            flag if flag.starts_with('-') => {
                return Err(Error::usage("repair", format!("Unknown option: {flag}")));
            }
            name => names.push(name),
        }
    }
    let [name, repo] = names.as_slice() else {
        return Err(Error::usage(
            "repair",
            "Expected a workspace and a repository",
        ));
    };
    let archive = archive::select(explicit)?;
    let _lock = archive::lock(&archive)?;
    if json {
        let mut fields = serde_json::json!({
            "workspace": name, "repo": repo, "current": null, "registered": null,
            "push": null, "changed": false,
        });
        let outcome = inspect(&archive, name, repo, config, style).and_then(|blocked| {
            let Some(blocked) = blocked else {
                return Ok(());
            };
            let [current, registered] = addresses(&blocked);
            fields["current"] = current.1.into();
            fields["registered"] = registered.1.into();
            fields["push"] = separate_push(&blocked)?.into();
            if !blocked.repairable() {
                return Err(refuse(&blocked, name, repo));
            }
            if !dry {
                recorded(name, repo, config, || {
                    apply(&blocked, &Cancellation::new()?)
                })?;
                fields["changed"] = true.into();
            }
            Ok(())
        });
        return crate::output::report("repair", fields, outcome);
    }
    let Some(blocked) = inspect(&archive, name, repo, config, style)? else {
        println!(
            " {} {name}/{repo} already uses the registered address",
            style.ok(style.ok_icon())
        );
        return Ok(());
    };
    if !blocked.repairable() {
        return Err(refuse(&blocked, name, repo));
    }
    for (label, address) in addresses(&blocked) {
        println!(" {label:<12}{address}");
    }
    if let Some(push) = separate_push(&blocked)? {
        println!(
            " {:<12}{push} (set separately, stays as it is)",
            "Push address"
        );
    }
    if dry {
        println!(" Preview only. Run eng repair {name} {repo} to use the registered address.");
        return Ok(());
    }
    recorded(name, repo, config, || {
        apply(&blocked, &Cancellation::new()?)
    })?;
    println!(
        " {} {name}/{repo} uses the registered address\n   next: eng sync {name} --repo {repo}",
        style.ok(style.ok_icon())
    );
    Ok(())
}

pub(crate) fn addresses(blocked: &Blocked) -> [(&'static str, String); 2] {
    [
        (
            "This folder",
            match &blocked.problem {
                Problem::DifferentOrigin(origin) => display_url(origin),
                _ => "no origin".into(),
            },
        ),
        ("Registered", display_url(&blocked.expected)),
    ]
}

/// Asks, repairs and reports in one line. None means that nothing was changed.
pub(crate) fn app(
    archive: &Path,
    name: &str,
    repo: &str,
    tree: Option<&picker::board::Tree>,
    config: &Config,
    style: &Style,
) -> Result<Option<Line>> {
    Ok(app_result(archive, name, repo, tree, config, style)?.map(|(line, _)| line))
}

/// Only a verified origin change resolves a dashboard address finding.
pub(crate) fn app_result(
    archive: &Path,
    name: &str,
    repo: &str,
    tree: Option<&picker::board::Tree>,
    config: &Config,
    style: &Style,
) -> Result<Option<(Line, bool)>> {
    let _scope = picker::scope("Repair", Some(name), Some(repo));
    let Some(blocked) = inspect(archive, name, repo, config, style)? else {
        return Ok(None);
    };
    if !blocked.repairable() {
        return Err(refuse(&blocked, name, repo));
    }
    let mut lines = Vec::new();
    for (label, address) in addresses(&blocked) {
        lines.push((Style::dim as picker::TextStyle, label.to_owned()));
        lines.push((Style::file, address));
    }
    let effect = match separate_push(&blocked)? {
        Some(push) => format!("Fetch from the registered address. Pushes still go to {push}."),
        None => "Use the registered address for future fetches and pushes.".into(),
    };
    let mut panes = [
        Pane {
            title: format!("{name}/{repo} · Git origin"),
            lines,
        },
        Pane {
            title: "Change origin?".into(),
            lines: vec![
                (Style::text, effect),
                (
                    Style::dim,
                    "Engramma checks the project first. Files and commits stay unchanged.".into(),
                ),
            ],
        },
    ];
    if !picker::plan::repair(tree, &panes, Some("Use registered address"), style)? {
        return Ok(None);
    }
    let cancel = Cancellation::new()?;
    let screen = picker::ScanBrowser::with_tree(
        "Repair origin",
        format!("{name}/{repo}"),
        style,
        true,
        tree.cloned(),
    )?;
    let outcome = archive::lock(archive)
        .and_then(|_lock| recorded(name, repo, config, || apply(&blocked, &cancel)));
    drop(screen);
    let repaired = outcome.is_ok();
    let result: Line = match outcome {
        Ok(()) => (
            Style::ok,
            format!(
                "{} {name}/{repo} uses the registered address.",
                style.ok_icon()
            ),
        ),
        Err(error) if error.code == 130 => (Style::warn, "Repair canceled".into()),
        Err(error) => (
            Style::warn,
            format!("{} {}", style.warning_icon(), error.message),
        ),
    };
    if tree.is_some() {
        panes[0].title = format!("{name}/{repo} · Before repair");
        panes[1] = Pane {
            title: "Repair result".into(),
            lines: vec![result.clone()],
        };
        picker::plan::repair(tree, &panes, None, style)?;
    }
    Ok(Some((result, repaired)))
}
