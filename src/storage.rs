use std::{
    fs::{self, File, TryLockError},
    io::{self, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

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
}

impl Snapshot {
    pub(crate) fn read(path: &Path) -> io::Result<Self> {
        let original = match fs::symlink_metadata(path) {
            Ok(m) if m.is_file() => Some(Original {
                bytes: fs::read(path)?,
                mode: m.mode(),
                inode: m.ino(),
                device: m.dev(),
            }),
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
        })
    }

    pub(crate) fn text(&self) -> io::Result<Option<&str>> {
        self.original
            .as_ref()
            .map(|o| {
                std::str::from_utf8(&o.bytes)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
            })
            .transpose()
    }

    pub(crate) fn publish(self, bytes: &[u8]) -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = self
            .path
            .parent()
            .ok_or_else(|| io::Error::other("missing parent directory"))?;
        fs::create_dir_all(dir)?;
        let mut temp = NamedTempFile::new_in(dir)?;
        temp.write_all(bytes)?;
        if let Some(old) = &self.original {
            if old.mode & 0o222 == 0 {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            }
            temp.as_file()
                .set_permissions(fs::Permissions::from_mode(old.mode & 0o777))?;
            if self != Self::read(&self.path)? {
                return Err(io::Error::other("file changed during update"));
            }
            temp.persist(&self.path).map_err(|e| e.error)?;
        } else {
            temp.persist_noclobber(&self.path).map_err(|e| e.error)?;
        }
        Ok(())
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
