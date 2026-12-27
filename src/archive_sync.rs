use crate::{
    Error, Result, archive_push,
    config::{self, Config},
    git::Repository,
    hooks,
    log::RunLog,
    memory_report::{MemoryReport, Transfer},
};
use std::{os::unix::process::CommandExt, path::Path, process::Stdio};

pub(crate) fn receive(
    archive: &Path,
    config: &Config,
    log: &mut RunLog,
    memory: &mut MemoryReport,
    activity: &crate::activity::Activity<'_>,
    cancel: &crate::cancellation::Cancellation,
    structured: bool,
) -> Result<bool> {
    let git = Repository::new(archive);
    let message = |line: &str| {
        if crate::picker::in_app() {
            // The app reports the outcome on its own screen.
        } else if structured {
            eprintln!("{line}");
        } else {
            println!("{line}");
        }
    };
    cancel.check()?;
    if crate::save::remove_stale_index_lock(archive) {
        message(&format!(
            " git lock left by an interrupted operation: removed ({})",
            config::short(&archive.join(".git/index.lock"))
        ));
    }
    if !git.has_upstream()? || config::variable("ENGRAMMA_UPDATED").is_some() {
        return Ok(false);
    }
    if !activity.during("archive", |detail| {
        detail("git fetch");
        git.fetch_archive(config.get("fetch_timeout").parse().unwrap_or(30), cancel)
    })? {
        message(
            " git fetch failed: cannot check for engramma updates; using the local copy (check network and SSH key)",
        );
        log.line("   Git · archive fetch failed");
        return Ok(false);
    }
    cancel.check()?;
    let pending = git.commit_count("HEAD..@{upstream}")?;
    if pending == 0 {
        return Ok(true);
    }
    crate::archive_format::incoming(&git)?;
    let previous = git.read(&["rev-parse", "HEAD"])?;
    let previous = String::from_utf8_lossy(&previous);
    cancel.check()?;
    let mut merge = git.command(&[
        "merge",
        "--ff-only",
        "--no-overwrite-ignore",
        "--quiet",
        "@{upstream}",
    ]);
    if structured {
        merge.stdout(Stdio::null());
    }
    let status = merge.process_group(0).stderr(Stdio::null()).status()?;
    if status.success() {
        memory.between(
            log,
            archive,
            Transfer::Received,
            &[previous.trim_end(), "HEAD"],
            "",
        );
        let upstream = git.read(&["rev-parse", "--abbrev-ref", "@{upstream}"])?;
        message(&format!(
            " engramma: fast-forward of {pending} commit{} from {}",
            if pending == 1 { "" } else { "s" },
            String::from_utf8_lossy(&upstream).trim_end()
        ));
        message(&format!(
            " fast-forward of {pending} commit{} from upstream",
            if pending == 1 { "" } else { "s" }
        ));
    } else {
        memory.between(
            log,
            archive,
            Transfer::BlockedReceive,
            &["HEAD...@{upstream}"],
            "remote update not applied",
        );
        message(&format!(
            " engramma: {pending} commit{} on the remote not applied; git could not update the local copy",
            if pending == 1 { "" } else { "s" }
        ));
    }
    Ok(true)
}

pub(crate) struct Selection<'a> {
    pub(crate) archive: &'a Path,
    pub(crate) shared: bool,
    pub(crate) workspaces: &'a [&'a str],
    pub(crate) repo: Option<&'a str>,
    pub(crate) claude_memory: bool,
}

#[derive(Default)]
pub(crate) struct SendProgress {
    pub(crate) staged: bool,
    pub(crate) push_started: bool,
    pub(crate) push_confirmed: bool,
    pub(crate) push_verified: bool,
    pub(crate) push_failed: bool,
    pub(crate) retry_stamp: Option<String>,
    pub(crate) structured: bool,
    pub(crate) defer_output: bool,
    pub(crate) messages: Vec<String>,
    /// Why some parts have no commit.
    pub(crate) refused: Vec<String>,
    /// Why the commits did not reach the remote.
    pub(crate) unsent: Option<String>,
}

impl SendProgress {
    fn message(&mut self, message: String, log: &mut RunLog) {
        log.line(&message);
        if self.defer_output {
            self.messages.push(message);
        } else {
            println!("{message}");
        }
    }
}

/// A merge that Git still waits for, with or without files to correct.
pub(crate) fn merging(git: &Repository<'_>) -> Result<bool> {
    Ok(!git.read(&["ls-files", "-u"])?.is_empty()
        || git
            .probe(&["rev-parse", "-q", "--verify", "MERGE_HEAD"])?
            .is_some())
}

pub(crate) fn send(
    selection: Selection<'_>,
    fetched: bool,
    log: &mut RunLog,
    memory: &mut MemoryReport,
    activity: &crate::activity::Activity<'_>,
    cancel: &crate::cancellation::Cancellation,
    progress: &mut SendProgress,
) -> Result<()> {
    let archive = selection.archive;
    let git = Repository::new(archive);
    if git.root()?.as_deref() != Some(archive) {
        return Ok(());
    }
    let mut paths = Vec::new();
    let selected = selection.repo;
    for name in selection.workspaces {
        if !selection.claude_memory && memory.excluded_worktree(log, archive, name, selected) {
            progress.message(
                format!(
                    " Claude memory excluded from the save of {name}{}",
                    selected.map_or_else(String::new, |repo| format!("/{repo}"))
                ),
                log,
            );
        }
        let base = format!("workspaces/{name}");
        if let Some(repo) = selected {
            for path in [
                format!("{base}/repo-notes/{repo}.md"),
                format!("{base}/repo-files/{repo}"),
                format!("{base}/skills/{repo}"),
                format!("{base}/memory/{repo}"),
            ]
            .into_iter()
            .take(if selection.claude_memory { 4 } else { 3 })
            {
                let spec = format!(":(top,literal){path}");
                // Git warns when scanning for untracked files under an absent
                // directory. Still check the index for tracked deletions.
                let mut status = vec!["status", "--porcelain"];
                if let Some(parent) = Path::new(&path).parent()
                    && !archive.join(parent).try_exists()?
                {
                    status.push("--untracked-files=no");
                }
                status.extend(["--", &spec]);
                if !git.read(&status)?.is_empty() {
                    paths.push(spec);
                }
            }
        } else {
            paths.push(base.clone());
            if !selection.claude_memory {
                paths.push(format!(":(exclude,literal){base}/memory"));
            }
        }
    }
    if merging(&git)? {
        return Err(Error::fail(
            "Pending merge in the archive: complete it before running eng sync again",
        ));
    }
    // One commit each: a file that the secret check refuses in one part does not
    // hold the other.
    let mut refused = Vec::new();
    if selection.shared {
        let paths = crate::archive::shared_paths(archive)?;
        let part = ("shared files", "Update shared files");
        refused.extend(save(
            &selection, part, &paths, log, memory, cancel, progress,
        )?);
    }
    let part = ("workspace context", "Update workspace context");
    refused.extend(save(
        &selection, part, &paths, log, memory, cancel, progress,
    )?);
    let sent = push(
        &git, archive, fetched, log, memory, activity, cancel, progress,
    );
    progress.unsent = sent.err().map(|error| error.message);
    cancel.check()?;
    progress.refused = refused;
    let reasons = progress.refused.iter().chain(&progress.unsent);
    let reasons = reasons.cloned().collect::<Vec<_>>();
    if reasons.is_empty() {
        Ok(())
    } else {
        Err(Error::fail(reasons.join("\n")))
    }
}

/// Commits one part of the archive. Returns why Git refused it, if it did.
fn save(
    selection: &Selection<'_>,
    (name, message): (&str, &str),
    paths: &[String],
    log: &mut RunLog,
    memory: &mut MemoryReport,
    cancel: &crate::cancellation::Cancellation,
    progress: &mut SendProgress,
) -> Result<Option<String>> {
    if paths.is_empty() {
        return Ok(None);
    }
    let archive = selection.archive;
    let git = Repository::new(archive);
    let paths = paths.iter().map(String::as_str).collect::<Vec<_>>();
    let mut status = vec!["status", "--porcelain", "--"];
    status.extend_from_slice(&paths);
    if git.read(&status)?.is_empty() {
        return Ok(None);
    }
    let previous = git
        .probe(&["rev-parse", "--verify", "HEAD"])?
        .map(|bytes| String::from_utf8_lossy(&bytes).trim_end().to_owned())
        .or_else(|| archive_push::empty_tree(&git));
    cancel.check()?;
    if crate::archive::stage(&git, &paths, progress.structured).is_err() {
        return Ok(Some(format!(
            "Cannot stage {name}: check the archive status"
        )));
    }
    progress.staged = true;
    cancel.check()?;
    if let Err(error) = hooks::commit(&git, message, &paths, progress.structured) {
        cancel.check()?;
        // Outside the app and JSON, Git has already printed the reason.
        let reason = if error.message.is_empty() {
            "check the archive status"
        } else {
            &error.message
        };
        return Ok(Some(format!("Cannot commit {name}: {reason}")));
    }
    progress.staged = false;
    if let Some(previous) = previous {
        memory.between(log, archive, Transfer::Saved, &[&previous, "HEAD"], "");
    }
    progress.message(format!(" Saved on this computer: {name}"), log);
    Ok(None)
}

#[allow(clippy::too_many_arguments)]
fn push(
    git: &Repository<'_>,
    archive: &Path,
    fetched: bool,
    log: &mut RunLog,
    memory: &mut MemoryReport,
    activity: &crate::activity::Activity<'_>,
    cancel: &crate::cancellation::Cancellation,
    progress: &mut SendProgress,
) -> Result<()> {
    if !git.has_upstream()? {
        progress.message(
            " No remote configured: the archive stays on this computer".into(),
            log,
        );
        return Ok(());
    }
    if !fetched {
        return Err(Error::fail(
            "Archive kept on this computer: receive and push not confirmed. Retry with eng sync",
        ));
    }
    if git.commit_count("HEAD..@{upstream}")? > 0 {
        return Err(Error::fail(format!(
            "Both sides changed: nothing was sent, your version is saved here. Align them with: {} and then sync again",
            crate::check::archive::align(archive)
        )));
    }
    let ahead = git.commit_count("@{upstream}..HEAD")?;
    if ahead > 0 {
        cancel.check()?;
        progress.retry_stamp = archive_push::retry_stamp(archive).ok();
        progress.push_started = true;
        let push = activity.during("archive", |detail| {
            detail("git push");
            archive_push::push(archive, log, memory, cancel)
        })?;
        progress.push_verified = push.confirmed;
        progress.push_failed = !push.success;
        if !push.success {
            progress.retry_stamp = progress.retry_stamp.take().filter(|stamp| {
                archive_push::retry_stamp(archive)
                    .as_ref()
                    .is_ok_and(|current| current == stamp)
            });
            return Err(Error::fail(if progress.retry_stamp.is_some() {
                "Archive push failed. Local commits were kept. Send them again with eng save --push-only."
            } else {
                "Archive push failed. Local commits were kept. Check the Git push destination before retrying."
            }));
        }
        progress.push_confirmed = true;
        progress.message(
            format!(
                " {ahead} archive commit{} pushed",
                if ahead == 1 { "" } else { "s" }
            ),
            log,
        );
    }
    Ok(())
}
