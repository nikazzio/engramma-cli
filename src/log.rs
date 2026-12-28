use crate::{
    Error, Result,
    config::{self, Config},
    picker::{self, Button, Finding, Pane, findings::Report},
    style::Style,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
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

pub(crate) struct RunLog(Option<File>, Option<PathBuf>, bool);

impl RunLog {
    pub(crate) fn disabled() -> Self {
        Self(None, None, false)
    }
    pub(crate) fn start(config: &Config) -> Self {
        use std::env;
        if let Some(path) = env::var_os("ENGRAMMA_LOG_FILE").filter(|p| !p.is_empty()) {
            if path == "/dev/null" {
                return Self::disabled();
            }
            return Self(
                OpenOptions::new()
                    .append(true)
                    .create(true)
                    .mode(0o600)
                    .open(&path)
                    .ok(),
                Some(path.into()),
                false,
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
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    let alternative = format!("{name}-{}.log", std::process::id());
                    match create(alternative.clone()) {
                        Ok(file) => (file, dir.join(alternative)),
                        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                            tempfile::Builder::new()
                                .prefix(&format!("{name}-"))
                                .suffix(".log")
                                .tempfile_in(&dir)
                                .ok()?
                                .keep()
                                .ok()?
                        }
                        Err(_) => return None,
                    }
                }
                Err(_) => return None,
            };
            let keep = config.get("logs_keep").parse().unwrap_or(20);
            for old in recent(&dir).into_iter().skip(keep) {
                if fs::remove_file(&old).is_ok() {
                    let _ = fs::remove_file(old.with_extension("retry"));
                }
            }
            Some((file, path))
        })();
        match file {
            Some((file, path)) => Self(Some(file), Some(path), true),
            None => Self::disabled(),
        }
    }

    pub(crate) fn path(&self) -> Option<&Path> {
        self.0.as_ref()?;
        self.1.as_deref()
    }

    pub(crate) fn enabled(&self) -> bool {
        self.0.is_some()
    }

    pub(crate) fn id(&self) -> Option<&str> {
        if self.2 {
            self.path()?.file_stem()?.to_str()
        } else {
            None
        }
    }

    pub(crate) fn record_retry(&self, stamp: &str) {
        if self.2
            && let Some(path) = self.path()
            && let Ok(mut file) = OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(path.with_extension("retry"))
        {
            let _ = writeln!(file, "{stamp}");
        }
    }

    pub(crate) fn clear_retry(&self) {
        if self.2
            && let Some(path) = self.path()
        {
            let _ = fs::remove_file(path.with_extension("retry"));
        }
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
pub(crate) fn sanitize(line: &str) -> String {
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
    "check", "sync", "setup", "save", "detach", "resolve", "receive", "repair",
];
const SCOPE_PREFIX: &str = "Workspace scope · ";

#[derive(Default)]
struct LogMetadata<'a> {
    command: Option<&'a str>,
    scope: Option<&'a str>,
    outcome: Option<(&'a str, bool)>,
    recorded_outcome: Option<(&'a str, bool)>,
}

fn metadata(body: &str) -> LogMetadata<'_> {
    let mut metadata = LogMetadata::default();
    for line in body.lines().map(str::trim) {
        if let Some(outcome) = line.strip_prefix("Run outcome · ") {
            metadata.recorded_outcome = Some((outcome, outcome != "Completed"));
        }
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
        // Without Unicode the icon before the status is a letter.
        let status = ["o ", "x "]
            .iter()
            .find_map(|icon| status.strip_prefix(icon))
            .unwrap_or(status);
        let outcome = match status {
            "all in place" | "dry run finished" => Some((status, false)),
            "done with warnings" => Some((status, true)),
            _ if status.starts_with("Sync interrupted.") => Some(("Interrupted", true)),
            _ if numeric_problem(status) => Some((status, true)),
            _ if status
                .strip_suffix(" to sync")
                .is_some_and(|count| count.parse::<usize>().is_ok()) =>
            {
                Some((status, true))
            }
            _ => None,
        };
        if let Some(outcome) = outcome {
            metadata.outcome = Some(outcome);
        }
    }
    metadata.outcome = metadata.recorded_outcome.or(metadata.outcome);
    metadata
}

/// Text of the most recent run, for the screen that started it.
pub(crate) fn latest() -> Option<String> {
    file_body(recent(&directory()).first()?).ok()
}

/// Local run history, newest first. Previews change nothing and stay out.
pub(crate) struct LastRuns(Vec<LastRun>);

struct LastRun {
    command: &'static str,
    scope: Vec<String>,
    age: String,
    /// Text of the outcome and whether it left something to look at.
    outcome: Option<(String, bool)>,
}

impl LastRun {
    fn parse(body: &str, age: String) -> Option<Self> {
        let meta = metadata(body);
        if body.lines().take(8).any(|line| line.contains("--dry-run"))
            || matches!(meta.outcome, Some(("dry run finished", _)))
        {
            return None;
        }
        Some(Self {
            command: COMMANDS
                .iter()
                .copied()
                .find(|command| Some(*command) == meta.command)?,
            scope: meta
                .scope
                .map(|scope| scope.split(", ").map(str::to_owned).collect())
                .unwrap_or_default(),
            age,
            outcome: meta
                .outcome
                .map(|(outcome, attention)| (outcome.to_lowercase(), attention)),
        })
    }

    fn covers(&self, name: &str) -> bool {
        self.scope.iter().any(|scope| scope == name)
    }

    fn line(&self, style: &Style) -> picker::Line {
        let (tone, outcome): (picker::TextStyle, _) = match &self.outcome {
            Some((outcome, true)) => (Style::warn, format!("{} {outcome}", style.warning_icon())),
            Some((outcome, false)) => (Style::ok, format!("{} {outcome}", style.ok_icon())),
            None => (Style::dim, "outcome not recorded".into()),
        };
        (tone, format!("{outcome} · {}", self.age))
    }
}

impl LastRuns {
    pub(crate) fn read() -> Self {
        let runs = recent(&directory()).into_iter().filter_map(|path| {
            let age = crate::status::age(path.metadata().ok()?.modified().ok()?);
            LastRun::parse(&file_body(&path).ok()?, age)
        });
        Self(runs.collect())
    }

    /// Outcome of the most recent sync and of the check that followed it.
    pub(crate) fn after_sync(&self, checked: &[String], style: &Style) -> picker::Line {
        // Other terminals can finish work while this app is showing the report.
        if checked.is_empty() {
            return not_recorded();
        }
        let mut attention = false;
        let outcomes = ["sync", "check"]
            .iter()
            .filter_map(|command| {
                let run = self.0.iter().find(|run| {
                    run.command == *command
                        && run.scope.len() == checked.len()
                        && checked.iter().all(|name| run.covers(name))
                })?;
                let (outcome, warned) = run.outcome.as_ref()?;
                attention |= warned;
                Some(format!("{command} {outcome}"))
            })
            .collect::<Vec<_>>()
            .join(" · ");
        if outcomes.is_empty() {
            return not_recorded();
        }
        if attention {
            (
                Style::warn,
                format!("{} Last {outcomes}", style.warning_icon()),
            )
        } else {
            (Style::ok, format!("{} Last {outcomes}", style.ok_icon()))
        }
    }

    pub(crate) fn scoped_line(
        &self,
        command: &str,
        workspace: &str,
        repo: Option<&str>,
        style: &Style,
    ) -> Option<picker::Line> {
        let target = repo.map_or_else(
            || workspace.to_owned(),
            |repo| format!("{workspace}/{repo}"),
        );
        self.0
            .iter()
            .find(|run| run.command == command && run.scope.len() == 1 && run.covers(&target))
            .map(|run| run.line(style))
    }

    /// Most recent run of a command on any target. It names what the run covered,
    /// unless that is the shared files and every workspace present.
    pub(crate) fn latest_line(
        &self,
        command: &str,
        present: &[&str],
        style: &Style,
    ) -> picker::Line {
        let Some(run) = self.0.iter().find(|run| run.command == command) else {
            return not_recorded();
        };
        let (tone, text) = run.line(style);
        // A run that stopped before choosing its targets names none.
        let Some(first) = run.scope.first() else {
            return (tone, text);
        };
        if run.covers("shared") && present.iter().all(|name| run.covers(name)) {
            return (tone, text);
        }
        let more = match run.scope.len() - 1 {
            0 => String::new(),
            count => format!(" and {count} more"),
        };
        (tone, format!("{text} · {first}{more}"))
    }

    /// How the runs of the recorded history ended.
    pub(crate) fn history(&self) -> picker::Line {
        let Some(oldest) = self.0.last() else {
            return not_recorded();
        };
        let outcomes = self.0.iter().filter_map(|run| run.outcome.as_ref());
        let known = outcomes.clone().count();
        let well = outcomes.filter(|(_, attention)| !attention).count();
        let unknown = match self.0.len() - known {
            0 => String::new(),
            count => format!(" · {count} without an outcome"),
        };
        (
            Style::text,
            format!(
                "{well} of {known} ended well{unknown} · oldest {}",
                oldest.age
            ),
        )
    }
}

fn not_recorded() -> picker::Line {
    (Style::dim, "not in the run history".into())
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

fn run_label(path: &Path, body: &str) -> String {
    let meta = metadata(body);
    [
        Some(log_date(path).as_str()),
        meta.command,
        meta.scope,
        meta.outcome.map(|(outcome, _)| outcome),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

fn file_body(path: &Path) -> io::Result<String> {
    let mut bytes = Vec::new();
    open_regular(path)?.read_to_end(&mut bytes)?;
    Ok(sanitize(&String::from_utf8_lossy(&bytes)))
}

fn open_regular(path: &Path) -> io::Result<File> {
    let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits() as i32)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("Run log is not a regular file"));
    }
    Ok(file)
}

fn retry_token(path: &Path) -> Option<String> {
    let mut token = String::new();
    open_regular(&path.with_extension("retry"))
        .ok()?
        .take(66)
        .read_to_string(&mut token)
        .ok()?;
    let token = token.trim_end();
    (token.len() == 64 && token.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| token.to_owned())
}

pub(crate) struct RecordedRetry {
    path: PathBuf,
    stamp: String,
}

impl RecordedRetry {
    pub(crate) fn matching(archive: &Path) -> Option<Self> {
        let stamp = crate::archive_push::retry_stamp(archive).ok()?;
        recent(&directory())
            .into_iter()
            .find(|path| retry_token(path).as_ref() == Some(&stamp))
            .map(|path| Self { path, stamp })
    }

    pub(crate) fn id(&self) -> &str {
        run_id(&self.path)
    }

    pub(crate) fn send(self, archive: &Path, config: &Config, style: &Style) -> Result<()> {
        if retry_token(&self.path).as_ref() != Some(&self.stamp) {
            return Err(Error::fail("Retry is no longer available for this run."));
        }
        // The archive lock and the live push target are checked again by save.
        crate::save::retry_recorded_push(archive, config, style, &self.stamp)?;
        let _ = fs::remove_file(self.path.with_extension("retry"));
        Ok(())
    }
}

fn run_id(path: &Path) -> &str {
    path.file_stem()
        .and_then(|id| id.to_str())
        .unwrap_or("unknown")
}

fn severity(line: &str) -> Option<(&'static str, picker::TextStyle)> {
    let line = line.trim();
    if line.ends_with("[ FAIL ]") || line.contains("archive push failed") {
        Some(("Error", Style::error))
    } else if line.ends_with("[ WARN ]") || line.contains("done with warnings") {
        Some(("Warning", Style::warn))
    } else {
        None
    }
}

fn summary(path: &Path, body: &str) -> Vec<String> {
    let meta = metadata(body);
    let mut lines = vec![
        format!("Run ID: {}", sanitize(run_id(path))),
        format!("Started: {}", log_date(path)),
        format!("Operation: {}", meta.command.unwrap_or("Unknown")),
        format!("Scope: {}", meta.scope.unwrap_or("Not recorded")),
        format!(
            "Outcome: {}",
            meta.outcome.map_or("Not recorded", |(outcome, _)| outcome)
        ),
    ];
    lines.extend(
        body.lines()
            .filter_map(|line| line.strip_prefix("Run summary · ").map(str::to_owned)),
    );
    if retry_token(path).is_some() {
        lines.push(
            "Next step: Send recorded commits from Logs. They are already saved here.".into(),
        );
    }
    lines
}

fn run_finding(path: &Path, body: &str, style: &Style) -> Finding<()> {
    let meta = metadata(body);
    let date = log_date(path);
    let (day, time) = date.split_once(' ').unwrap_or((&date, ""));
    let (outcome, attention) = meta.outcome.unwrap_or(("Not recorded", false));
    let warnings = body
        .lines()
        .filter_map(|line| {
            let (level, tone) = severity(line)?;
            Some((tone, format!("{level} · {}", line.trim())))
        })
        .collect::<Vec<_>>();
    let mut panes = vec![Pane {
        title: "Summary".into(),
        lines: summary(path, body)
            .into_iter()
            .map(|line| (Style::text as picker::TextStyle, line))
            .collect(),
    }];
    if !warnings.is_empty() {
        panes.push(Pane {
            title: "Warnings and errors".into(),
            lines: warnings,
        });
    }
    panes.push(Pane {
        title: "Log".into(),
        lines: body
            .lines()
            .map(|line| (Style::dim as picker::TextStyle, line.into()))
            .collect(),
    });
    Finding {
        group: day.into(),
        mark: if attention {
            (Style::warn, style.warning_icon().into())
        } else {
            (Style::ok, style.ok_icon().into())
        },
        label: [time.get(..5), meta.command, meta.scope, Some(outcome)]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
        attention,
        panes,
        buttons: if retry_token(path).is_some() {
            vec![Button::new("p", "Send recorded commits", ()).suggested("the push failed")]
        } else {
            Vec::new()
        },
        choices: Vec::new(),
    }
}

fn run_path(id: &str) -> Result<PathBuf> {
    if id
        .as_bytes()
        .first()
        .is_none_or(|byte| !byte.is_ascii_alphanumeric())
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(Error::usage("log", "Invalid run ID"));
    }
    let path = directory().join(format!("{id}.log"));
    open_regular(&path).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            Error::fail(format!("Run {id} is not in the local history"))
        } else {
            error.into()
        }
    })?;
    Ok(path)
}

pub(crate) fn show_id(id: &str, verbose: bool) -> Result<()> {
    let path = run_path(id)?;
    let body = file_body(&path)?;
    if verbose {
        io::stdout().lock().write_all(body.as_bytes())?;
    } else {
        for line in summary(&path, &body) {
            println!("{line}");
        }
    }
    Ok(())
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

pub(crate) fn show(style: &Style) -> Result<()> {
    let dir = directory();
    let path = recent(&dir)
        .into_iter()
        .next()
        .ok_or_else(|| no_logs(&dir, style))?;
    io::copy(&mut File::open(path)?, &mut io::stdout().lock())?;
    Ok(())
}

pub(crate) fn browse(
    non_interactive: bool,
    ids: bool,
    explicit: Option<&str>,
    config: &Config,
    style: &Style,
) -> Result<()> {
    let dir = directory();
    let interactive = !ids && use_terminal(non_interactive, style);
    let mut cursor = 0;
    let mut notice = None;
    loop {
        let mut runs = Vec::new();
        for path in recent(&dir) {
            match file_body(&path) {
                Ok(body) => runs.push((path, body)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        if runs.is_empty() {
            return Err(no_logs(&dir, style));
        }
        if !interactive {
            for (path, body) in &runs {
                let label = run_label(path, body);
                if ids {
                    println!("{}\t{label}", sanitize(run_id(path)));
                } else {
                    println!("{label}");
                }
            }
            return Ok(());
        }
        let report = Report {
            title: "Logs",
            summary: notice.take().unwrap_or_else(|| {
                (
                    Style::text as picker::TextStyle,
                    format!(
                        "{} · newest first · {}",
                        crate::report::plural(runs.len(), "run"),
                        config::short(&dir)
                    ),
                )
            }),
            findings: runs
                .iter()
                .map(|(path, body)| run_finding(path, body, style))
                .collect(),
            decision: Vec::new(),
            choosing: false,
        };
        if picker::findings::open(&report, &mut cursor, style)?.is_none() {
            return Ok(());
        }
        let path = &runs[cursor].0;
        if confirm_retry(run_id(path), style)? {
            notice = Some(retry_result(
                retry_from_history(path, explicit, config, style),
                style,
            )?);
        }
    }
}

/// Row that lets a report show the log of the run it describes.
pub(crate) fn finding<A>(path: &Path, style: &Style) -> Option<Finding<A>> {
    let run = run_finding(path, &file_body(path).ok()?, style);
    Some(Finding {
        group: "Log".into(),
        mark: (Style::dim, style.preview().into()),
        label: "Read the log of this run".into(),
        attention: false,
        panes: run.panes,
        buttons: Vec::new(),
        choices: Vec::new(),
    })
}

/// The same question wherever a recorded push can be sent again.
pub(crate) fn confirm_retry(id: &str, style: &Style) -> Result<bool> {
    picker::plan::confirm(
        "Send commits",
        &[Pane {
            title: format!("Send the commits of run {id} · push"),
            lines: vec![(
                Style::text,
                "Pushes the recorded commits only. Later edits stay on this computer.".into(),
            )],
        }],
        "Send recorded commits",
        style,
    )
}

pub(crate) fn retry_id(
    id: &str,
    explicit: Option<&str>,
    config: &Config,
    style: &Style,
) -> Result<()> {
    retry_from_history(&run_path(id)?, explicit, config, style)
}

fn retry_from_history(
    path: &Path,
    explicit: Option<&str>,
    config: &Config,
    style: &Style,
) -> Result<()> {
    let stamp = retry_token(path)
        .ok_or_else(|| Error::fail("Retry is no longer available for this run."))?;
    let archive = crate::archive::select(explicit)?;
    RecordedRetry {
        path: path.to_owned(),
        stamp,
    }
    .send(&archive, config, style)
}

pub(crate) fn retry_result(outcome: Result<()>, style: &Style) -> Result<picker::Line> {
    match outcome {
        Ok(()) => Ok((
            Style::ok,
            format!(
                "{} Archive push confirmed. The recorded commits were sent.",
                style.ok_icon()
            ),
        )),
        Err(error) if error.code == 130 => Err(error),
        Err(error) => Ok((
            Style::warn,
            format!(
                "{} Not sent. {}",
                style.warning_icon(),
                sanitize(&error.message)
            ),
        )),
    }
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

    fn runs(bodies: &[&str]) -> LastRuns {
        LastRuns(
            bodies
                .iter()
                .enumerate()
                .filter_map(|(age, body)| LastRun::parse(body, format!("{age} days ago")))
                .collect(),
        )
    }

    #[test]
    fn history_counts_only_recorded_outcomes_and_leaves_previews_out() {
        let style = Style::test();
        let runs = runs(&[
            "engramma  check  · complete check\nWorkspace scope · demo/alpha\n o all in place  · 0s\n",
            "Engramma · sync · --dry-run plan\nWorkspace scope · demo\n",
            "engramma  sync\nWorkspace scope · demo, shared\nRun outcome · Partially completed\n",
            "Engramma · receive\nEngramma · receive · result 0\n",
            "Engramma · save demo\n",
        ]);
        assert_eq!(
            runs.history().1,
            "2 of 3 ended well · 1 without an outcome · oldest 4 days ago"
        );
        let latest = |command, present: &[&str]| runs.latest_line(command, present, &style).1;
        assert_eq!(
            latest("check", &["demo"]),
            "o all in place · 0 days ago · demo/alpha"
        );
        assert_eq!(
            latest("sync", &["demo"]),
            "! partially completed · 2 days ago"
        );
        assert_eq!(
            latest("sync", &["demo", "second"]),
            "! partially completed · 2 days ago · demo and 1 more"
        );
        assert!(runs.scoped_line("check", "shared", None, &style).is_none());
        for repo in [None, Some("alpha"), Some("beta")] {
            assert!(runs.scoped_line("sync", "demo", repo, &style).is_none());
        }
        let workspace = self::runs(&[
            "Engramma · check\nWorkspace scope · demo\nRun outcome · Partially completed\n",
        ]);
        assert!(
            workspace
                .scoped_line("check", "demo", None, &style)
                .unwrap()
                .1
                .contains("partially completed")
        );
        assert!(
            workspace
                .scoped_line("check", "demo", Some("alpha"), &style)
                .is_none()
        );
        assert_eq!(LastRuns(Vec::new()).history().1, "not in the run history");
    }

    #[test]
    fn post_sync_notice_excludes_other_targets() {
        let style = Style::test();
        let runs = runs(&[
            "engramma  sync\nWorkspace scope · shared\nRun outcome · Completed\n",
            "engramma  check\nWorkspace scope · demo/beta\nRun outcome · Failed\n",
            "engramma  sync\nWorkspace scope · demo, shared\nRun outcome · Failed\n",
            "engramma  check\nWorkspace scope · demo/alpha\n o all in place  · 0s\n",
            "engramma  sync\nWorkspace scope · demo/alpha\nRun outcome · Completed\n",
        ]);
        assert_eq!(
            runs.after_sync(&["demo/alpha".into()], &style).1,
            "o Last sync completed · check all in place"
        );
        assert_eq!(
            runs.after_sync(&["demo".into()], &style).1,
            "not in the run history"
        );
        assert_eq!(
            runs.after_sync(&["demo".into(), "shared".into()], &style).1,
            "! Last sync failed"
        );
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
