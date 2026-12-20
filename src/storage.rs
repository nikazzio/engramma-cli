use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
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

fn same_revision(first: &fs::Metadata, second: &fs::Metadata) -> bool {
    first.dev() == second.dev()
        && first.ino() == second.ino()
        && first.ctime() == second.ctime()
        && first.ctime_nsec() == second.ctime_nsec()
        && first.len() == second.len()
        && first.mode() == second.mode()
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

    pub(crate) fn read_link_to(path: &Path, target: &Path) -> io::Result<Self> {
        let expected = target.canonicalize()?;
        if !path.is_symlink() || path.canonicalize()? != expected {
            return Err(io::Error::other("the link has changed"));
        }
        Self::capture(path, Some(expected))
    }

    fn capture(path: &Path, expected_link: Option<PathBuf>) -> io::Result<Self> {
        let original = match fs::symlink_metadata(path) {
            Ok(m) if m.is_file() && expected_link.is_none() => {
                let mut file = OpenOptions::new()
                    .read(true)
                    .custom_flags(
                        rustix::fs::OFlags::NOFOLLOW.bits() as i32
                            | rustix::fs::OFlags::NONBLOCK.bits() as i32,
                    )
                    .open(path)?;
                let opened = file.metadata()?;
                if !opened.is_file() || !same_revision(&m, &opened) {
                    return Err(io::Error::other("file changed before reading"));
                }
                let mut bytes = Vec::new();
                file.read_to_end(&mut bytes)?;
                if !same_revision(&opened, &file.metadata()?)
                    || !same_revision(&opened, &path.symlink_metadata()?)
                {
                    return Err(io::Error::other("file changed while reading"));
                }
                Some(Original {
                    bytes,
                    mode: m.mode(),
                    inode: m.ino(),
                    device: m.dev(),
                })
            }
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

    pub(crate) fn publish(self, bytes: &[u8]) -> io::Result<()> {
        self.prepare(bytes)?.publish()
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
        let mut temp = tempfile::Builder::new()
            .prefix(".engramma-write-")
            .tempfile_in(dir)?;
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
    pub(crate) fn publish(self) -> io::Result<()> {
        use rustix::fs::{CWD, RenameFlags, renameat_with};

        let Self {
            snapshot,
            mut temporary,
        } = self;
        let path = &snapshot.path;
        temporary.as_file().sync_all()?;
        if crate::cancellation::interrupted() {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        if snapshot.original.is_none() {
            return temporary
                .persist_noclobber(path)
                .map(|_| ())
                .map_err(|e| e.error);
        }

        // Both names are in the same directory. Relative links still resolve after exchange.
        let matches_original = |candidate: &Path| {
            Snapshot::capture(candidate, snapshot.expected_link.clone())
                .is_ok_and(|current| snapshot.same_file(&current))
        };
        let staged = Snapshot::read(temporary.path())?;
        if !matches_original(path) {
            return Err(io::Error::other("file changed before publication"));
        }

        // Neither the forward operation nor rollback leaves the live path empty.
        let exchange = || renameat_with(CWD, temporary.path(), CWD, path, RenameFlags::EXCHANGE);
        exchange()?;
        if matches_original(temporary.path()) {
            return Ok(());
        }

        // An editor won the race. Only discard the exact file we staged.
        let is_staged = |candidate: &Path| {
            Snapshot::read(candidate).is_ok_and(|current| staged.same_file(&current))
        };
        if is_staged(path) && exchange().is_ok() && is_staged(temporary.path()) {
            return Err(io::Error::other("file changed during publication"));
        }
        temporary.disable_cleanup(true);
        let message = format!(
            "concurrent edit preserved in {}",
            temporary.path().display()
        );
        eprintln!("{message}");
        Err(io::Error::other("concurrent change during publication"))
    }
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
