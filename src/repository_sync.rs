use crate::{
    Result, archive_push,
    config::ProjectRepository,
    git::Repository,
    workspace_checks::{Audit, Mode},
    workspace_environment::SshProbes,
};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};

pub(crate) fn prepare_repo(
    repo: &ProjectRepository,
    path: &Path,
    probes: &SshProbes,
) -> std::result::Result<bool, String> {
    let cloned = !path.join(".git").exists();
    if !probes.accepted(&repo.url) {
        return Err(if cloned {
            "clone skipped: SSH to origin not authenticated"
        } else {
            "fetch skipped: SSH to origin not authenticated"
        }
        .into());
    }
    let success = if cloned {
        clone_repo(&repo.url, path)
    } else {
        let mut git = Command::new("timeout");
        git.args(["120", "git", "-C"])
            .arg(path)
            .args(["fetch", "--prune", "--quiet", "origin"]);
        network(git)
    };
    if !success {
        return Err(if cloned {
            "git clone failed"
        } else {
            "git fetch failed: leaving it untouched"
        }
        .into());
    }
    if cloned {
        let git = Repository::new(path);
        let branch = default_branch(&git, repo.branch.as_deref()).map_err(|error| error.message)?;
        if !quiet(git.command(&["checkout", "--quiet", &branch])) {
            return Err(format!("cloned, but git checkout {branch} failed"));
        }
    }
    Ok(cloned)
}

fn clone_repo(url: &str, path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    if fs::create_dir_all(parent).is_err() {
        return false;
    }
    let Ok(stage) = tempfile::Builder::new()
        .prefix(".engramma-clone-")
        .tempdir_in(parent)
    else {
        return false;
    };
    let clone = stage.path().join("checkout");
    let mut command = Command::new("timeout");
    command
        .args(["600", "git", "clone", "--quiet", "--", url])
        .arg(&clone);
    if !network(command) {
        return false;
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
        .is_ok()
    } else if !path.is_symlink()
        && fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none())
    {
        // A directory that acquired contents while cloning cannot be replaced by rename.
        fs::rename(clone, path).is_ok()
    } else {
        false
    }
}

fn network(mut command: Command) -> bool {
    command
        .env(
            "GIT_SSH_COMMAND",
            "ssh -o BatchMode=yes -o ConnectTimeout=10",
        )
        .env("GIT_TERMINAL_PROMPT", "0");
    if let Some(socket) = archive_push::agent_socket() {
        command.env("SSH_AUTH_SOCK", socket);
    }
    quiet(command)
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

fn git_text(git: &Repository<'_>, args: &[&str]) -> Result<Option<String>> {
    Ok(git
        .probe(args)?
        .map(|bytes| String::from_utf8_lossy(&bytes).trim_end().to_owned()))
}

pub(crate) fn current_branch(git: &Repository<'_>) -> Result<Option<String>> {
    git_text(git, &["symbolic-ref", "-q", "--short", "HEAD"])
}

pub(crate) fn short_head(git: &Repository<'_>) -> Result<String> {
    Ok(git_text(git, &["rev-parse", "--short=7", "HEAD"])?.unwrap_or_default())
}

fn finished(git: &Repository<'_>, branch: &str, default: &str) -> Result<bool> {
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
    prune: bool,
) -> Result<()> {
    let git = Repository::new(path);
    let name = Some(repo.folder.as_str());
    let Some(status) = git.probe(&["status", "--porcelain"])? else {
        audit.notice(name, "problem", "cannot read Git status: update skipped");
        return Ok(());
    };
    if !status.is_empty() {
        audit.notice(
            name,
            "local",
            "files with uncommitted changes: update skipped",
        );
        return Ok(());
    }
    let before = short_head(&git)?;
    let Some(branch) = current_branch(&git)? else {
        audit.notice(
            name,
            "skipped",
            format!("detached HEAD @ {before}: checkout left on the current commit"),
        );
        return Ok(());
    };
    let default = default_branch(&git, repo.branch.as_deref())?;
    if branch != default && !finished(&git, &branch, &default)? {
        audit.notice(
            name,
            "local",
            format!("branch {branch} still in progress: update skipped"),
        );
        return Ok(());
    }
    if audit.mode == Mode::Dry {
        audit.notice(
            name,
            "planned",
            format!("checkout {default} + merge --ff-only origin/{default}"),
        );
        return Ok(());
    }
    if branch != default && !quiet(git.command(&["checkout", "--quiet", &default])) {
        audit.notice(name, "problem", format!("git checkout {default} failed"));
        return Ok(());
    }
    let origin = format!("refs/remotes/origin/{default}");
    if !quiet(git.command(&["merge", "--ff-only", "--quiet", &origin])) {
        audit.notice(
            name,
            "problem",
            format!(
                "local and remote {default} have different commits: cannot update automatically"
            ),
        );
        return Ok(());
    }
    let after = short_head(&git)?;
    if branch != default {
        audit.notice(name, "done", format!("{branch} → {default} @ {after}"));
    } else if before != after {
        audit.notice(name, "done", format!("{default} {before} → {after}"));
    } else {
        audit.notice(name, "fine", format!("{default}, already up to date"));
    }
    if prune {
        prune_finished(audit, &git, repo, &default, &origin)?;
    }
    Ok(())
}

fn prune_finished(
    audit: &mut Audit,
    git: &Repository<'_>,
    repo: &ProjectRepository,
    default: &str,
    _: &str,
) -> Result<()> {
    let remote_head = git_text(
        git,
        &["symbolic-ref", "-q", "--short", "refs/remotes/origin/HEAD"],
    )?;
    for branch in git_text(
        git,
        &[
            "for-each-ref",
            "--format=%(refname:lstrip=2)",
            "refs/heads/",
        ],
    )?
    .unwrap_or_default()
    .lines()
    {
        if matches!(branch, "main" | "master" | "develop")
            || branch == default
            || remote_head
                .as_deref()
                .and_then(|head| head.strip_prefix("origin/"))
                == Some(branch)
            || !finished(git, branch, default)?
        {
            continue;
        }
        let current = format!("refs/heads/{branch}");
        let pushed = git_text(
            git,
            &[
                "for-each-ref",
                "--count=1",
                "--contains",
                &current,
                "refs/remotes/origin/",
            ],
        )?
        .is_some_and(|text| !text.is_empty());
        if !pushed {
            audit.notice(
                Some(&repo.folder),
                "warning",
                format!("branch {branch} left, its commits are not on the remote"),
            );
        } else if quiet(git.command(&["branch", "-D", "--", branch])) {
            audit.notice(
                Some(&repo.folder),
                "done",
                format!("local branch {branch} deleted"),
            );
        } else {
            audit.notice(
                Some(&repo.folder),
                "warning",
                format!("git branch -D {branch} failed (checked out in another worktree?)"),
            );
        }
    }
    Ok(())
}
