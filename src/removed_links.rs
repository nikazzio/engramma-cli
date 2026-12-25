use crate::workspace_checks::Status;
use crate::{Result, config, git::Repository, global_settings::Homes};
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

struct Removed {
    source: String,
    relative: String,
    link: PathBuf,
    expected: PathBuf,
    committed: bool,
}

fn list(dir: &Path) -> Result<Vec<Removed>> {
    let git = Repository::new(dir);
    let Some(history) = git.probe(&["log", "--format=", "-p", "--", "global/links.txt"])? else {
        return Ok(Vec::new());
    };
    let history = String::from_utf8_lossy(&history);
    let mut entries = BTreeSet::new();
    for line in history.lines() {
        let Some(change) = line.strip_prefix(['+', '-']) else {
            continue;
        };
        if change.starts_with(['+', '-']) || change.trim().is_empty() {
            continue;
        }
        entries.insert(change.split('#').next().unwrap_or_default().trim_end());
    }
    let homes = Homes::load();
    let mut removed = Vec::new();
    for entry in entries {
        let mut fields = entry.split_whitespace();
        let (Some(source), Some(target)) = (fields.next(), fields.next()) else {
            continue;
        };
        let Some(link) = homes.expand(target) else {
            continue;
        };
        let relative = format!("global/{source}");
        let expected = dir.join(&relative);
        if link.exists() || !fs::read_link(&link).is_ok_and(|path| path == expected) {
            continue;
        }
        let committed = git
            .probe(&["cat-file", "-e", &format!("HEAD:{relative}")])?
            .is_none();
        removed.push(Removed {
            source: source.into(),
            relative,
            link,
            expected,
            committed,
        });
    }
    Ok(removed)
}

pub(crate) fn check(dir: &Path, audit: &mut crate::workspace_checks::Audit) -> Result<()> {
    for Removed {
        source,
        link,
        committed,
        ..
    } in list(dir)?
    {
        let path = config::short(&link);
        let message = if committed {
            format!(
                "{source}: removed from engramma, {path} points to nothing (eng setup keeps the last version)"
            )
        } else {
            format!("{source}: deleted in engramma but not committed, {path} points to nothing")
        };
        audit.notice(None, Status::Problem, message);
    }
    Ok(())
}

pub(crate) fn report(dir: &Path, write: bool, session: bool) -> Result<()> {
    report_to(dir, write, session, |line| println!("{line}"))
}

pub(crate) fn report_to(
    dir: &Path,
    write: bool,
    session: bool,
    mut emit: impl FnMut(&str),
) -> Result<()> {
    let git = Repository::new(dir);
    for Removed {
        source,
        relative,
        link,
        expected,
        committed,
    } in list(dir)?
    {
        let path = config::short(&link);
        if !committed && !session {
            emit(&format!(
                "{source}: deleted in engramma but not committed, {path} points to nothing"
            ));
        } else if !committed {
            emit(&format!(
                "engramma: {source} is deleted in engramma but not committed; {path} points to nothing."
            ));
        } else if !write {
            emit(&format!(
                "{source}: removed from engramma, {path} would become an independent copy of its last version"
            ));
        } else if crate::cancellation::interrupted() {
            return Ok(());
        } else if restore(&git, &relative, &link, &expected).unwrap_or(false) {
            if session {
                emit(&format!(
                    "engramma: {source} was removed from engramma; {path} is now an independent copy of its last version."
                ));
            } else {
                emit(&format!(
                    "{source}: removed from engramma, {path} is now an independent copy of its last version"
                ));
            }
        } else {
            emit(&format!(
                "{source}: removed from engramma and its last version could not be restored in {path}. Retry with eng setup."
            ));
        }
    }
    Ok(())
}

fn restore(git: &Repository<'_>, relative: &str, link: &Path, expected: &Path) -> Result<bool> {
    let Some(commit) = git.probe(&[
        "log",
        "-1",
        "--format=%H",
        "--diff-filter=D",
        "--",
        relative,
    ])?
    else {
        return Ok(false);
    };
    let commit = String::from_utf8_lossy(&commit);
    let commit = commit.trim_end();
    if commit.is_empty() {
        return Ok(false);
    }
    let revision = format!("{commit}^");
    let Some(entry) = git.probe(&["ls-tree", &revision, "--", relative])? else {
        return Ok(false);
    };
    let mode = match entry.split(|&byte| byte == b' ').next() {
        Some(b"100644") => 0o644,
        Some(b"100755") => 0o755,
        _ => return Ok(false),
    };
    let Some(bytes) = git.probe(&["show", &format!("{revision}:{relative}")])? else {
        return Ok(false);
    };
    if crate::cancellation::interrupted() {
        return Ok(false);
    }
    let parent = link.parent().unwrap_or(Path::new("."));
    let original = link.symlink_metadata()?;
    if !original.is_symlink() || fs::read_link(link)? != expected {
        return Ok(false);
    }
    let mut staging = tempfile::Builder::new()
        .prefix(".engramma-restore-")
        .tempfile_in(parent)?;
    staging.write_all(&bytes)?;
    staging
        .as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    let current = link.symlink_metadata()?;
    if !current.is_symlink()
        || current.ino() != original.ino()
        || current.dev() != original.dev()
        || fs::read_link(link)? != expected
        || link.exists()
    {
        return Ok(false);
    }
    if crate::cancellation::interrupted() {
        return Ok(false);
    }
    staging.persist(link).map_err(|error| error.error)?;
    Ok(true)
}
