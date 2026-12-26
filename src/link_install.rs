use crate::{config, links, project_destinations, storage};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use std::{
    fs, io,
    os::unix::{ffi::OsStrExt, fs::symlink},
    path::Path,
    process::{Command, Stdio},
};

pub(crate) fn apply(
    archive: &Path,
    target: &Path,
    link: &Path,
    state: &links::State,
    adopt: bool,
) -> io::Result<()> {
    let parent = link
        .parent()
        .ok_or_else(|| io::Error::other("missing link parent"))?;
    if crate::destination::resolve(parent)?.starts_with(archive) {
        return Err(io::Error::other("destination inside the archive"));
    }
    if !crate::checkout::personal_destination(link)
        .map_err(|error| io::Error::other(error.message))?
    {
        return Err(io::Error::other("cannot replace a team file"));
    }
    check_interruption()?;
    fs::create_dir_all(parent)?;
    match state {
        links::State::Missing => {
            if !target.exists() {
                ensure_archive_path(archive, target)?;
                check_interruption()?;
                fs::create_dir_all(target)?;
            }
            check_interruption()?;
            symlink(target, link)
        }
        links::State::Orphan => publish_link(target, link, |original| {
            original.is_symlink() && !original.exists()
        }),
        links::State::IdenticalFile => replace_copy(target, link),
        links::State::Directory {
            new_files,
            different,
        } if different.is_empty() && (adopt || *new_files == 0) => {
            adopt_directory(archive, target, link)
        }
        _ => Err(io::Error::other("destination cannot be replaced")),
    }
}

fn check_interruption() -> io::Result<()> {
    if crate::cancellation::interrupted() {
        return Err(io::Error::from(io::ErrorKind::Interrupted));
    }
    Ok(())
}

fn parent(path: &Path) -> io::Result<&Path> {
    path.parent()
        .ok_or_else(|| io::Error::other("missing parent directory"))
}

fn replace_copy(target: &Path, link: &Path) -> io::Result<()> {
    publish_link(target, link, |original| {
        !original.is_symlink() && links::same_bytes(original, target)
    })
}

pub(crate) fn replace_confirmed(
    target: &Path,
    link: &Path,
    original: &storage::Snapshot,
) -> io::Result<()> {
    if !crate::checkout::personal_destination(link)
        .map_err(|error| io::Error::other(error.message))?
    {
        return Err(io::Error::other("cannot replace a team file"));
    }
    publish_link(target, link, |displaced| {
        storage::Snapshot::read(displaced).is_ok_and(|new| original.same_file(&new))
    })
}

fn publish_link(target: &Path, link: &Path, matches: impl FnOnce(&Path) -> bool) -> io::Result<()> {
    check_interruption()?;
    let staging = tempfile::Builder::new()
        .prefix(".engramma-link-")
        .tempdir_in(parent(link)?)?;
    let original = staging.path().join("original");
    symlink(target, &original)?;
    check_interruption()?;
    renameat_with(CWD, &original, CWD, link, RenameFlags::EXCHANGE)?;
    let agrees = matches(&original);
    if agrees {
        return Ok(());
    }
    let restored = fs::read_link(link).is_ok_and(|current| current == target)
        && renameat_with(CWD, &original, CWD, link, RenameFlags::EXCHANGE).is_ok()
        && fs::read_link(&original).is_ok_and(|current| current == target);
    if restored {
        Err(io::Error::other(
            "the local file changed before replacement",
        ))
    } else {
        let saved = staging.keep().join("original");
        Err(io::Error::other(format!(
            "original kept in {}",
            config::short(&saved)
        )))
    }
}

fn ensure_archive_path(archive: &Path, path: &Path) -> io::Result<()> {
    if !path.starts_with(archive) || crate::destination::resolve(path)? != path {
        return Err(io::Error::other(format!(
            "unexpected archive path {}",
            config::short(path)
        )));
    }
    Ok(())
}

pub(crate) fn identical_directory(local: &Path, target: &Path) -> bool {
    local.is_dir()
        && !local.is_symlink()
        && checked("diff", &["-qr", "--no-dereference"], &[local, target]).is_ok()
}

fn checked(command: &str, args: &[&str], paths: &[&Path]) -> io::Result<()> {
    let status = Command::new(command)
        .args(args)
        .arg("--")
        .args(paths)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("{command} failed")))
    }
}

fn publish_files(archive: &Path, backup: &Path, target: &Path) -> io::Result<()> {
    ensure_archive_path(archive, target)?;
    check_interruption()?;
    fs::create_dir_all(target)?;
    let mut entries = fs::read_dir(backup)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for item in entries {
        check_interruption()?;
        let source = item.path();
        let destination = target.join(item.file_name());
        ensure_archive_path(archive, &destination)?;
        let kind = item.file_type()?;
        if kind.is_dir() {
            publish_files(archive, &source, &destination)?;
        } else if kind.is_file() {
            let snapshot = storage::Snapshot::read(&destination)?;
            if snapshot.bytes().is_none() {
                let staging = tempfile::Builder::new()
                    .prefix(".engramma-copy-")
                    .tempdir_in(target)?;
                let copy = staging.path().join("file");
                checked("cp", &["-a", "-n", "-T"], &[&source, &copy])
                    .map_err(|_| io::Error::other("copy failed or differs from the original"))?;
                if !links::same_bytes(&source, &copy) {
                    return Err(io::Error::other("copy differs from the original"));
                }
                check_interruption()?;
                renameat_with(CWD, &copy, CWD, &destination, RenameFlags::NOREPLACE).map_err(
                    |error| {
                        io::Error::other(format!(
                            "copy failed or differs from the original: {error}"
                        ))
                    },
                )?;
            }
            if !links::same_bytes(&source, &destination) {
                return Err(io::Error::other("archive contents changed during the copy"));
            }
        } else {
            return Err(io::Error::other("backup contains an unsupported file type"));
        }
    }
    Ok(())
}

fn adopt_directory(archive: &Path, target: &Path, link: &Path) -> io::Result<()> {
    let data = config::directory("XDG_STATE_HOME", ".local/state").join("engramma/backup/adopted");
    check_interruption()?;
    fs::create_dir_all(&data)?;
    let date = Command::new("date").arg("+%Y-%m-%d-%H%M%S").output()?;
    let stamp = String::from_utf8_lossy(&date.stdout);
    let stamp = stamp.trim();
    if !date.status.success()
        || stamp.is_empty()
        || !stamp
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-')
    {
        return Err(io::Error::other("cannot determine the backup timestamp"));
    }
    // A retry can start in the same second as the interrupted adoption.
    let run = tempfile::Builder::new()
        .prefix(&format!("{stamp}-"))
        .tempdir_in(&data)?;
    let backup = run.path().join(project_destinations::claude_key(link));
    let copy = run.path().join(".copy");
    let backup_failed = || {
        io::Error::other("backup failed or differs from the original; local directory untouched")
    };
    checked("cp", &["-a"], &[link, &copy]).map_err(|_| backup_failed())?;
    if copy.is_symlink() || !copy.is_dir() {
        return Err(backup_failed());
    }
    checked("diff", &["-qr", "--no-dereference"], &[link, &copy]).map_err(|_| backup_failed())?;
    check_interruption()?;
    renameat_with(CWD, &copy, CWD, &backup, RenameFlags::NOREPLACE)?;
    let _ = run.keep();
    let install = || -> io::Result<()> {
        publish_files(archive, &backup, target)?;
        checked("diff", &["-qr", "--no-dereference"], &[link, &backup])?;
        let mut prefix = link.file_name().unwrap_or_default().as_bytes().to_vec();
        prefix.extend_from_slice(b".engramma-");
        let prefix = std::ffi::OsStr::from_bytes(&prefix);
        let stage = tempfile::Builder::new()
            .prefix(prefix)
            .tempdir_in(parent(link)?)?;
        let candidate = stage.path().join(link.file_name().unwrap_or_default());
        checked("ln", &["-sT"], &[target, &candidate])
            .map_err(|_| io::Error::other("link not created; local directory untouched"))?;
        if crate::cancellation::interrupted() {
            return Err(io::Error::other(
                "adoption interrupted; local directory untouched",
            ));
        }
        // Keep the live directory available until its verified link is ready.
        renameat_with(CWD, &candidate, CWD, link, RenameFlags::EXCHANGE)?;
        let agrees = !candidate.is_symlink()
            && checked("diff", &["-qr", "--no-dereference"], &[&candidate, &backup]).is_ok();
        if !agrees {
            if fs::read_link(link).is_ok_and(|current| current == target)
                && renameat_with(CWD, &candidate, CWD, link, RenameFlags::EXCHANGE).is_ok()
                && fs::read_link(&candidate).is_ok_and(|current| current == target)
            {
                return Err(io::Error::other(
                    "the local directory changed during the copy; local directory restored",
                ));
            }
            let _ = stage.keep();
            return Err(io::Error::other(format!(
                "concurrent change preserved in {}",
                config::short(&candidate)
            )));
        }
        Ok(())
    };
    install()
        .map_err(|error| io::Error::other(format!("{error}; backup in {}", config::short(&backup))))
}

pub(crate) fn relink_broken(target: &Path, link: &Path, old: &Path) -> io::Result<()> {
    publish_link(target, link, |displaced| {
        fs::read_link(displaced).is_ok_and(|current| current == old) && !displaced.exists()
    })
}

// Remove only the direct rules link created for Claude. If the destination
// changes during the move, never discard the displaced entry.
pub(crate) fn retire_workspace_rules(
    audit: &mut crate::workspace_checks::Audit,
    link: &Path,
    rules: &Path,
) -> crate::Result<()> {
    use crate::workspace_checks::{Mode, Status};
    if audit.stopped() || !fs::read_link(link).is_ok_and(|p| p == rules) {
        return Ok(());
    }
    if !crate::checkout::personal_destination(link)? {
        audit.notice(
            None,
            Status::Problem,
            "workspace CLAUDE.local.md is tracked; leaving it untouched",
        );
        return Ok(());
    }
    match audit.mode {
        Mode::Check => audit.notice(
            None,
            Status::Problem,
            "obsolete workspace CLAUDE.local.md link; run eng sync",
        ),
        Mode::Dry => audit.notice(
            None,
            Status::Planned,
            "remove obsolete workspace CLAUDE.local.md link",
        ),
        Mode::Apply if audit.stopped() => return Ok(()),
        Mode::Apply => {
            let stage = tempfile::Builder::new()
                .prefix(".engramma-rules-")
                .tempdir_in(parent(link)?)?;
            let saved = stage.path().join("CLAUDE.local.md");
            if audit.stopped() {
                return Ok(());
            }
            fs::rename(link, &saved)?;
            if fs::read_link(&saved).is_ok_and(|p| p == rules) {
                audit.notice(None, Status::Done, "removed workspace CLAUDE.local.md link");
            } else if renameat_with(CWD, &saved, CWD, link, RenameFlags::NOREPLACE).is_err() {
                let _ = stage.keep();
                audit.notice(
                    None,
                    Status::Problem,
                    format!("concurrent change preserved in {}", config::short(&saved)),
                );
            } else {
                audit.notice(
                    None,
                    Status::Problem,
                    "workspace CLAUDE.local.md changed; left untouched",
                );
            }
        }
    }
    Ok(())
}
