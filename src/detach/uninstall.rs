use super::links::{Detacher, command};
use crate::{
    Error, Result, config, destination, git::Repository, installation, storage,
    workspace_checks::Status,
};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use std::{
    fs, io,
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
};

/// One file written during an installation.
pub(super) struct Record {
    path: PathBuf,
    /// The installed file is no longer on this computer.
    removed: bool,
}

/// Removes the unchanged files recorded during the installation.
pub(super) fn remove_files(tool: &mut Detacher<'_>) -> Result<Vec<Record>> {
    let key = storage::path_hash(tool.archive)?;
    let directory = installation::state(&key);
    if directory
        .symlink_metadata()
        .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
    {
        return Ok(Vec::new());
    }
    let unreadable = || {
        Error::fail(format!(
            "installation record unreadable in {}",
            config::short(&directory)
        ))
    };
    if directory.is_symlink() || !directory.is_dir() {
        return Err(unreadable());
    }
    let mut entries = fs::read_dir(&directory)
        .map_err(|_| unreadable())?
        .collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    let mut records = Vec::new();
    for entry in entries {
        if tool.audit.stopped() {
            break;
        }
        if !entry.file_type()?.is_file() || entry.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let path = entry.path();
        match remove_recorded(tool, &path) {
            Ok(removed) => records.push(Record { path, removed }),
            Err(error) => tool.notice(Status::Problem, error.message),
        }
    }
    Ok(records)
}

/// Deletes the records, and the merge state of the files that are gone.
pub(super) fn forget(records: Vec<Record>) -> Result<()> {
    let merges = config::directory("XDG_STATE_HOME", ".local/state").join("engramma/merge");
    for record in records {
        let state = merges.join(record.path.file_name().unwrap_or_default());
        if record.removed && !state.is_symlink() && state.is_dir() {
            fs::remove_dir_all(state)?;
        }
        fs::remove_file(record.path)?;
    }
    Ok(())
}

fn remove_recorded(tool: &mut Detacher<'_>, receipt: &Path) -> Result<bool> {
    let invalid = || {
        Error::fail(format!(
            "invalid installation record entry in {}",
            config::short(receipt)
        ))
    };
    let data = fs::read(receipt)?;
    let mut fields = data.split(|&byte| byte == 0);
    let (Some(file), Some(expected), Some(b""), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return Err(invalid());
    };
    let file = PathBuf::from(std::ffi::OsString::from_vec(file.to_vec()));
    let expected = std::str::from_utf8(expected).map_err(|_| invalid())?;
    let Some(parent) = file.parent().filter(|_| file.is_absolute()) else {
        return Err(invalid());
    };
    let Some(name) = file.file_name() else {
        return Err(invalid());
    };
    let pattern = regex::Regex::new(r"^(?:link:[0-9a-f]{64}|file:[0-9a-f]{64}:[0-7]{1,4})$")
        .map_err(|error| Error::fail(error.to_string()))?;
    if file != destination::resolve(parent)?.join(name)
        || receipt.file_name().and_then(|name| name.to_str())
            != Some(storage::path_hash(&file)?.as_str())
        || !pattern.is_match(expected)
    {
        return Err(invalid());
    }
    let current = installation::fingerprint(&file)
        .map_err(|_| Error::fail(format!("cannot verify {}", config::short(&file))))?;
    let Some(current) = current else {
        return Ok(true);
    };
    if current.starts_with("link:") {
        tool.keep.insert(file.clone());
    }
    let program = std::env::current_exe()?;
    let outside = !file.starts_with(tool.archive)
        && program
            .parent()
            .and_then(Path::parent)
            .is_none_or(|root| !file.starts_with(root))
        && Repository::new(parent).root()?.is_none();
    let shown = config::short(&file);
    if expected != current || !outside {
        tool.notice(
            Status::Warning,
            format!("kept {shown}: file changed or part of a checkout"),
        );
        return Ok(false);
    }
    if tool.dry() {
        tool.notice(Status::Planned, format!("would remove {shown}"));
        return Ok(false);
    }
    let stage = tempfile::Builder::new()
        .prefix(".engramma-uninstall-")
        .tempdir_in(parent)?;
    let old = stage.path().join(name);
    if !command("mv", &["-Tn"], &[&file, &old]) || old.symlink_metadata().is_err() {
        return Err(Error::fail(format!("cannot remove {shown}")));
    }
    let stage = stage.keep();
    if installation::fingerprint(&old).ok().flatten().as_deref() == Some(expected)
        && command("rm", &[], &[&old])
    {
        fs::remove_dir(stage)?;
        tool.notice(Status::Done, format!("removed {shown}"));
        return Ok(true);
    }
    let edited = installation::fingerprint(&old).ok().flatten().as_deref() != Some(expected);
    if renameat_with(CWD, &old, CWD, &file, RenameFlags::NOREPLACE).is_ok() {
        let _ = fs::remove_dir(&stage);
    } else {
        tool.notice(
            Status::Problem,
            format!("previous copy of {shown} kept in {}", config::short(&old)),
        );
    }
    if edited {
        tool.notice(
            Status::Warning,
            format!("kept {shown}: changed during the uninstall"),
        );
        Ok(false)
    } else {
        Err(Error::fail(format!("cannot remove {shown}")))
    }
}
