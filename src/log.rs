use crate::{
    Error, Result,
    config::{self, Config},
    picker::{self, InspectEntry, InspectView},
    style::Style,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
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

    pub(crate) fn record_scope(&mut self, names: &[&str]) {
        if !names.is_empty() {
            self.line(&format!("{SCOPE_PREFIX}{}", names.join(", ")));
        }
    }

    pub(crate) fn line(&mut self, line: &str) {
        if let Some(file) = &mut self.0 {
            let _ = writeln!(file, "{}", sanitize(line));
        }
    }
}

// Strip terminal commands before matching URLs so formatting cannot split a credential.
fn sanitize(line: &str) -> String {
    static ESCAPES: OnceLock<regex::Regex> = OnceLock::new();
    static REMOTES: OnceLock<regex::Regex> = OnceLock::new();
    let escapes = ESCAPES.get_or_init(|| {
        regex::Regex::new(
        r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)?)|[\x00-\x08\x0b-\x1f\x7f-\x9f]"
    ).expect("terminal escape pattern")
    });
    let remotes = REMOTES.get_or_init(|| {
        regex::Regex::new(r"(?i)(?:[a-z][a-z0-9+.-]*://|[\w.-]+@[\w.-]+:)[^\s]+")
            .expect("remote URL pattern")
    });
    let plain = escapes.replace_all(line, "");
    remotes.replace_all(&plain, "[url]").into_owned()
}

const COMMANDS: &[&str] = &[
    "sync global",
    "check",
    "sync",
    "setup",
    "save",
    "detach",
    "resolve",
];
const SCOPE_PREFIX: &str = "Workspace scope · ";

#[derive(Default)]
struct LogMetadata<'a> {
    command: Option<&'a str>,
    scope: Option<&'a str>,
    outcome: Option<(&'a str, bool)>,
}

fn metadata(body: &str) -> LogMetadata<'_> {
    let mut metadata = LogMetadata::default();
    for line in body.lines().map(str::trim) {
        let heading = ["Engramma · ", "engramma · ", "engramma  ", "◆  "]
            .into_iter()
            .find_map(|prefix| line.strip_prefix(prefix));
        if let Some(heading) = heading
            && let Some(command) = COMMANDS.iter().copied().find(|command| {
                heading
                    .strip_prefix(command)
                    .is_some_and(|tail| tail.is_empty() || tail.starts_with(' '))
            })
        {
            metadata.command = metadata.command.or(Some(command));
            let suffix = heading[command.len()..].trim_start();
            if let Some(code) = suffix
                .strip_prefix("· result ")
                .and_then(|code| code.parse::<u8>().ok())
            {
                metadata.outcome = Some(match code {
                    0 => ("Completed", false),
                    129 | 130 | 143 => ("Interrupted", true),
                    _ => ("Failed", true),
                });
            } else if command == "save" && crate::archive::valid_workspace(suffix) {
                metadata.scope = metadata.scope.or(Some(suffix));
            }
        }
        if let Some(scope) = line
            .strip_prefix(SCOPE_PREFIX)
            .filter(|scope| !scope.is_empty())
        {
            metadata.scope = Some(scope);
        }
        let status = line.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
        let status = status
            .split_once(" · ")
            .map_or(status, |(status, _)| status)
            .trim_end();
        let outcome = match status {
            "all in place" | "dry run finished" => Some((status, false)),
            "done with warnings" => Some((status, true)),
            _ if status.starts_with("Sync interrupted.") => Some(("Interrupted", true)),
            _ if numeric_problem(status) => Some((status, true)),
            _ => None,
        };
        if let Some(outcome) = outcome {
            metadata.outcome = Some(outcome);
        }
    }
    metadata
}

fn numeric_problem(line: &str) -> bool {
    line.split_once(' ').is_some_and(|(count, rest)| {
        count.parse::<usize>().is_ok() && matches!(rest, "problem to solve" | "problems to solve")
    })
}

fn log_date(path: &Path) -> String {
    let name = path
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("log");
    if let Some(stamp) = name.get(..17)
        && stamp.bytes().enumerate().all(|(index, byte)| {
            if [4, 7, 10].contains(&index) {
                byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        })
    {
        return format!(
            "{} {}:{}:{}",
            &stamp[..10],
            &stamp[11..13],
            &stamp[13..15],
            &stamp[15..17]
        );
    }
    sanitize(name)
}

fn entry(path: &Path, body: &str, include_lines: bool) -> InspectEntry {
    let meta = metadata(body);
    let date = log_date(path);
    let title = [Some(date.as_str()), meta.command, meta.scope]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    let label = if let Some((outcome, _)) = meta.outcome {
        format!("{title} · {outcome}")
    } else {
        title
    };
    let attention = meta.outcome.is_some_and(|(_, attention)| attention);
    InspectEntry {
        title: label.clone(),
        label,
        tone: if attention { Style::warn } else { Style::text },
        attention,
        children: Vec::new(),
        lines: if include_lines {
            body.lines()
                .map(|line| (Style::text as picker::TextStyle, line.into()))
                .collect()
        } else {
            Vec::new()
        },
    }
}

fn file_body(path: &Path) -> io::Result<String> {
    let bytes = fs::read(path)?;
    Ok(sanitize(&String::from_utf8_lossy(&bytes)))
}

fn use_terminal(non_interactive: bool, style: &Style) -> bool {
    crate::terminal_prompt::interactive(non_interactive || style.plain)
        && config::variable("TERM")
            .as_deref()
            .is_some_and(|term| term != "dumb")
}

fn no_logs(dir: &Path, style: &Style) -> Error {
    Error::fail(format!(
        " {} no log in {}",
        style.error(style.error_icon()),
        style.file(&config::short(dir))
    ))
}

pub(crate) fn show(non_interactive: bool, style: &Style) -> Result<()> {
    let dir = directory();
    let path = recent(&dir)
        .into_iter()
        .next()
        .ok_or_else(|| no_logs(&dir, style))?;
    if use_terminal(non_interactive, style) {
        let body = file_body(&path)?;
        let item = entry(&path, &body, true);
        picker::read_report(
            InspectView {
                title: "Latest log",
                scope: &config::short(&path),
                overview: &format!("{} lines", item.lines.len()),
                entries: &[],
            },
            &item,
            style,
        )?;
    } else {
        io::copy(&mut File::open(path)?, &mut io::stdout().lock())?;
    }
    Ok(())
}

pub(crate) fn browse(non_interactive: bool, style: &Style) -> Result<()> {
    let dir = directory();
    let interactive = use_terminal(non_interactive, style);
    let mut entries = Vec::new();
    for path in recent(&dir) {
        let body = match file_body(&path) {
            Ok(body) => body,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        entries.push(entry(&path, &body, interactive));
    }
    if entries.is_empty() {
        return Err(no_logs(&dir, style));
    }
    if interactive {
        picker::inspect(
            InspectView {
                title: "Log history",
                scope: &config::short(&dir),
                overview: &format!("{} logs · newest first", entries.len()),
                entries: &entries,
            },
            style,
        )?;
    } else {
        for item in entries {
            println!("{}", item.label);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_metadata_reads_legacy_and_current_headings() {
        let legacy = metadata(
            "Engramma · save studio
Engramma · save · result 0
",
        );
        assert_eq!(legacy.command, Some("save"));
        assert_eq!(legacy.scope, Some("studio"));
        assert_eq!(legacy.outcome, Some(("Completed", false)));

        let current = metadata(
            "engramma  sync  · host · archive
Workspace scope · studio, docs
 ! done with warnings  · 1s
",
        );
        assert_eq!(current.command, Some("sync"));
        assert_eq!(current.scope, Some("studio, docs"));
        assert_eq!(current.outcome, Some(("done with warnings", true)));

        let early = metadata(
            "Engramma · sync · result 130
",
        );
        assert_eq!(early.outcome, Some(("Interrupted", true)));
        assert_eq!(metadata("unknown format").command, None);
    }

    #[test]
    fn log_date_accepts_process_suffix_and_legacy_name() {
        assert_eq!(
            log_date(Path::new("2026-04-19-123456-321.log")),
            "2026-04-19 12:34:56"
        );
        assert_eq!(log_date(Path::new("old-name.log")), "old-name");
    }
}
