use std::{
    fs::{self, File, TryLockError},
    io::{self, Write},
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

pub(crate) fn path_hash(path: &Path) -> io::Result<String> {
    hash(path.as_os_str().as_bytes())
}

pub(crate) fn hash(bytes: &[u8]) -> io::Result<String> {
    let mut hash = Command::new("sha256sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut stdin = hash
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("cannot hash path"))?;
    stdin.write_all(bytes)?;
    drop(stdin);
    let result = hash.wait_with_output()?;
    std::str::from_utf8(&result.stdout)
        .ok()
        .and_then(|line| line.split_whitespace().next())
        .filter(|s| {
            result.status.success() && s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
        })
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other("cannot hash input"))
}

pub(crate) fn read_optional(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        result => result,
    }
}

pub(crate) fn lock(file: File, seconds: u64) -> io::Result<File> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::Error(e)) => return Err(e),
            Err(TryLockError::WouldBlock) => {
                if Instant::now() >= deadline {
                    return Err(io::Error::from(io::ErrorKind::TimedOut));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

#[derive(PartialEq)]
struct Original {
    bytes: Vec<u8>,
    mode: u32,
    inode: u64,
    device: u64,
}

#[derive(PartialEq)]
pub(crate) struct Snapshot {
    path: PathBuf,
    original: Option<Original>,
    expected_link: Option<PathBuf>,
}

pub(crate) struct Prepared {
    snapshot: Snapshot,
    temporary: NamedTempFile,
}

impl Snapshot {
    pub(crate) fn read(path: &Path) -> io::Result<Self> {
        Self::capture(path, None)
    }

    pub(crate) fn read_with_cat(path: &Path) -> io::Result<Self> {
        let mut snapshot = Self::read(path)?;
        if let Some(original) = &mut snapshot.original {
            let contents = Command::new("cat").arg("--").arg(path).output()?;
            if !contents.status.success() || contents.stdout != original.bytes {
                return Err(io::Error::other("file changed while reading it"));
            }
            original.bytes = contents.stdout;
        }
        Ok(snapshot)
    }

    pub(crate) fn read_link_to(path: &Path, target: &Path) -> io::Result<Self> {
        let expected = target.canonicalize()?;
        if !path.is_symlink() || path.canonicalize()? != expected {
            return Err(io::Error::other("the link has changed"));
        }
        Self::capture(path, Some(expected))
    }

    fn capture(path: &Path, expected_link: Option<PathBuf>) -> io::Result<Self> {
        let original = match fs::symlink_metadata(path) {
            Ok(m) if m.is_file() => Some(Original {
                bytes: fs::read(path)?,
                mode: m.mode(),
                inode: m.ino(),
                device: m.dev(),
            }),
            Ok(m) if m.is_symlink() && expected_link.is_some() => {
                let expected = expected_link
                    .as_deref()
                    .ok_or_else(|| io::Error::other("the link has changed"))?;
                if path.canonicalize()? != expected {
                    return Err(io::Error::other("the link has changed"));
                }
                Some(Original {
                    bytes: fs::read(expected)?,
                    mode: fs::metadata(expected)?.mode(),
                    inode: m.ino(),
                    device: m.dev(),
                })
            }
            Ok(_) => {
                return Err(io::Error::other(format!(
                    "{} is not a regular file",
                    path.display()
                )));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        Ok(Self {
            path: path.to_owned(),
            original,
            expected_link,
        })
    }

    pub(crate) fn same_file(&self, other: &Self) -> bool {
        self.original.is_some() && self.original == other.original
    }

    pub(crate) fn text(&self) -> io::Result<Option<&str>> {
        self.bytes()
            .map(std::str::from_utf8)
            .transpose()
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }

    pub(crate) fn bytes(&self) -> Option<&[u8]> {
        self.original
            .as_ref()
            .map(|original| original.bytes.as_slice())
    }

    pub(crate) fn remove(self) -> io::Result<()> {
        if self.original.is_none() || self != Self::capture(&self.path, None)? {
            return Err(io::Error::other("file changed before removal"));
        }
        fs::remove_file(self.path)
    }

    // A settings reader must always see either the old or the new file.
    pub(crate) fn replace_settings(self, bytes: &[u8]) -> io::Result<()> {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        let Prepared {
            snapshot,
            mut temporary,
        } = self.prepare(bytes)?;
        let path = &snapshot.path;
        temporary.as_file().sync_all()?;
        if snapshot.original.is_none() {
            return temporary
                .persist_noclobber(path)
                .map(|_| ())
                .map_err(|e| e.error);
        }
        let staged = Snapshot::read(temporary.path())?;
        if snapshot != Snapshot::read(path)? {
            return Err(io::Error::other("settings changed during update"));
        }
        let exchange = || renameat_with(CWD, temporary.path(), CWD, path, RenameFlags::EXCHANGE);
        exchange()?;
        // A concurrent save between validation and exchange must not be discarded.
        if Snapshot::read(temporary.path()).is_ok_and(|old| snapshot.same_file(&old)) {
            return Ok(());
        }
        if !Snapshot::read(path).is_ok_and(|now| staged.same_file(&now)) || exchange().is_err() {
            let saved = temporary.path().to_owned();
            temporary.disable_cleanup(true);
            return Err(io::Error::other(format!(
                "concurrent settings preserved in {}",
                saved.display()
            )));
        }
        Err(io::Error::other("settings changed during update"))
    }

    pub(crate) fn publish(self, bytes: &[u8]) -> io::Result<()> {
        self.prepare(bytes)?.publish()
    }

    pub(crate) fn publish_with_mv(self, bytes: &[u8]) -> io::Result<()> {
        let prepared = self.prepare(bytes)?;
        prepared.publish_using_mv()
    }

    pub(crate) fn prepare(self, bytes: &[u8]) -> io::Result<Prepared> {
        self.stage(bytes, false)
    }

    pub(crate) fn prepare_merge(self, bytes: &[u8]) -> io::Result<Prepared> {
        self.stage(bytes, true)
    }

    fn stage(self, bytes: &[u8], allow_read_only: bool) -> io::Result<Prepared> {
        use std::os::unix::fs::PermissionsExt;
        let dir = self
            .path
            .parent()
            .ok_or_else(|| io::Error::other("missing parent directory"))?;
        fs::create_dir_all(dir)?;
        let mut temp = NamedTempFile::new_in(dir)?;
        temp.write_all(bytes)?;
        if let Some(old) = &self.original {
            if old.mode & 0o222 == 0 && !allow_read_only {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            }
            temp.as_file()
                .set_permissions(fs::Permissions::from_mode(old.mode & 0o777))?;
        }
        Ok(Prepared {
            snapshot: self,
            temporary: temp,
        })
    }
}

impl Prepared {
    pub(crate) fn publish_using_mv(self) -> io::Result<()> {
        self.publish()
    }

    pub(crate) fn publish(self) -> io::Result<()> {
        let path = &self.snapshot.path;
        if self.snapshot != Snapshot::capture(path, self.snapshot.expected_link.clone())? {
            return Err(io::Error::other("file changed during update"));
        }
        let Some(original) = &self.snapshot.original else {
            if run_file_command("mv", &["-Tn", "--"], self.temporary.path(), path)?
                && !self.temporary.path().exists()
            {
                return Ok(());
            }
            return Err(io::Error::other("cannot publish prepared file"));
        };
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("missing parent directory"))?;
        let aside = tempfile::Builder::new()
            .prefix(".engramma-displaced-")
            .tempdir_in(parent)?;
        let displaced = aside.path().join("original");
        if !run_file_command("mv", &["-T", "--"], path, &displaced)? {
            if displaced.symlink_metadata().is_ok() {
                preserve_displaced(aside, path, &displaced);
            }
            return Err(io::Error::other("cannot move the previous file aside"));
        }

        // Check the inode after the rename, including a save made just before it.
        // Resolve a displaced relative symlink from its original directory.
        let same_original = || -> io::Result<bool> {
            let metadata = displaced.symlink_metadata()?;
            if metadata.ino() != original.inode || metadata.dev() != original.device {
                return Ok(false);
            }
            let real = if let Some(expected) = &self.snapshot.expected_link {
                let target = parent.join(fs::read_link(&displaced)?).canonicalize()?;
                if &target != expected {
                    return Ok(false);
                }
                target
            } else {
                if !metadata.is_file() {
                    return Ok(false);
                }
                displaced.clone()
            };
            Ok(real.metadata()?.mode() == original.mode && fs::read(real)? == original.bytes)
        };
        let published = same_original().unwrap_or(false)
            && run_file_command("ln", &["-T", "--"], self.temporary.path(), path).unwrap_or(false);
        if !published {
            preserve_displaced(aside, path, &displaced);
            return Err(io::Error::other(
                "file changed during update or cannot publish prepared file",
            ));
        }
        if !same_original().unwrap_or(false) {
            keep_displaced(aside, path, &displaced);
            return Err(io::Error::other(
                "the displaced file changed while publishing",
            ));
        }
        Ok(())
    }
}

fn run_file_command(program: &str, flags: &[&str], from: &Path, to: &Path) -> io::Result<bool> {
    Ok(Command::new(program)
        .args(flags)
        .arg(from)
        .arg(to)
        .stderr(Stdio::null())
        .status()?
        .success())
}

fn preserve_displaced(aside: tempfile::TempDir, path: &Path, displaced: &Path) {
    if !run_file_command("mv", &["-Tn", "--"], displaced, path).unwrap_or(false)
        || displaced.symlink_metadata().is_ok()
    {
        keep_displaced(aside, path, displaced);
    }
}

fn keep_displaced(aside: tempfile::TempDir, path: &Path, displaced: &Path) {
    let _ = aside.keep();
    eprintln!(
        "the previous version of {} is kept in {}",
        path.display(),
        displaced.display()
    );
}

pub(crate) fn create_if_missing(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let snap = Snapshot::read(path)?;
    if snap.original.is_some() {
        return Ok(());
    }
    match snap.publish(bytes) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && path.is_file() => Ok(()),
        result => result,
    }
}
