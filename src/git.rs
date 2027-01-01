use crate::{Error, Result};
use std::{
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(crate) struct Repository<'a> {
    directory: &'a Path,
    offline: bool,
}

impl<'a> Repository<'a> {
    pub(crate) fn new(directory: &'a Path) -> Self {
        Self {
            directory,
            offline: false,
        }
    }

    /// Background inspection never asks a partial clone for missing objects or
    /// writes diagnostics over the active terminal.
    pub(crate) fn offline(directory: &'a Path) -> Self {
        Self {
            directory,
            offline: true,
        }
    }

    pub(crate) fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new("git");
        command.arg("-C").arg(self.directory).args(args);
        command
    }

    fn fetch_record(&self) -> Option<(PathBuf, Vec<u8>, std::time::SystemTime)> {
        let output = self
            .probe(&[
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                "FETCH_HEAD",
            ])
            .ok()??;
        let path = PathBuf::from(OsStr::from_bytes(
            output.strip_suffix(b"\n").unwrap_or(&output),
        ));
        let modified = path.metadata().ok()?.modified().ok()?;
        Some((path.clone(), std::fs::read(path).ok()?, modified))
    }

    pub(crate) fn upstream_address(&self) -> Result<Option<(String, Vec<u8>)>> {
        let Some(name) = self.probe(&["rev-parse", "--abbrev-ref", "@{upstream}"])? else {
            return Ok(None);
        };
        let name = String::from_utf8_lossy(&name).trim().to_owned();
        let remote = name.split_once('/').map_or("origin", |(remote, _)| remote);
        let url = self
            .probe(&["config", "--get", &format!("remote.{remote}.url")])?
            .unwrap_or_default();
        Ok(Some((name, url)))
    }

    pub(crate) fn fetch_archive(
        &self,
        seconds: u64,
        cancel: &crate::cancellation::Cancellation,
    ) -> Result<bool> {
        let mut command = Command::new("timeout");
        command
            .arg(seconds.to_string())
            .args(["git", "-C"])
            .arg(self.directory)
            .args(["fetch", "--quiet"])
            .env("GIT_TERMINAL_PROMPT", "0")
            .env(
                "GIT_SSH_COMMAND",
                "ssh -o BatchMode=yes -o ConnectTimeout=10",
            )
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(socket) = crate::archive_push::agent_socket() {
            command.env("SSH_AUTH_SOCK", socket);
        }
        // Git empties FETCH_HEAD before contacting the remote. Its age tells
        // how old the remote data is, so a failed fetch must leave it alone.
        let record = self.fetch_record();
        let upstream = self.upstream_address().ok().flatten();
        let success = cancel
            .run(&mut command)
            .is_ok_and(|status| status.success());
        if !success && let Some((path, content, modified)) = record {
            let _ = std::fs::write(&path, content).and_then(|()| {
                std::fs::File::options()
                    .write(true)
                    .open(&path)?
                    .set_modified(modified)
            });
        }
        cancel.check()?;
        if let Some((name, url)) = upstream
            && let Ok(key) = crate::check_state::Key::archive(self.directory, &name, &url)
        {
            let _ = key.record_archive(success);
        }
        Ok(success)
    }

    fn read_command(&self, args: &[&str]) -> Command {
        let mut command = self.command(args);
        command.env("GIT_OPTIONAL_LOCKS", "0");
        if self.offline {
            command.env("GIT_NO_LAZY_FETCH", "1");
        }
        command
    }

    pub(crate) fn probe(&self, args: &[&str]) -> Result<Option<Vec<u8>>> {
        let output = self.read_command(args).output()?;
        Ok(output.status.success().then_some(output.stdout))
    }

    pub(crate) fn read(&self, args: &[&str]) -> Result<Vec<u8>> {
        let mut command = self.read_command(args);
        if !self.offline && !crate::picker::in_app() {
            command.stderr(Stdio::inherit());
        }
        let output = command.output()?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(Error::fail(crate::log::sanitize(
                String::from_utf8_lossy(&output.stderr).trim(),
            )))
        }
    }

    pub(crate) fn run(&self, args: &[&str]) -> Result<()> {
        let status = self.command(args).status()?;
        if status.success() {
            Ok(())
        } else {
            Err(Error::invalid_status(status))
        }
    }

    pub(crate) fn root(&self) -> Result<Option<PathBuf>> {
        Ok(self
            .probe(&["rev-parse", "--show-toplevel"])?
            .map(|output| {
                let path = output.strip_suffix(b"\n").unwrap_or(&output);
                PathBuf::from(OsStr::from_bytes(path))
            }))
    }

    pub(crate) fn has_upstream(&self) -> Result<bool> {
        Ok(self
            .probe(&["rev-parse", "--abbrev-ref", "@{upstream}"])?
            .is_some())
    }

    pub(crate) fn changed_files(&self) -> Result<usize> {
        Ok(self
            .probe(&["status", "--porcelain", "--untracked-files=all"])?
            .map_or(0, |status| {
                status.iter().filter(|&&byte| byte == b'\n').count()
            }))
    }

    pub(crate) fn commit_count(&self, range: &str) -> Result<usize> {
        Ok(self
            .probe(&["rev-list", "--count", range])?
            .and_then(|output| std::str::from_utf8(&output).ok()?.trim().parse().ok())
            .unwrap_or(0))
    }
}
