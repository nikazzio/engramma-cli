use crate::{
    Error, Result,
    config::{self, Config},
    style::Style,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, IsTerminal, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

fn directory() -> PathBuf {
    config::directory("XDG_STATE_HOME", ".local/state").join("engramma/logs")
}

fn recent(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !entry.file_type().is_ok_and(|kind| kind.is_file())
                || !entry.file_name().to_string_lossy().ends_with(".log")
            {
                continue;
            }
            if let Ok(modified) = entry.metadata().and_then(|metadata| metadata.modified()) {
                files.push((modified, path));
            }
        }
    }
    files.sort_unstable_by(|a, b| b.cmp(a));
    files.into_iter().map(|(_, path)| path).collect()
}

pub(crate) struct RunLog(Option<File>, Option<PathBuf>);

impl RunLog {
    pub(crate) fn disabled() -> Self {
        Self(None, None)
    }
    pub(crate) fn start(config: &Config) -> Self {
        use std::env;
        if let Some(path) = env::var_os("ENGRAMMA_LOG_FILE").filter(|p| !p.is_empty()) {
            if path == "/dev/null" {
                return Self(None, None);
            }
            return Self(
                OpenOptions::new()
                    .append(true)
                    .create(true)
                    .mode(0o600)
                    .open(&path)
                    .ok(),
                Some(path.into()),
            );
        }
        let dir = directory();
        let file = (|| {
            fs::create_dir_all(&dir).ok()?;
            let date = Command::new("date").arg("+%Y-%m-%d-%H%M%S").output().ok()?;
            if !date.status.success() {
                return None;
            }
            let name = std::str::from_utf8(&date.stdout).ok()?.trim_end();
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
                return None;
            }
            let create = |name| {
                OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .mode(0o600)
                    .open(dir.join(name))
            };
            let first = format!("{name}.log");
            let (file, path) = match create(first.clone()) {
                Ok(file) => (file, dir.join(first)),
                Err(_) => {
                    let alternative = format!("{name}-{}.log", std::process::id());
                    (create(alternative.clone()).ok()?, dir.join(alternative))
                }
            };
            let keep = config.get("logs_keep").parse().unwrap_or(20);
            for old in recent(&dir).into_iter().skip(keep) {
                let _ = fs::remove_file(old);
            }
            Some((file, path))
        })();
        match file {
            Some((file, path)) => Self(Some(file), Some(path)),
            None => Self(None, None),
        }
    }

    pub(crate) fn path(&self) -> Option<&Path> {
        self.0.as_ref()?;
        self.1.as_deref()
    }

    pub(crate) fn enabled(&self) -> bool {
        self.0.is_some()
    }

    pub(crate) fn line(&mut self, line: &str) {
        static URL: OnceLock<Option<regex::Regex>> = OnceLock::new();
        if let Some(file) = &mut self.0 {
            static ANSI: OnceLock<regex::Regex> = OnceLock::new();
            let plain = ANSI
                .get_or_init(|| {
                    regex::Regex::new(r"\x1b\[[0-9;]*m").expect("constant color pattern")
                })
                .replace_all(line, "");
            let line = plain.as_ref();
            let safe = URL
                .get_or_init(|| regex::Regex::new(r"[a-zA-Z]+://[^\s\x00-\x1f\x7f]+").ok())
                .as_ref()
                .map_or_else(
                    || std::borrow::Cow::Borrowed(line),
                    |regex| regex.replace_all(line, "[url]"),
                );
            let _ = writeln!(file, "{safe}");
        }
    }
}

pub(crate) fn show(non_interactive: bool, style: &Style) -> Result<()> {
    let dir = directory();
    let path = recent(&dir).into_iter().next().ok_or_else(|| {
        Error::fail(format!(
            " {} no log in {}",
            style.error("✗"),
            style.file(&config::short(&dir))
        ))
    })?;
    if !non_interactive && io::stdout().is_terminal() {
        let pager = config::variable("PAGER").unwrap_or_else(|| "less".into());
        let mut words = pager.split_whitespace();
        let program = words.next().unwrap_or("less");
        let status = Command::new(program).args(words).arg(path).status()?;
        if !status.success() {
            return Err(Error::invalid_status(status));
        }
    } else {
        io::copy(&mut fs::File::open(path)?, &mut io::stdout().lock())?;
    }
    Ok(())
}
