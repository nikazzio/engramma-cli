use crate::{
    Result, archive_push,
    cancellation::{Cancellation, interrupted},
    config::ProjectRepository,
    git::Repository,
    workspace_checks::{Audit, Mode, Status},
    workspace_environment::SshProbes,
};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Seek, SeekFrom},
    os::unix::process::{CommandExt, ExitStatusExt},
    path::{Path, PathBuf},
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
    let _timer = crate::timing::phase("Git preparation");
    if cancel.stopped() {
        return Err("repository preparation interrupted".to_owned().into());
    }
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
        if cancel.stopped() {
            return Ok(true);
        }
        let git = Repository::new(path);
        let branch = default_branch(&git, repo.branch.as_deref()).map_err(|error| error.message)?;
        if !switch_branch(&git, &branch).map_err(|error| error.message)? && !cancel.stopped() {
            return Err(format!("cloned, but git checkout {branch} failed").into());
        }
    } else {
        fetch(path, cancel)?;
    }
    Ok(cloned)
}

fn fetch(path: &Path, cancel: &Cancellation) -> std::result::Result<(), RepoFailure> {
    let mut git = Command::new("timeout");
    git.args(["120", "git", "-C"])
        .arg(path)
        .args(["fetch", "--prune", "--quiet", "origin"]);
    network(git, "git fetch", cancel)
}

/// Checkout to compare with its remote.
pub(crate) struct Checkout<'a> {
    pub(crate) name: String,
    pub(crate) path: PathBuf,
    pub(crate) url: &'a str,
}

/// Fetches the remote references only. Branches and files stay as they are.
/// Returns the checkouts that could not be compared, with the reason.
pub(crate) fn refresh(
    archive: &Path,
    checkouts: &[Checkout<'_>],
    probes: &SshProbes,
    threads: usize,
    cancel: &Cancellation,
) -> BTreeMap<String, String> {
    let _timer = crate::timing::phase("Git refresh");
    let mut failed = BTreeMap::new();
    for group in checkouts.chunks(threads.max(1)) {
        std::thread::scope(|scope| {
            let jobs = group
                .iter()
                .map(|checkout| {
                    scope.spawn(move || {
                        if probes.accepted(checkout.url) {
                            fetch(&checkout.path, cancel).map_err(|error| error.message)
                        } else {
                            Err("SSH access not available".into())
                        }
                    })
                })
                .collect::<Vec<_>>();
            for (checkout, job) in group.iter().zip(jobs) {
                let outcome = job
                    .join()
                    .unwrap_or_else(|_| Err("git fetch failed".into()));
                if !cancel.stopped() {
                    let _ = crate::check_state::Target {
                        archive,
                        name: &checkout.name,
                        path: &checkout.path,
                        url: checkout.url,
                    }
                    .key()
                    .and_then(|key| key.record(outcome.is_ok()));
                }
                if let Err(reason) = outcome {
                    failed.insert(checkout.name.clone(), reason);
                }
            }
        });
        if cancel.stopped() {
            break;
        }
    }
    failed
}

/// Reports the commits that a sync would bring to this checkout, or why it
/// would leave them. Uses the remote references already on this computer.
pub(crate) fn incoming(
    audit: &mut Audit,
    repo: &ProjectRepository,
    path: &Path,
    refreshed: bool,
) -> Result<()> {
    let git = Repository::new(path);
    let Some(branch) = current_branch(&git)? else {
        return Ok(());
    };
    let Ok(default) = default_branch(&git, repo.branch.as_deref()) else {
        return Ok(());
    };
    let local = format!("refs/heads/{default}");
    let origin = format!("refs/remotes/origin/{default}");
    for reference in [&local, &origin] {
        if git
            .probe(&["rev-parse", "--verify", "--quiet", reference])?
            .is_none()
        {
            return Ok(());
        }
    }
    let behind = git.commit_count(&format!("{local}..{origin}"))?;
    if behind == 0 {
        return Ok(());
    }
    let known = if refreshed { "" } else { " (last known state)" };
    let commits = format!(
        "{} to receive on {default}{known}",
        crate::report::plural(behind, "commit")
    );
    let name = Some(repo.folder.as_str());
    let waiting = if git.commit_count(&format!("{origin}..{local}"))? > 0 {
        Some(format!("{default} also has commits of its own"))
    } else if git
        .probe(&["status", "--porcelain"])?
        .is_none_or(|status| !status.is_empty())
    {
        Some("sync waits until the local files are committed".into())
    } else if branch != default && !finished(&git, &branch, &default)? {
        Some(format!("sync waits while branch {branch} is in progress"))
    } else {
        None
    };
    match waiting {
        Some(reason) => audit.notice(name, Status::Local, format!("{commits}: {reason}")),
        None => audit.sync_updates(name, commits),
    }
    Ok(())
}

fn clone_repo(
    url: &str,
    path: &Path,
    cancel: &Cancellation,
) -> std::result::Result<(), RepoFailure> {
    let failure = || RepoFailure::from(format!("git clone failed ({url})"));
    let parent = path.parent().ok_or_else(failure)?;
    if cancel.stopped() {
        return Err(failure());
    }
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
        if cancel.stopped() {
            return Err(failure());
        }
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
        if cancel.stopped() {
            return Err(failure());
        }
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
        .stderr(diagnostic.try_clone().map_err(|_| failure())?);
    let ssh = std::env::var_os("GIT_SSH_COMMAND")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "ssh -o BatchMode=yes -o ConnectTimeout=15".into());
    command.env("GIT_SSH_COMMAND", ssh);
    if let Some(socket) = archive_push::agent_socket() {
        command.env("SSH_AUTH_SOCK", socket);
    }
    let status = cancel.run(&mut command).map_err(|_| failure())?;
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
        return Ok(quiet(git.command(&[
            "switch",
            "--no-overwrite-ignore",
            "--quiet",
            "--",
            branch,
        ])));
    }
    let origin = format!("refs/remotes/origin/{branch}");
    Ok(quiet(git.command(&[
        "switch",
        "--no-overwrite-ignore",
        "--quiet",
        "--track",
        "-c",
        branch,
        &origin,
    ])))
}

fn quiet(mut command: Command) -> bool {
    let command = command
        .process_group(0)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    !interrupted() && command.status().is_ok_and(|status| status.success())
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
    if interrupted() {
        return Ok(None);
    }
    let git = Repository::new(path);
    let name = Some(repo.folder.as_str());
    let Some(status) = git.probe(&["status", "--porcelain"])? else {
        audit.notice(
            name,
            Status::Problem,
            "cannot read Git status: update skipped",
        );
        return Ok(None);
    };
    if !status.is_empty() {
        audit.notice(
            name,
            Status::Local,
            "files with uncommitted changes: update skipped",
        );
        audit.suggest_command(format!(
            "git -C {} status --short",
            crate::style::shell_path(path)
        ));
        return Ok(None);
    }
    let before = short_head(&git)?;
    let Some(branch) = current_branch(&git)? else {
        audit.notice(
            name,
            Status::Skipped,
            format!("detached HEAD @ {before}: checkout left on the current commit"),
        );
        return Ok(None);
    };
    let default = default_branch(&git, repo.branch.as_deref())?;
    if branch != default && !finished(&git, &branch, &default)? {
        audit.notice(
            name,
            Status::Local,
            format!("branch {branch} still in progress: update skipped"),
        );
        return Ok(None);
    }
    let origin = format!("refs/remotes/origin/{default}");
    if audit.mode == Mode::Dry {
        let current = preview_alignment(audit, &git, name, &branch, &default, &origin)?;
        return Ok(current.then_some(default));
    }
    let switched = branch != default;
    if switched && !switch_branch(&git, &default)? {
        if !interrupted() {
            audit.notice(
                name,
                Status::Problem,
                format!("git checkout {default} failed"),
            );
        }
        return Ok(None);
    }
    stage(
        &repo.folder,
        &format!("{} › {} › git merge --ff-only", audit.name, repo.folder),
    );
    if !quiet(git.command(&[
        "merge",
        "--ff-only",
        "--no-overwrite-ignore",
        "--quiet",
        &origin,
    ])) {
        if switched {
            let at = short_head(&git)?;
            let message = format!("{branch} → {default} @ {at}");
            audit.switched(name, Status::Done, message, &default);
        }
        if !interrupted() {
            audit.notice(
                name,
                Status::Problem,
                format!(
                    "cannot update {default} from origin/{default}: check local files and commits"
                ),
            );
            let path = crate::style::shell_path(path);
            audit.suggest_command(format!("git -C {path} status"));
        }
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
        audit.switched(
            name,
            Status::Done,
            format!("{branch} → {default} @ {after} · {branch} {reason}"),
            &default,
        );
    } else if before != after {
        audit.notice(name, Status::Done, format!("{default} {before} → {after}"));
    } else {
        audit.notice(
            name,
            Status::Current,
            format!("{branch}, already up to date"),
        );
    }
    if before != after
        && let Some(item) = audit.items.last_mut()
    {
        item.comparison = Some((before, after));
    }
    Ok(Some(default))
}

fn preview_alignment(
    audit: &mut Audit,
    git: &Repository<'_>,
    repo: Option<&str>,
    branch: &str,
    default: &str,
    origin: &str,
) -> Result<bool> {
    let local = format!("refs/heads/{default}");
    let local_head = git.probe(&["rev-parse", "--verify", "--quiet", &local])?;
    let remote_head = git.probe(&["rev-parse", "--verify", "--quiet", origin])?;
    if branch == default && local_head.is_some() && local_head == remote_head {
        return Ok(true);
    }
    if branch != default && (local_head.is_some() || remote_head.is_some()) {
        audit.switched(
            repo,
            Status::Planned,
            format!("would switch {branch} to {default}"),
            default,
        );
    }
    if let (Some(local_head), Some(remote_head)) = (local_head, remote_head)
        && local_head != remote_head
    {
        if git
            .probe(&["merge-base", "--is-ancestor", &local, origin])?
            .is_some()
        {
            let count = git.commit_count(&format!("{local}..{origin}"))?;
            audit.notice(
                repo,
                Status::Planned,
                format!(
                    "would fast-forward {default} by {}",
                    crate::report::plural(count, "commit")
                ),
            );
            if let Some(item) = audit.items.last_mut() {
                item.comparison = Some((local, origin.into()));
            }
        } else if git
            .probe(&["merge-base", "--is-ancestor", origin, &local])?
            .is_none()
        {
            audit.notice(
                repo,
                Status::Local,
                format!(
                    "{default} and origin/{default} both have new commits: cannot fast-forward"
                ),
            );
        }
    }
    Ok(false)
}
