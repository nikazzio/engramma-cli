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
    fs::create_dir_all(parent)?;
    match state {
        links::State::Missing => {
            if !target.exists() {
                ensure_archive_path(archive, target)?;
                fs::create_dir_all(target)?;
            }
            symlink(target, link)
        }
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
    let staging = tempfile::Builder::new()
        .prefix(".engramma-link-")
        .tempdir_in(parent(link)?)?;
    let original = staging.path().join("original");
    symlink(target, &original)?;
    renameat_with(CWD, &original, CWD, link, RenameFlags::EXCHANGE)?;
    let agrees = matches(&original);
    if agrees {
        return Ok(());
    }
    let restored = fs::read_link(link).is_ok_and(|current| current == target)
        && renameat_with(CWD, &original, CWD, link, RenameFlags::EXCHANGE).is_ok();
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
    fs::create_dir_all(target)?;
    let mut entries = fs::read_dir(backup)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for item in entries {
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
    let run = data.join(stamp);
    fs::create_dir_all(&run)?;
    let backup = run.join(project_destinations::claude_key(link));
    let backup_stage = tempfile::Builder::new()
        .prefix(".engramma-backup-")
        .tempdir_in(&run)?;
    let copy = backup_stage.path().join("copy");
    let backup_failed = || {
        io::Error::other("backup failed or differs from the original; local directory untouched")
    };
    checked("cp", &["-a"], &[link, &copy]).map_err(|_| backup_failed())?;
    if copy.is_symlink() || !copy.is_dir() {
        return Err(backup_failed());
    }
    checked("diff", &["-qr", "--no-dereference"], &[link, &copy]).map_err(|_| backup_failed())?;
    renameat_with(CWD, &copy, CWD, &backup, RenameFlags::NOREPLACE)?;
    let install = || -> io::Result<()> {
        publish_files(archive, &backup, target)?;
        checked("diff", &["-qr", "--no-dereference"], &[link, &backup])?;
        let mut prefix = link.file_name().unwrap_or_default().as_bytes().to_vec();
        prefix.extend_from_slice(b".engramma-");
        let prefix = std::ffi::OsStr::from_bytes(&prefix);
        let stage = tempfile::Builder::new()
            .prefix(prefix)
            .tempdir_in(parent(link)?)?;
        let original = stage.path().join("original");
        renameat_with(CWD, link, CWD, &original, RenameFlags::NOREPLACE)?;
        // Keep the staging directory until the link is published or the original is restored.
        let stage = stage.keep();
        let same = !original.is_symlink()
            && checked("diff", &["-qr", "--no-dereference"], &[&original, &backup]).is_ok();
        if !same || checked("ln", &["-sT"], &[target, link]).is_err() {
            if crate::project_progress::interrupted() {
                return Err(io::Error::other(format!(
                    "adoption interrupted; original directory kept in {}",
                    config::short(&original)
                )));
            }
            if renameat_with(CWD, &original, CWD, link, RenameFlags::NOREPLACE).is_ok() {
                let _ = fs::remove_dir(&stage);
                return Err(io::Error::other(if same {
                    "link not created; local directory restored"
                } else {
                    "the local directory changed during the copy; local directory restored"
                }));
            }
            return Err(io::Error::other(format!(
                "link not created; original directory in {}",
                config::short(&original)
            )));
        }
        // On interruption the displaced original remains discoverable beside the link.
        fs::remove_dir_all(&stage)?;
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
