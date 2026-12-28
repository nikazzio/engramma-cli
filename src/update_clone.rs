use crate::{
    Error, Result,
    git::Repository,
    release_package::{self, digest},
    storage,
};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use std::{
    fs::{self, File},
    io,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

fn journal(root: &Path) -> Result<PathBuf> {
    let parent = root
        .parent()
        .ok_or_else(|| Error::fail("Cannot determine the installation directory"))?;
    Ok(parent.join(format!(".engramma-update-{}", storage::path_hash(root)?)))
}

fn output(git: &Repository<'_>, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8_lossy(&git.read(args)?).trim().to_owned())
}

fn clean(git: &Repository<'_>, root: &Path) -> Result<()> {
    if git.root()?.as_deref() != Some(root)
        || output(git, &["branch", "--show-current"])? != "main"
        || !git
            .read(&["status", "--porcelain", "--untracked-files=all"])?
            .is_empty()
    {
        return Err(Error::fail(
            "Update requires a clean installation checkout on main",
        ));
    }
    Ok(())
}

pub(crate) fn apply(
    root: &Path,
    binary: &Path,
    version: &str,
    current: &Path,
    next: &Path,
    staging: &Path,
    progress: crate::update::Progress<'_>,
) -> Result<PathBuf> {
    let git = Repository::new(root);
    clean(&git, root)?;
    let origin = output(&git, &["remote", "get-url", "origin"])?;
    if !matches!(
        origin.trim_end_matches(".git"),
        "git@github.com:nikazzio/engramma-cli"
            | "https://github.com/nikazzio/engramma-cli"
            | "ssh://git@github.com/nikazzio/engramma-cli"
    ) {
        return Err(Error::fail(
            "Installation origin does not match the Engramma project",
        ));
    }
    let old = digest(&File::open(binary)?)?;
    if old != digest(&File::open(current)?)? {
        return Err(Error::fail("The installed executable has local changes"));
    }
    let relative = binary
        .strip_prefix(root)
        .map_err(|_| Error::fail("The executable is outside the installation"))?;
    let relative = relative
        .to_str()
        .ok_or_else(|| Error::fail("The executable path is not valid UTF-8"))?;
    if git.probe(&["check-ignore", "--", relative])?.is_none() {
        return Err(Error::fail(
            "The executable must be ignored by the installation checkout",
        ));
    }
    let source = staging.join("source");
    fs::create_dir(&source)?;
    release_package::unpack(version, release_package::Package::Source, &source, progress)?;
    progress.step(
        &format!("Installing {version}"),
        &format!("Installed {version}"),
        || {
            git.read(&[
                "fetch",
                "--no-tags",
                "origin",
                &format!("refs/tags/v{version}"),
            ])?;
            let commit = output(&git, &["rev-parse", "FETCH_HEAD^{commit}"])?;
            compare_source(&git, &source, &source, &commit)?;
            if git
                .probe(&["merge-base", "--is-ancestor", "HEAD", &commit])?
                .is_none()
            {
                return Err(Error::fail(
                    "The release tag does not fast-forward the installation checkout",
                ));
            }
            if git
                .probe(&["cat-file", "-e", &format!("{commit}:{relative}")])?
                .is_some()
            {
                return Err(Error::fail("The release tag tracks the executable path"));
            }

            let path = journal(root)?;
            let pending = tempfile::Builder::new()
                .prefix("switch-")
                .tempdir_in(staging)?;
            fs::copy(next, pending.path().join("eng"))?;
            let target = digest(&File::open(next)?)?;
            let previous = output(&git, &["rev-parse", "HEAD"])?;
            fs::write(
                pending.path().join("state"),
                format!("{version}\n{previous}\n{commit}\n{old}\n{target}\n{relative}\n"),
            )?;
            renameat_with(CWD, pending.path(), CWD, &path, RenameFlags::NOREPLACE)
                .map_err(io::Error::from)?;
            finish(root, binary, &path).map(|(_, previous)| previous)
        },
    )
}

fn compare_source(
    git: &Repository<'_>,
    package: &Path,
    directory: &Path,
    commit: &str,
) -> Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let file = entry.path();
        if entry.file_type()?.is_dir() {
            compare_source(git, package, &file, commit)?;
        } else {
            let relative = file
                .strip_prefix(package)
                .map_err(|_| Error::fail("Unexpected release archive member"))?;
            let name = relative
                .to_str()
                .ok_or_else(|| Error::fail("Unexpected release archive member"))?;
            let listing =
                git.read(&["--literal-pathspecs", "ls-tree", "-z", commit, "--", name])?;
            let mode = if crate::program::executable(&file) {
                "100755"
            } else {
                "100644"
            };
            let hash = git
                .command(&["hash-object", "--no-filters", "--"])
                .arg(&file)
                .output()?;
            let hash_text = String::from_utf8_lossy(&hash.stdout);
            let expected = format!("{mode} blob {}\t{name}\0", hash_text.trim());
            if !hash.status.success() || listing != expected.as_bytes() {
                return Err(Error::fail("Release tag differs from the verified package"));
            }
        }
    }
    Ok(())
}

/// An earlier update stopped while it was switching to the new release.
pub(crate) fn interrupted(root: &Path) -> Result<bool> {
    match journal(root)?.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Returns the version now installed and where the previous executable is.
pub(crate) fn resume(root: &Path, binary: &Path) -> Result<(String, PathBuf)> {
    finish(root, binary, &journal(root)?)
}

fn finish(root: &Path, binary: &Path, path: &Path) -> Result<(String, PathBuf)> {
    if path.is_symlink() || !path.is_dir() || path.join("state").is_symlink() {
        return Err(Error::fail("Cannot read the interrupted update"));
    }
    let state = fs::read_to_string(path.join("state"))?;
    let state: Vec<_> = state.lines().collect();
    let [version, previous, commit, old, target, relative] = state.as_slice() else {
        return Err(Error::fail("Cannot read the interrupted update"));
    };
    if binary
        .strip_prefix(root)
        .ok()
        .map(|value| value.as_os_str().as_bytes())
        != Some(relative.as_bytes())
        || [previous, commit, old, target].iter().any(|value| {
            !matches!(value.len(), 40 | 64) || !value.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
    {
        return Err(Error::fail("Cannot read the interrupted update"));
    }
    let git = Repository::new(root);
    clean(&git, root)?;
    let head = output(&git, &["rev-parse", "HEAD"])?;
    let current = digest(&File::open(binary)?)?;
    let staged = path.join("eng");
    if staged.is_symlink() {
        return Err(Error::fail("Cannot read the interrupted update"));
    }
    let stored = digest(&File::open(&staged)?)?;
    if (head != *previous && head != *commit)
        || !((current == *old && stored == *target)
            || (current == *target && stored == *old && head == *commit))
    {
        return Err(Error::fail(
            "The checkout or executable changed during the update",
        ));
    }
    if head != *commit {
        git.read(&["merge", "--ff-only", "--no-overwrite-ignore", commit])?;
    }
    if current != *target {
        if digest(&File::open(binary)?)? != *old {
            return Err(Error::fail("The executable changed during the update"));
        }
        renameat_with(CWD, binary, CWD, &staged, RenameFlags::EXCHANGE).map_err(io::Error::from)?;
    }
    let parent = root
        .parent()
        .ok_or_else(|| Error::fail("Cannot determine the installation directory"))?;
    let backup = tempfile::Builder::new()
        .prefix("engramma-previous-")
        .tempdir_in(parent)?;
    let previous = backup.path().join("executable");
    renameat_with(CWD, path, CWD, &previous, RenameFlags::NOREPLACE).map_err(io::Error::from)?;
    let backup = backup.keep();
    Ok(((*version).to_owned(), backup.join("executable/eng")))
}
