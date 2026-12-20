use crate::{
    Result, archive_push,
    config::ProjectRepository,
    git::Repository,
    project_progress::Cancellation,
    workspace_checks::{Audit, Mode},
    workspace_environment::SshProbes,
};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    os::unix::{process::CommandExt, process::ExitStatusExt},
    path::Path,
    process::{Command, Stdio},
};

pub(crate) struct RepoFailure {
    pub(crate) message: String,
    pub(crate) detail: String,
}

impl From<String> for RepoFailure {
    fn from(message: String) -> Self {
        Self {
            message,
            detail: String::new(),
        }
    }
}

pub(crate) fn prepare_repo(
    repo: &ProjectRepository,
    path: &Path,
    probes: &SshProbes,
    cancel: &Cancellation,
) -> std::result::Result<bool, RepoFailure> {
    let cloned = !path.join(".git").exists();
    if !probes.accepted(&repo.url) {
        let message = if cloned {
            "clone skipped: SSH to origin not authenticated"
        } else {
            "fetch skipped: SSH to origin not authenticated"
        };
        return Err(message.to_owned().into());
    }
    if cloned {
        clone_repo(&repo.url, path, cancel)?;
        let git = Repository::new(path);
        let branch = default_branch(&git, repo.branch.as_deref()).map_err(|error| error.message)?;
        if !switch_branch(&git, &branch).map_err(|error| error.message)? {
            return Err(format!("cloned, but git checkout {branch} failed").into());
        }
    } else {
        let mut git = Command::new("timeout");
        git.args(["120", "git", "-C"])
            .arg(path)
            .args(["fetch", "--prune", "--quiet", "origin"]);
        network(git, "git fetch", cancel)?;
    }
    Ok(cloned)
}

fn clone_repo(
    url: &str,
    path: &Path,
    cancel: &Cancellation,
) -> std::result::Result<(), RepoFailure> {
    let failure = || RepoFailure::from(format!("git clone failed ({url})"));
    let parent = path.parent().ok_or_else(failure)?;
    fs::create_dir_all(parent).map_err(|_| failure())?;
    let stage = tempfile::Builder::new()
        .prefix(".engramma-clone-")
        .tempdir_in(parent)
        .map_err(|_| failure())?;
    let clone = stage.path().join("checkout");
    let mut command = Command::new("timeout");
    command
        .args(["600", "git", "clone", "--quiet", "--", url])
        .arg(&clone);
    network(command, "git clone", cancel).map_err(|mut error| {
        error.message = format!("{} ({url})", error.message);
        error
    })?;
    if cancel.stopped() {
        return Err(failure());
    }
    if path
        .symlink_metadata()
        .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    {
        rustix::fs::renameat_with(
            rustix::fs::CWD,
            &clone,
            rustix::fs::CWD,
            path,
            rustix::fs::RenameFlags::NOREPLACE,
        )
        .map_err(|_| failure())?;
    } else if !path.is_symlink()
        && fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none())
    {
        // rename fails if the destination acquired contents during the clone.
        fs::rename(clone, path).map_err(|_| failure())?;
    } else {
        return Err(failure());
    }
    Ok(())
}

fn network(
    mut command: Command,
    label: &str,
    cancel: &Cancellation,
) -> std::result::Result<(), RepoFailure> {
    let failure = || RepoFailure::from(format!("{label} failed"));
    if cancel.stopped() {
        return Err(failure());
    }
    let mut diagnostic = tempfile::tempfile().map_err(|_| failure())?;
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(diagnostic.try_clone().map_err(|_| failure())?)
        .process_group(0);
    let ssh = std::env::var_os("GIT_SSH_COMMAND")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "ssh -o BatchMode=yes -o ConnectTimeout=15".into());
    command.env("GIT_SSH_COMMAND", ssh);
    if let Some(socket) = archive_push::agent_socket() {
        command.env("SSH_AUTH_SOCK", socket);
    }
    let mut child = command.spawn().map_err(|_| failure())?;
    let status = loop {
        let pending = match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => true,
            Err(_) => false,
        };
        if !pending || cancel.stopped() {
            if let Some(pid) = i32::try_from(child.id())
                .ok()
                .and_then(rustix::process::Pid::from_raw)
            {
                let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(failure());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    if status.success() {
        return Ok(());
    }
    let code = status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or_default());
    let offset = diagnostic
        .metadata()
        .map_or(0, |metadata| metadata.len().saturating_sub(8192));
    let mut text = Vec::new();
    if diagnostic.seek(SeekFrom::Start(offset)).is_ok() {
        let _ = diagnostic.take(8192).read_to_end(&mut text);
    }
    let lines = String::from_utf8_lossy(&text);
    let mut lines = lines
        .lines()
        .filter(|line| !line.trim().is_empty())
        .rev()
        .take(3)
        .collect::<Vec<_>>();
    lines.reverse();
    let mut detail = lines.join("\n");
    if code == 124 {
        detail.push_str("\ntimeout: stopped after the maximum time");
    }
    Err(RepoFailure {
        message: format!("{label} failed (exit {code})"),
        detail,
    })
}

fn switch_branch(git: &Repository<'_>, branch: &str) -> Result<bool> {
    let local = format!("refs/heads/{branch}");
    if git
        .probe(&["show-ref", "--verify", "--quiet", &local])?
        .is_some()
    {
        return Ok(quiet(git.command(&["switch", "--quiet", "--", branch])));
    }
    let origin = format!("refs/remotes/origin/{branch}");
    Ok(quiet(git.command(&[
        "switch", "--quiet", "--track", "-c", branch, &origin,
    ])))
}

fn quiet(mut command: Command) -> bool {
    command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn default_branch(git: &Repository<'_>, expected: Option<&str>) -> Result<String> {
    if let Some(expected) = expected {
        return Ok(expected.to_owned());
    }
    let develop = git
        .probe(&[
            "rev-parse",
            "--verify",
            "--quiet",
            "refs/remotes/origin/develop",
        ])?
        .is_some();
    Ok(if develop { "develop" } else { "main" }.into())
}

pub(crate) fn git_text(git: &Repository<'_>, args: &[&str]) -> Result<Option<String>> {
    Ok(git
        .probe(args)?
        .map(|bytes| String::from_utf8_lossy(&bytes).trim_end().to_owned()))
}

pub(crate) fn current_branch(git: &Repository<'_>) -> Result<Option<String>> {
    Ok(git_text(git, &["symbolic-ref", "-q", "HEAD"])?
        .and_then(|branch| branch.strip_prefix("refs/heads/").map(str::to_owned)))
}

pub(crate) fn short_head(git: &Repository<'_>) -> Result<String> {
    Ok(git_text(git, &["rev-parse", "--short=7", "HEAD"])?.unwrap_or_default())
}

pub(crate) fn finished(git: &Repository<'_>, branch: &str, default: &str) -> Result<bool> {
    let local = format!("refs/heads/{branch}");
    let track = git_text(git, &["for-each-ref", "--format=%(upstream:track)", &local])?;
    if track.as_deref() == Some("[gone]") {
        return Ok(true);
    }
    Ok(git
        .probe(&[
            "merge-base",
            "--is-ancestor",
            &local,
            &format!("refs/remotes/origin/{default}"),
        ])?
        .is_some())
}

pub(crate) fn align(
    audit: &mut Audit,
    repo: &ProjectRepository,
    path: &Path,
    stage: &dyn Fn(&str, &str),
) -> Result<Option<String>> {
    let git = Repository::new(path);
    let name = Some(repo.folder.as_str());
    let Some(status) = git.probe(&["status", "--porcelain"])? else {
        audit.notice(name, "problem", "cannot read Git status: update skipped");
        return Ok(None);
    };
    if !status.is_empty() {
        audit.notice(
            name,
            "local",
            "files with uncommitted changes: update skipped",
        );
        return Ok(None);
    }
    let before = short_head(&git)?;
    let Some(branch) = current_branch(&git)? else {
        audit.notice(
            name,
            "skipped",
            format!("detached HEAD @ {before}: checkout left on the current commit"),
        );
        return Ok(None);
    };
    let default = default_branch(&git, repo.branch.as_deref())?;
    if branch != default && !finished(&git, &branch, &default)? {
        audit.notice(
            name,
            "local",
            format!("branch {branch} still in progress: update skipped"),
        );
        return Ok(None);
    }
    if audit.mode == Mode::Dry {
        audit.notice(
            name,
            "planned",
            format!("checkout {default} + merge --ff-only origin/{default}"),
        );
        return Ok(None);
    }
    if branch != default && !switch_branch(&git, &default)? {
        audit.notice(name, "problem", format!("git checkout {default} failed"));
        return Ok(None);
    }
    let origin = format!("refs/remotes/origin/{default}");
    stage(
        &repo.folder,
        &format!("{} › {} › git merge --ff-only", audit.name, repo.folder),
    );
    if !quiet(git.command(&["merge", "--ff-only", "--quiet", &origin])) {
        audit.notice(
            name,
            "problem",
            format!(
                "local and remote {default} have different commits: cannot update automatically"
            ),
        );
        return Ok(None);
    }
    let after = short_head(&git)?;
    if branch != default {
        let local = format!("refs/heads/{branch}");
        let merged = git
            .probe(&["merge-base", "--is-ancestor", &local, &origin])?
            .is_some();
        let reason = if merged {
            format!("merged into {default}")
        } else {
            "removed from the remote".into()
        };
        audit.notice(
            name,
            "done",
            format!("{branch} → {default} @ {after} · {branch} {reason}"),
        );
    } else if before != after {
        audit.notice(name, "done", format!("{default} {before} → {after}"));
    } else {
        audit.notice(name, "current", "already up to date");
    }
    Ok(Some(default))
}
