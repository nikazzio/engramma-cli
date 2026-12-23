use crate::{
    Result, config,
    git::Repository,
    log::RunLog,
    memory_report::{MemoryReport, Transfer},
};
use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::FileTypeExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
};

fn socket_has_keys(socket: &OsStr) -> bool {
    Command::new("ssh-add")
        .arg("-l")
        .env("SSH_AUTH_SOCK", socket)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

static WIZARD_SOCKET: Mutex<Option<OsString>> = Mutex::new(None);

pub(crate) fn using_socket<T>(socket: Option<&OsStr>, action: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            if let Ok(mut current) = WIZARD_SOCKET.lock() {
                *current = None;
            }
        }
    }
    let _reset = Reset;
    if let Ok(mut selected) = WIZARD_SOCKET.lock() {
        *selected = socket.map(OsStr::to_owned);
    }
    action()
}

pub(crate) fn agent_socket() -> Option<OsString> {
    if let Some(socket) = WIZARD_SOCKET
        .lock()
        .ok()
        .and_then(|selected| selected.clone())
    {
        return Some(socket);
    }
    if let Some(socket) = env::var_os("SSH_AUTH_SOCK").filter(|p| !p.is_empty())
        && socket_has_keys(&socket)
    {
        return Some(socket);
    }
    if let Ok(hostname) = rustix::system::uname().nodename().to_str() {
        let file = config::home()
            .join(".keychain")
            .join(format!("{hostname}-sh"));
        if let Ok(bytes) = fs::read(file) {
            for line in bytes.split(|&byte| byte == b'\n') {
                if let Some(line) = line.strip_prefix(b"SSH_AUTH_SOCK=") {
                    let value = line.split(|&byte| byte == b';').next().unwrap_or(line);
                    let value = value
                        .strip_prefix(b"'")
                        .and_then(|v| v.strip_suffix(b"'"))
                        .or_else(|| {
                            value
                                .strip_prefix(b"\"")
                                .and_then(|v| v.strip_suffix(b"\""))
                        })
                        .unwrap_or(value);
                    let socket = OsString::from_vec(value.to_vec());
                    if socket_has_keys(&socket) {
                        return Some(socket);
                    }
                }
            }
        }
    }
    let uid = rustix::process::getuid().as_raw();
    let path = PathBuf::from(format!("/run/user/{uid}/gcr/ssh"));
    path.metadata()
        .ok()
        .filter(|metadata| metadata.file_type().is_socket())
        .map(|_| path.into_os_string())
}

pub(crate) struct PushResult {
    pub(crate) success: bool,
    pub(crate) confirmed: bool,
}

pub(crate) fn push(
    dir: &Path,
    log: &mut RunLog,
    memory: &mut MemoryReport,
    cancel: &crate::cancellation::Cancellation,
) -> Result<PushResult> {
    let git = Repository::new(dir);
    run_push(
        dir,
        git.command(&["push", "--porcelain"]),
        None,
        log,
        memory,
        cancel,
    )
}

struct PushTarget {
    branch: Vec<u8>,
    commit: Vec<u8>,
    remote: Vec<u8>,
    destination: Vec<u8>,
}

fn push_target(dir: &Path, recorded: bool) -> Result<PushTarget> {
    let git = Repository::new(dir);
    let Some(head) = git.probe(&["symbolic-ref", "-q", "HEAD"])? else {
        return Err(crate::Error::fail(
            "Check out an archive branch before retrying the push.",
        ));
    };
    let head = head.strip_suffix(b"\n").unwrap_or(&head);
    let mapping = git
        .command(&[
            "for-each-ref",
            "--count=1",
            "--format=%(push:remotename)%00%(push:remoteref)%00%(upstream:remotename)%00%(upstream:remoteref)",
        ])
        .arg(OsStr::from_bytes(head))
        .output()?;
    let unresolved = || {
        crate::Error::fail(
            "Cannot determine a single archive push destination. Check the Git push configuration.",
        )
    };
    let mapping = mapping.stdout.trim_ascii_end();
    let fields = mapping.split(|&byte| byte == 0).collect::<Vec<_>>();
    let [remote, push_ref, upstream_remote, upstream_ref] = fields.as_slice() else {
        return Err(unresolved());
    };
    if upstream_remote.is_empty() {
        return Err(crate::Error::fail(
            "No upstream branch is configured for the archive.",
        ));
    }
    if remote.is_empty() || *remote == b"." {
        return Err(unresolved());
    }
    let destination = if !push_ref.is_empty() {
        *push_ref
    } else {
        // Git's push atom reports the remote but leaves the ref empty for
        // implicit refspecs. Resolve the common single-branch modes here.
        let remote_name = std::str::from_utf8(remote).map_err(|_| unresolved())?;
        if git
            .probe(&["config", "--get-all", &format!("remote.{remote_name}.push")])?
            .is_some()
        {
            return Err(unresolved());
        }
        let mode = git.probe(&["config", "--get", "push.default"])?;
        match mode.as_deref().map(<[u8]>::trim_ascii_end) {
            Some(b"current") => head,
            Some(b"matching") if !recorded => head,
            Some(b"upstream" | b"tracking") if remote == upstream_remote => upstream_ref,
            None | Some(b"simple") if remote != upstream_remote || *upstream_ref == head => head,
            _ => return Err(unresolved()),
        }
    };
    if !destination.starts_with(b"refs/heads/") {
        return Err(unresolved());
    }
    let commit = git.read(&["rev-parse", "--verify", "HEAD"])?;
    Ok(PushTarget {
        branch: head.to_vec(),
        commit: commit.strip_suffix(b"\n").unwrap_or(&commit).to_vec(),
        remote: remote.to_vec(),
        destination: destination.to_vec(),
    })
}

impl PushTarget {
    fn stamp(&self, dir: &Path) -> Result<String> {
        let urls = Repository::new(dir)
            .command(&["remote", "get-url", "--push", "--all", "--"])
            .arg(OsStr::from_bytes(&self.remote))
            .output()?;
        if !urls.status.success() || urls.stdout.is_empty() {
            return Err(crate::Error::fail(
                "Cannot determine the archive push destination.",
            ));
        }
        let state = [
            b"push-target-v2".as_slice(),
            dir.as_os_str().as_bytes(),
            &self.branch,
            &self.commit,
            &self.remote,
            &self.destination,
            &urls.stdout,
        ]
        .join(&b'\0');
        Ok(crate::storage::hash(&state)?)
    }
}

pub(crate) fn retry_stamp(dir: &Path) -> Result<String> {
    push_target(dir, true)?.stamp(dir)
}

pub(crate) fn retry_push(
    dir: &Path,
    expected: Option<&str>,
    log: &mut RunLog,
    memory: &mut MemoryReport,
    cancel: &crate::cancellation::Cancellation,
) -> Result<PushResult> {
    let changed = || {
        crate::Error::fail(
            "The archive branch, commits or push destination changed. Use Review archive changes.",
        )
    };
    let target = push_target(dir, expected.is_some())
        .map_err(|error| if expected.is_some() { changed() } else { error })?;
    if let Some(expected) = expected
        && target.stamp(dir)? != expected
    {
        return Err(changed());
    }
    let mut refspec = target.commit.clone();
    refspec.push(b':');
    refspec.extend_from_slice(&target.destination);
    let mut command = Repository::new(dir).command(&[
        "push",
        "--porcelain",
        "--no-follow-tags",
        "--recurse-submodules=no",
        "--",
    ]);
    command
        .arg(OsStr::from_bytes(&target.remote))
        .arg(OsStr::from_bytes(&refspec));
    run_push(dir, command, Some(&target.commit), log, memory, cancel)
}

fn run_push(
    dir: &Path,
    mut command: Command,
    expected_source: Option<&[u8]>,
    log: &mut RunLog,
    memory: &mut MemoryReport,
    cancel: &crate::cancellation::Cancellation,
) -> Result<PushResult> {
    let git = Repository::new(dir);
    let head = git.probe(&["symbolic-ref", "-q", "HEAD"])?;
    let head = head
        .as_deref()
        .map(|head| head.strip_suffix(b"\n").unwrap_or(head));
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env(
            "GIT_SSH_COMMAND",
            "ssh -o BatchMode=yes -o ConnectTimeout=10",
        )
        .stderr(Stdio::null());
    if let Some(socket) = agent_socket() {
        command.env("SSH_AUTH_SOCK", socket);
    }
    use std::io::{Read, Seek};
    let mut response = tempfile::tempfile()?;
    command.stdout(response.try_clone()?);
    let status = cancel.run(&mut command);
    cancel.check()?;
    let status = status?;
    response.rewind()?;
    let mut stdout = Vec::new();
    response.read_to_end(&mut stdout)?;
    let mut confirmed = false;
    for line in stdout.split(|&byte| byte == b'\n') {
        let mut fields = line.splitn(3, |&byte| byte == b'\t');
        let (Some(flag), Some(mapping), Some(summary)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let Some(colon) = mapping.iter().position(|&byte| byte == b':') else {
            continue;
        };
        if expected_source.or(head) != Some(&mapping[..colon]) || flag == b"!" {
            continue;
        }
        if flag == b"=" {
            confirmed = true;
            memory.between(
                log,
                dir,
                Transfer::AlreadySent,
                &["@{upstream}...HEAD"],
                "Git confirms the branch is up to date",
            );
        } else if flag == b"*" {
            if let Some(empty) = empty_tree(&git) {
                confirmed = true;
                memory.between(log, dir, Transfer::Pushed, &[&empty, "HEAD"], "");
            }
        } else if let Some((from, to)) = range(summary) {
            confirmed = true;
            memory.between(log, dir, Transfer::Pushed, &[from, to], "");
        }
    }
    if !status.success() {
        log.line(&format!(
            "   Git · archive push failed (exit {})",
            status.code().unwrap_or(1)
        ));
        if !confirmed {
            memory.between(
                log,
                dir,
                Transfer::Retry,
                &["@{upstream}...HEAD"],
                "push failed; commits kept locally",
            );
        }
    } else if !confirmed {
        memory.diagnostic(
            log,
            "push",
            "archive",
            "push succeeded; branch or range cannot be verified from the Git result",
        );
    }
    Ok(PushResult {
        success: status.success(),
        confirmed,
    })
}

pub(crate) fn empty_tree(git: &Repository<'_>) -> Option<String> {
    let output = git
        .probe(&["hash-object", "-t", "tree", "/dev/null"])
        .ok()??;
    Some(std::str::from_utf8(&output).ok()?.trim_end().to_owned())
}

fn range(summary: &[u8]) -> Option<(&str, &str)> {
    let range = std::str::from_utf8(summary)
        .ok()?
        .split_whitespace()
        .next()?;
    let (from, to) = range.split_once("...").or_else(|| range.split_once(".."))?;
    (!from.is_empty()
        && !to.is_empty()
        && from
            .bytes()
            .chain(to.bytes())
            .all(|byte| byte.is_ascii_hexdigit()))
    .then_some((from, to))
}
