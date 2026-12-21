use crate::{Result, config, destination, git::Repository, storage};
use std::{
    fs, io,
    os::unix::{ffi::OsStrExt, fs::PermissionsExt},
    path::{Path, PathBuf},
};

pub(crate) fn fingerprint(path: &Path) -> io::Result<Option<String>> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_symlink() => {
            let mut value = fs::read_link(path)?.as_os_str().as_bytes().to_vec();
            value.push(0);
            Ok(Some(format!("link:{}", storage::hash(&value)?)))
        }
        Ok(meta) if meta.is_file() => {
            let permissions = meta.permissions().mode() & 0o7777;
            Ok(Some(format!(
                "file:{}:{permissions:o}",
                storage::hash(&fs::read(path)?)?
            )))
        }
        Ok(_) => Err(io::Error::other("unexpected installation entry")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn state(archive_key: &str) -> PathBuf {
    config::directory("XDG_STATE_HOME", ".local/state")
        .join("engramma/installation")
        .join(archive_key)
}

pub(crate) fn record(
    path: &Path,
    archive: &Path,
    archive_key: &str,
    before: Option<&str>,
) -> Result<()> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Ok(());
    };
    let path = destination::resolve(parent)?.join(name);
    let executable = std::env::current_exe()?;
    let program = executable.parent().and_then(Path::parent);
    if path.starts_with(archive)
        || program.is_some_and(|root| path.starts_with(root))
        || Repository::new(path.parent().unwrap_or(parent))
            .root()?
            .is_some()
    {
        return Ok(());
    }
    let Some(after) = fingerprint(&path)? else {
        return Ok(());
    };
    let directory = state(archive_key);
    let receipt = directory.join(storage::path_hash(&path)?);
    let original = storage::Snapshot::read(&receipt)?;
    let entry = |fingerprint: &str| {
        let mut bytes = path.as_os_str().as_bytes().to_vec();
        bytes.push(0);
        bytes.extend_from_slice(fingerprint.as_bytes());
        bytes.push(0);
        bytes
    };
    if before.is_none()
        || before.is_some_and(|value| {
            value != after && Some(entry(value).as_slice()) == original.bytes()
        })
    {
        original.publish(&entry(&after))?;
    }
    Ok(())
}
