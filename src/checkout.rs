use crate::{Result, git::Repository};
use std::{
    env,
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

pub(crate) enum Problem {
    LinkedDestination,
    InvalidCheckout,
    MissingOrigin,
    DifferentOrigin(String),
}

/// A checkout that Engramma leaves alone because it may be another project.
pub(crate) struct Blocked {
    pub(crate) path: PathBuf,
    pub(crate) expected: String,
    pub(crate) problem: Problem,
}

impl Blocked {
    /// The address can be corrected in place with `eng repair`.
    pub(crate) fn repairable(&self) -> bool {
        matches!(
            self.problem,
            Problem::MissingOrigin | Problem::DifferentOrigin(_)
        )
    }

    pub(crate) fn message(&self) -> String {
        let expected = display_url(&self.expected);
        match &self.problem {
            Problem::LinkedDestination => "clone destination linked elsewhere".into(),
            Problem::InvalidCheckout => "the destination is not the root of a Git checkout".into(),
            Problem::MissingOrigin => {
                format!("origin missing, the archive registers {expected}")
            }
            Problem::DifferentOrigin(origin) => format!(
                "different origin: this folder points to {}, the archive registers {expected}",
                display_url(origin)
            ),
        }
    }

    pub(crate) fn suggestion(&self, workspace: &str, repo: &str) -> String {
        if self.repairable() {
            format!("eng repair {workspace} {repo}")
        } else {
            format!(
                "move {} elsewhere, then eng sync {workspace} --repo {repo}",
                crate::config::short(&self.path)
            )
        }
    }
}

/// Removes the user and password an address may carry, and anything that could
/// drive the terminal.
pub(crate) fn display_url(url: &str) -> String {
    let url = url
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|letter| !letter.is_control())
        .collect::<String>();
    match url.split_once("://") {
        Some((scheme, rest)) => {
            let end = rest.find('/').unwrap_or(rest.len());
            let (host, path) = rest.split_at(end);
            let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
            format!("{scheme}://{host}{path}")
        }
        None => url,
    }
}

fn text(output: &[u8]) -> String {
    String::from_utf8_lossy(output)
        .trim_end_matches('\n')
        .to_owned()
}

fn local_remote(url: &str, base: &Path) -> Result<Option<PathBuf>> {
    let url = if let Some(path) = url.strip_prefix("file://").filter(|p| p.starts_with('/')) {
        if path.contains('%') {
            return Ok(None);
        }
        path
    } else {
        if url.contains(':') {
            return Ok(None);
        }
        url
    };
    let plain = base.join(url);
    let mut suffix = plain.clone().into_os_string();
    suffix.push(".git");
    let suffix = PathBuf::from(suffix);
    for candidate in [
        plain.join(".git"),
        plain.clone(),
        suffix.join(".git"),
        suffix,
    ] {
        let output = Repository::new(base)
            .command(&["rev-parse", "--resolve-git-dir"])
            .arg(candidate)
            .output()?;
        if output.status.success() {
            let bytes = output.stdout.strip_suffix(b"\n").unwrap_or(&output.stdout);
            return Ok(base.join(OsStr::from_bytes(bytes)).canonicalize().ok());
        }
    }
    Ok(plain.canonicalize().ok())
}

pub(crate) fn personal_destination(path: &Path) -> Result<bool> {
    let Some(parent) = path.parent() else {
        return Ok(false);
    };
    let local = crate::destination::resolve(parent)?.join(path.file_name().unwrap_or_default());
    if local.components().any(|part| part.as_os_str() == ".git") {
        return Ok(false);
    }
    let existing = parent.ancestors().find(|ancestor| ancestor.is_dir());
    let Some(existing) = existing else {
        return Ok(false);
    };
    let Some(root) = Repository::new(existing).root()? else {
        return Ok(true);
    };
    let Some(relative) = local.strip_prefix(&root).ok().and_then(Path::to_str) else {
        return Ok(false);
    };
    Ok(crate::repository_context::untracked(&Repository::new(&root), relative)? == Some(true))
}

pub(crate) fn validate(repo: &Path, expected: &str) -> Result<Option<Problem>> {
    if repo.join(".git").symlink_metadata().is_err_and(|e| {
        matches!(
            e.kind(),
            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
        )
    }) {
        return Ok(repo.is_symlink().then_some(Problem::LinkedDestination));
    }
    let git = Repository::new(repo);
    let top = git.root()?;
    if top.is_none() || top != repo.canonicalize().ok() {
        return Ok(Some(Problem::InvalidCheckout));
    }
    let Some(origin) = git.probe(&["remote", "get-url", "origin"])? else {
        return Ok(Some(Problem::MissingOrigin));
    };
    let origin = text(&origin);
    // A bare relative archive entry is a clone path, including if its
    // spelling happens to name a remote in the existing checkout.
    let resolved = if !expected.contains(':')
        && !expected.starts_with('/')
        && git
            .probe(&["config", "--get", &format!("remote.{expected}.url")])?
            .is_some()
    {
        expected.to_owned()
    } else {
        git.probe(&["ls-remote", "--get-url", "--", expected])?
            .map_or_else(String::new, |url| text(&url))
    };
    if origin == resolved && (origin.contains(':') || origin.starts_with('/')) {
        return Ok(None);
    }
    if let Some(origin) = local_remote(&origin, repo)?
        && local_remote(&resolved, &env::current_dir()?)?.as_ref() == Some(&origin)
    {
        return Ok(None);
    }
    Ok(Some(Problem::DifferentOrigin(origin)))
}

/// Local Git facts of a checkout, from the references already on this computer.
pub(crate) struct Counts {
    pub(crate) branch: String,
    pub(crate) changed: usize,
    pub(crate) ahead: usize,
    pub(crate) behind: usize,
}

// Porcelain v2 with -z keeps unusual file names out of the branch headers.
pub(crate) fn counts(path: &Path) -> Option<Counts> {
    let output = Repository::new(path)
        .command(&[
            "-c",
            "core.fsmonitor=false",
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=normal",
        ])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let mut records = output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|r| !r.is_empty());
    let (mut changed, mut ahead, mut behind) = (0, 0, 0);
    let mut branch = String::new();
    while let Some(record) = records.next() {
        if let Some(name) = record.strip_prefix(b"# branch.head ") {
            branch = String::from_utf8_lossy(name).into_owned();
        } else if let Some(counts) = record.strip_prefix(b"# branch.ab +") {
            if let Some((here, there)) = String::from_utf8_lossy(counts).split_once(" -") {
                ahead = here.parse().unwrap_or(0);
                behind = there.parse().unwrap_or(0);
            }
        } else if !record.starts_with(b"# ") {
            changed += 1;
            if record.starts_with(b"2 ") {
                records.next();
            }
        }
    }
    Some(Counts {
        branch,
        changed,
        ahead,
        behind,
    })
}
