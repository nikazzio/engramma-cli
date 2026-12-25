use crate::{Error, Result, git::Repository, program};
use std::{
    env,
    ffi::OsStr,
    fs,
    os::unix::{ffi::OsStrExt, fs::symlink, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
};

const ORIGINAL: &str = "ENGRAMMA_ORIGINAL_HOOKS";
const WRAPPER: &str = "ENGRAMMA_HOOK_WRAPPER";

pub(crate) fn commit(git: &Repository<'_>, message: &str, paths: &[&str]) -> Result<()> {
    commit_with_output(git, message, paths, false)
}

pub(crate) fn commit_with_output(
    git: &Repository<'_>,
    message: &str,
    paths: &[&str],
    structured: bool,
) -> Result<()> {
    let original = git.read(&["rev-parse", "--path-format=absolute", "--git-path", "hooks"])?;
    let original = Path::new(OsStr::from_bytes(
        original.strip_suffix(b"\n").unwrap_or(&original),
    ));
    let wrapper = tempfile::Builder::new()
        .prefix("engramma-hooks-")
        .tempdir()?;
    let executable = env::current_exe()?;
    if original.is_dir() {
        for entry in fs::read_dir(original)? {
            let entry = entry?;
            let name = entry.file_name();
            if name.as_bytes().starts_with(b".")
                || name == "pre-commit"
                || !program::executable(&entry.path())
            {
                continue;
            }
            symlink(&executable, wrapper.path().join(name))?;
        }
    }
    symlink(&executable, wrapper.path().join("pre-commit"))?;
    let mut setting = std::ffi::OsString::from("core.hooksPath=");
    setting.push(wrapper.path());
    let mut command = git.command(&["-c"]);
    command
        .arg(setting)
        .args(["commit", "-q", "-m", message, "--"])
        .args(paths)
        .env(ORIGINAL, original)
        .env(WRAPPER, wrapper.path());
    if !structured {
        let status = command.status()?;
        return if status.success() {
            Ok(())
        } else {
            Err(Error::invalid_status(status))
        };
    }
    // The app and JSON show the reason themselves. A hook of the archive can print
    // private text, so only the lines of the secret check get out.
    let output = command.output()?;
    if output.status.success() {
        return Ok(());
    }
    let text = crate::log::sanitize(&String::from_utf8_lossy(&output.stderr));
    let lines = text
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with(crate::secret_scan::FOUND));
    Err(Error::fail(lines.collect::<Vec<_>>().join(" ")))
}

pub(crate) fn invoked_hook() -> Option<Result<()>> {
    let invoked = PathBuf::from(env::args_os().next()?);
    let wrapper = PathBuf::from(env::var_os(WRAPPER)?);
    let original = PathBuf::from(env::var_os(ORIGINAL)?);
    if invoked.parent() != Some(wrapper.as_path()) {
        return None;
    }
    let name = invoked.file_name()?;
    let hook = original.join(name);
    if name != "pre-commit" {
        let error = Command::new(hook).args(env::args_os().skip(1)).exec();
        return Some(Err(error.into()));
    }
    Some(run_pre_commit(&hook))
}

fn run_pre_commit(hook: &Path) -> Result<()> {
    if program::executable(hook) {
        let status = Command::new(hook)
            .status()
            .map_err(|error| Error::fail(format!("Archive secret check failed: {error}")))?;
        if !status.success() {
            return Err(Error::fail(format!(
                "Archive secret check failed: {} returned {}",
                hook.display(),
                status
            )));
        }
    }
    let directory = env::current_dir()?;
    crate::secret_scan::staged(&Repository::new(&directory)).map_err(|error| {
        if error.message.is_empty() {
            error
        } else {
            Error::fail(format!("Archive secret check failed: {}", error.message))
        }
    })
}
