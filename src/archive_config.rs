use crate::{Error, Result, config, destination, storage, style::Style};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(crate) fn path() -> PathBuf {
    config::root().join("archive")
}

pub(crate) fn saved() -> Result<Option<String>> {
    Ok(storage::read_optional(&path())?
        .lines()
        .next()
        .filter(|value| !value.is_empty())
        .map(str::to_owned))
}

pub(crate) fn check(dir: &Path, style: &Style) -> Result<()> {
    if let Some(current) = saved()?
        && destination::resolve(Path::new(&current)).as_deref().ok() != Some(dir)
    {
        return Err(Error::fail(format!(
            " {} another archive is already saved: {current}\n   {}{}",
            style.error("✗"),
            style.dim("to change it, edit or delete "),
            style.file(&config::short(&path())),
        )));
    }
    Ok(())
}

pub(crate) fn remember(dir: &Path, style: &Style) -> Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let root = config::root();
    fs::create_dir_all(&root)?;
    let _guard = storage::lock(fs::File::open(root)?, 5)?;
    let previous = storage::Snapshot::read(&path())?;
    check(dir, style)?;
    let mut entry = dir.as_os_str().as_bytes().to_vec();
    entry.push(b'\n');
    previous.publish(&entry)?;
    Ok(())
}
