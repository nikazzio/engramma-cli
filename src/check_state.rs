//! Safe summaries of completed checks. Counts always come from
//! the current checkout and its tracking refs, never from a saved plan or log.
use crate::{
    checkout, config, status, storage,
    workspace_checks::{Audit, Status},
};
use std::{
    fs, io,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const DAY: u64 = 86400;
const RETENTION: u64 = 30 * DAY;

#[derive(Clone, Copy, Default)]
pub(crate) struct History {
    success: Option<SystemTime>,
    failure: Option<SystemTime>,
}

impl History {
    pub fn failed(self) -> bool {
        self.failure.is_some()
    }

    pub fn summary(self) -> String {
        match self.success {
            Some(time) => {
                let stale = time.elapsed().is_ok_and(|age| age.as_secs() >= DAY);
                format!(
                    "Last successful fetch · {}{}",
                    status::age(time),
                    if stale { " (stale)" } else { "" }
                )
            }
            None => "Last successful fetch · unknown".into(),
        }
    }

    pub fn failure(self) -> Option<String> {
        self.failure
            .map(|time| format!("Remote check failed · {}", status::age(time)))
    }

    fn decode(bytes: &[u8], now: u64) -> Self {
        let Ok([success, failure]) = serde_json::from_slice::<[u64; 2]>(bytes) else {
            return Self::default();
        };
        let valid = |t| t > 0 && t <= now && now - t < RETENTION;
        Self {
            success: valid(success).then(|| UNIX_EPOCH + Duration::from_secs(success)),
            failure: (valid(failure) && failure >= success)
                .then(|| UNIX_EPOCH + Duration::from_secs(failure)),
        }
    }
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn directory() -> PathBuf {
    config::directory("XDG_STATE_HOME", ".local/state").join("engramma/checks/v1")
}

// Never prune on dashboard reads. Obsolete targets become unreachable as soon
// as their identity changes, and their files expire with other old records.
fn prune_expired(root: &Path) {
    for kind in ["repository", "archive", "context"] {
        let dir = root.join(kind);
        if dir.is_symlink() {
            continue;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.len() == 64
                && name.as_encoded_bytes().iter().all(u8::is_ascii_hexdigit)
                && let Ok(metadata) = entry.metadata()
                && metadata.is_file()
                && metadata.len() <= 64
                && let Ok(time) = metadata.modified()
                && time.elapsed().is_ok_and(|age| age.as_secs() >= RETENTION)
                && let Ok(snapshot) = storage::Snapshot::read(&entry.path())
                && entry
                    .metadata()
                    .is_ok_and(|current| current.modified().ok() == Some(time))
            {
                let _ = snapshot.remove();
            }
        }
    }
}

pub(crate) struct Target<'a> {
    pub archive: &'a Path,
    pub name: &'a str,
    pub path: &'a Path,
    pub url: &'a str,
}

impl Target<'_> {
    pub fn key(&self) -> io::Result<Key> {
        // Distinguish checkouts replaced at the same path and shared state homes.
        let mut key =
            fs::read("/etc/machine-id").or_else(|_| fs::read("/proc/sys/kernel/hostname"))?;
        for path in [self.archive, self.path] {
            let metadata = path.metadata()?;
            key.extend_from_slice(&metadata.dev().to_le_bytes());
            key.extend_from_slice(&metadata.ino().to_le_bytes());
            key.extend_from_slice(path.as_os_str().as_encoded_bytes());
            key.push(0);
        }
        key.extend_from_slice(self.name.as_bytes());
        key.push(0);
        key.extend_from_slice(checkout::display_url(self.url).as_bytes());
        Ok(Key(storage::hash(&key)?))
    }

    pub fn saved(&self) -> (History, Option<Context>) {
        if directory().is_dir()
            && let Ok(key) = self.key()
        {
            return (key.read(), key.context());
        }
        (History::default(), None)
    }
}

pub(crate) struct Key(String);

#[derive(Clone, Copy)]
pub(crate) struct Context {
    pub checked: SystemTime,
    pub memory_index: bool,
}

impl Context {
    pub fn label(self) -> &'static str {
        if self.memory_index {
            "Claude memory index needs review"
        } else {
            "Project context needs review"
        }
    }
}

impl Key {
    fn path(&self, kind: &str) -> PathBuf {
        directory().join(kind).join(&self.0)
    }

    fn snapshot(&self, kind: &str) -> io::Result<storage::Snapshot> {
        static CLEANUP: std::sync::Once = std::sync::Once::new();
        CLEANUP.call_once(|| prune_expired(&directory()));
        let path = self.path(kind);
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path.parent().unwrap())?;
        storage::Snapshot::read(&path)
    }

    pub fn archive(dir: &Path, upstream: &str, url: &[u8]) -> io::Result<Self> {
        Target {
            archive: dir,
            name: upstream,
            path: dir,
            url: String::from_utf8_lossy(url).trim(),
        }
        .key()
    }

    // Git owns the age of the last successful FETCH_HEAD. Keep only the
    // unanswered failure here, independently of every checkout.
    pub fn record_archive(&self, success: bool) -> io::Result<()> {
        if success {
            return self.clear("archive");
        }
        let bytes = serde_json::to_vec(&seconds(SystemTime::now()))?;
        self.snapshot("archive")?.publish(&bytes)
    }

    fn clear(&self, kind: &str) -> io::Result<()> {
        let path = self.path(kind);
        if path.exists() {
            storage::Snapshot::read(&path)?.remove()?;
        }
        Ok(())
    }

    pub fn archive_failure(dir: &Path, upstream: &str, url: &[u8]) -> Option<SystemTime> {
        if !directory().join("archive").is_dir() {
            return None;
        }
        let path = Self::archive(dir, upstream, url).ok()?.path("archive");
        let snapshot = storage::Snapshot::read(&path).ok()?;
        let timestamp: u64 = serde_json::from_slice(snapshot.bytes()?).ok()?;
        let age = seconds(SystemTime::now()).checked_sub(timestamp)?;
        (age < RETENTION).then(|| UNIX_EPOCH + Duration::from_secs(timestamp))
    }

    fn context(&self) -> Option<Context> {
        let snapshot = storage::Snapshot::read(&self.path("context")).ok()?;
        let (timestamp, memory_index): (u64, bool) =
            serde_json::from_slice(snapshot.bytes()?).ok()?;
        let age = seconds(SystemTime::now()).checked_sub(timestamp)?;
        (age < RETENTION).then(|| Context {
            checked: UNIX_EPOCH + Duration::from_secs(timestamp),
            memory_index,
        })
    }

    // Only completed inspections of this repository can replace its summary.
    // The full check stays in memory because notices may contain private paths.
    pub fn record_context(&self, audit: &Audit, repo: &str) -> io::Result<()> {
        let mut warnings = audit
            .items
            .iter()
            .filter(|item| {
                item.repo.as_deref() == Some(repo)
                    && item.section == Some("context health")
                    && matches!(
                        item.status,
                        Status::Problem | Status::Warning | Status::Error
                    )
            })
            .peekable();
        if warnings.peek().is_none() {
            return self.clear("context");
        }
        let bytes = serde_json::to_vec(&(
            seconds(SystemTime::now()),
            warnings.any(|item| item.memory_index),
        ))?;
        self.snapshot("context")?.publish(&bytes)
    }

    pub fn read(&self) -> History {
        if let Ok(snapshot) = storage::Snapshot::read(&self.path("repository"))
            && let Some(bytes) = snapshot.bytes()
        {
            return History::decode(bytes, seconds(SystemTime::now()));
        }
        History::default()
    }

    /// Cache failures must never turn a successful Git operation into a failure.
    pub fn record(&self, success: bool) -> io::Result<History> {
        let snapshot = self.snapshot("repository")?;
        let now = seconds(SystemTime::now());
        let previous = History::decode(snapshot.bytes().unwrap_or_default(), now);
        let times = if success {
            [now, 0]
        } else {
            [previous.success.map_or(0, seconds), now]
        };
        let bytes = serde_json::to_vec(&times)?;
        snapshot.publish(&bytes)?;
        Ok(History::decode(&bytes, now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_preserves_recent_and_unrelated_files() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("repository");
        fs::create_dir(&dir).unwrap();
        let old = dir.join("a".repeat(64));
        let current = dir.join("b".repeat(64));
        let unrelated = dir.join("unrelated");
        for path in [&old, &unrelated] {
            fs::File::create(path)
                .unwrap()
                .set_modified(UNIX_EPOCH)
                .unwrap();
        }
        fs::write(&current, "[1,0]").unwrap();
        prune_expired(temp.path());
        assert!(!old.exists());
        assert!(current.exists() && unrelated.exists());
    }

    #[test]
    fn a_recent_failure_outlives_expired_success() {
        let now = RETENTION + 100;
        let history = History::decode(format!("[100,{now}]").as_bytes(), now);
        assert!(history.failed());
        assert!(history.success.is_none());
        let cleared = History::decode(b"[101,100]", now);
        assert!(!cleared.failed());
        assert!(cleared.success.is_some());
    }

    #[test]
    fn corrupt_or_future_records_do_not_claim_success() {
        for bytes in ["invalid", "[999,0]", "[0,0]", "[1]"] {
            let history = History::decode(bytes.as_bytes(), 100);
            assert!(history.success.is_none());
            assert!(!history.failed());
        }
    }
}
