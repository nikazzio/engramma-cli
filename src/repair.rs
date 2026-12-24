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
fn inspect(archive: &Path, name: &str, repo: &str, config: &Config) -> Result<Option<Blocked>> {
    if !archive::valid_workspace(name) || !archive.join("workspaces").join(name).is_dir() {
        return Err(Error::usage(
            "repair",
            archive::unknown_workspace(archive, name, false)?,
        ));
    }
    let paths = config::workspace_paths()?;
    let work =
        config::Workspace::read(&archive.join("workspaces").join(name), name, config, &paths)?;
    let entry = work
        .repos
        .iter()
        .find(|entry| entry.folder == repo)
        .ok_or_else(|| Error::usage("repair", format!("Unknown repository: '{repo}' in {name}")))?;
    let path = work.directory.join(&entry.folder);
    if !path.join(".git").exists() {
        return Err(Error::fail(format!(
            "{name}/{repo} is not cloned. Clone it with eng sync {name} --repo {repo}"
        )));
    }
    Ok(
        checkout::validate(&path, &entry.url)?.map(|problem| Blocked {
            path,
            expected: entry.url.clone(),
            problem,
        }),
    )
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
    let Some(blocked) = inspect(&archive, name, repo, config)? else {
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
    config: &Config,
    style: &Style,
) -> Result<Option<Line>> {
    let _scope = picker::scope("Repair", Some(name), Some(repo));
    let Some(blocked) = inspect(archive, name, repo, config)? else {
        return Ok(None);
    };
    if !blocked.repairable() {
        return Err(refuse(&blocked, name, repo));
    }
    let mut lines = addresses(&blocked)
        .into_iter()
        .map(|(label, address)| {
            (
                Style::text as picker::TextStyle,
                format!("{label:<13}{address}"),
            )
        })
        .collect::<Vec<_>>();
    lines.push((Style::text, String::new()));
    lines.push((
        Style::text,
        "The folder will fetch from and push to the registered address. Files, branches and commits stay as they are.".into(),
    ));
    lines.push((
        Style::text,
        "Engramma first verifies that both addresses hold the same project.".into(),
    ));
    let panes = [Pane {
        title: format!("Use the registered address for {name}/{repo}"),
        lines,
    }];
    if !picker::plan::confirm("Repair origin", &panes, "Use registered address", style)? {
        return Ok(None);
    }
    let cancel = Cancellation::new()?;
    let screen = picker::ScanBrowser::open("Repair origin", "One checkout".into(), style, true)?;
    let outcome = archive::lock(archive)
        .and_then(|_lock| recorded(name, repo, config, || apply(&blocked, &cancel)));
    drop(screen);
    Ok(Some(match outcome {
        Ok(()) => (
            Style::ok,
            format!(
                "{} {name}/{repo} uses the registered address. Sync can update it now.",
                style.ok_icon()
            ),
        ),
        Err(error) if error.code == 130 => (Style::warn, "Repair canceled".into()),
        Err(error) => (
            Style::warn,
            format!("{} {}", style.warning_icon(), error.message),
        ),
    }))
}
