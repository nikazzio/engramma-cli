//! What a sync would receive, save and send for the checked part of the archive.
use super::CheckAction;
use crate::{
    Result, archive,
    archive_overview::{OTHER, Overview, in_repo},
    cancellation::Cancellation,
    config::{self, Config, Workspace},
    git::Repository,
    report::plural,
    style::shell_path,
    workspace_checks::{Audit, AuditScope, Fix, Mode, Notice, Status, report_lock},
};
use std::path::Path;

/// Part of the archive covered by a check, with the sync that covers the same.
#[derive(Clone, Copy)]
pub(crate) enum Part<'a> {
    Everything,
    /// Workspaces, or the shared settings alone.
    Named(&'a [&'a str], Option<&'a str>),
    /// Programs install from the lists: only what arrives matters.
    Tools,
}

impl Part<'_> {
    fn sync(self) -> String {
        match self {
            Self::Everything => "eng sync".into(),
            Self::Named(names, Some(repo)) => format!("eng sync {} --repo {repo}", names.join(" ")),
            Self::Named(names, None) => format!("eng sync {}", names.join(" ")),
            Self::Tools => "eng sync tools".into(),
        }
    }
}

/// `Overview` leaves out the Claude memory when this computer does not sync it.
pub(crate) fn inspect(
    dir: &Path,
    config: &Config,
    refresh: Option<&Cancellation>,
    part: Part<'_>,
    claude_memory: bool,
    actions: Option<&mut Vec<CheckAction>>,
) -> Result<Audit> {
    let git = Repository::new(dir);
    let everything = matches!(part, Part::Everything);
    let mut audit = Audit {
        scope: AuditScope::Archive,
        mode: Mode::Check,
        name: if everything { "engramma" } else { "archive" }.into(),
        directory: dir.to_owned(),
        items: Vec::new(),
        repos: Vec::new(),
        memory: Vec::new(),
    };
    if everything && let Some(revision) = git.probe(&["log", "-1", "--format=%h · %cs"])? {
        audit.notice(
            None,
            Status::Info,
            String::from_utf8_lossy(&revision).trim_end(),
        );
    }
    report_lock(&mut audit, None, dir);
    let upstream = git.has_upstream()?;
    let fetched = match refresh.filter(|_| upstream) {
        // Another operation may hold the archive. Its state is then the last known one.
        Some(cancel) => match archive::lock(dir) {
            Ok(_lock) => {
                git.fetch_archive(config.get("fetch_timeout").parse().unwrap_or(30), cancel)?
            }
            Err(_) => false,
        },
        None => false,
    };
    let overview = Overview::load(dir, claude_memory)?;
    let suffix = if fetched { "" } else { " · last known state" };
    let sync = |message: String, owner: Option<&str>, command: String| {
        let mut item = Notice::new(None, Status::Planned, message);
        item.fix = Some(Fix::Sync);
        item.owner = owner.map(str::to_owned);
        item.suggestion = Some(command);
        item
    };
    let (ahead, behind) = overview
        .branch
        .as_ref()
        .map_or((0, 0), |branch| (branch.ahead, branch.behind));
    let known = if upstream && behind > 0 {
        crate::archive_format::incoming(&git)
    } else {
        Ok(())
    };
    if !upstream {
        audit.items.push(Notice::no_upstream());
    } else if let Err(error) = known {
        // The message says what to do: only a newer format needs an update.
        audit.notice(None, Status::Problem, error.message);
    } else if refresh.is_some() && !fetched {
        audit.notice(None, Status::Warning, "git fetch failed: the archive was not compared with its remote (check network and SSH key)");
    } else if behind > 0 && ahead > 0 {
        audit.notice(
            None,
            Status::Problem,
            format!(
                "{} only on this computer and {behind} only on the remote: align them, then run {}{suffix}",
                plural(ahead, "commit"),
                part.sync()
            ),
        );
        audit.suggest_command(align(dir));
    } else if behind > 0 {
        let message = format!("{} to receive{suffix}", plural(behind, "commit"));
        audit.items.push(sync(message, None, part.sync()));
    } else {
        audit.notice(
            None,
            Status::Fine,
            format!("in line with the remote reference{suffix}"),
        );
    }
    if matches!(part, Part::Tools) {
        return Ok(audit);
    }
    let paths = config::workspace_paths()?;
    for (area, files) in &overview.local {
        let count = match part {
            Part::Named(names, _) if !names.contains(&area.as_str()) => continue,
            Part::Named(_, Some(repo)) => files
                .iter()
                .filter(|file| in_repo(&file.path, area, repo))
                .count(),
            _ => files.len(),
        };
        if count == 0 {
            continue;
        }
        let files = plural(count, "file");
        // Its name could change the meaning of a command to copy.
        if !archive::valid_workspace(area) {
            audit.notice(
                None,
                Status::Problem,
                format!(
                    "{files} in a workspace with an invalid name: {}",
                    crate::log::sanitize(area)
                ),
            );
            continue;
        }
        if area == OTHER {
            audit.notice(
                None,
                Status::Local,
                format!("{files} outside the workspaces and the shared settings: sync leaves them, commit them with Git"),
            );
            audit.suggest_command(format!("git -C {} status", shell_path(dir)));
            continue;
        }
        let message = if upstream {
            format!("{area}: {files} to save and send")
        } else {
            format!("{area}: {files} to save")
        };
        let present = !everything
            || area == "shared"
            || Workspace::directory(&dir.join("workspaces").join(area), area, config, &paths)
                .is_ok_and(|directory| directory.is_dir());
        if present {
            let command = match part {
                Part::Named(_, Some(_)) => part.sync(),
                _ => format!("eng sync {area}"),
            };
            audit.items.push(sync(message, Some(area), command));
        } else {
            // The complete sync leaves out a workspace without a folder here.
            audit.notice(None, Status::Local, message);
            audit.suggest_command(format!("eng save {area}"));
        }
    }
    if ahead > 0 && behind == 0 {
        let message = format!("{} to send", plural(ahead, "commit"));
        audit.items.push(sync(message, None, part.sync()));
        if let Some(list) = actions
            && let Some(run) = crate::log::RecordedRetry::matching(dir)
        {
            list.push(CheckAction::Retry(run));
        }
    }
    Ok(audit)
}

/// Puts the commits of this computer after those of the remote. Git stops, and
/// changes nothing, when it cannot combine them alone.
pub(crate) fn align(dir: &Path) -> String {
    format!("git -C {} pull --rebase --autostash", shell_path(dir))
}
