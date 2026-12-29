//! Receives the archive without touching the projects. With --dry-run it only
//! refreshes what is known about the remote. The CLI and the app share it.
use crate::{
    Error, Result, archive,
    archive_overview::Overview,
    archive_sync,
    cancellation::Cancellation,
    config::Config,
    git::Repository,
    log::RunLog,
    memory_report::MemoryReport,
    picker::{self, Line},
    profile::ComputerProfile,
    report::plural,
    style::Style,
};
use std::path::Path;

pub(crate) enum Outcome {
    NoRemote,
    Unreachable,
    Current,
    /// Refreshed only: these commits are waiting.
    Waiting(usize),
    Received(usize),
    Diverged,
    /// Local edits would be overwritten.
    Kept(usize),
}

impl Outcome {
    fn failed(&self) -> bool {
        matches!(
            self,
            Self::NoRemote | Self::Unreachable | Self::Diverged | Self::Kept(_)
        )
    }

    fn name(&self) -> (&'static str, usize) {
        match self {
            Self::NoRemote => ("no_remote", 0),
            Self::Unreachable => ("unreachable", 0),
            Self::Current => ("current", 0),
            Self::Waiting(count) => ("waiting", *count),
            Self::Received(count) => ("received", *count),
            Self::Diverged => ("diverged", 0),
            Self::Kept(count) => ("kept_local_edits", *count),
        }
    }

    pub(crate) fn line(&self, host: &str, style: &Style) -> Line {
        let text = match self {
            Self::NoRemote => "No remote configured for the archive".into(),
            Self::Unreachable => format!(
                "{host} cannot be reached. Check network and SSH key. Showing the previous state."
            ),
            Self::Current => format!("Nothing to receive from {host}"),
            Self::Waiting(count) => format!("{} to receive from {host}", plural(*count, "commit")),
            Self::Received(count) => format!(
                "Received {} from {host}. Sync applies new files to the projects.",
                plural(*count, "commit")
            ),
            Self::Diverged => format!(
                "Both sides have new commits. Nothing received. Align this computer with {host} first."
            ),
            Self::Kept(count) => format!(
                "{} not received: they change files edited here. Save or undo those edits first.",
                plural(*count, "commit")
            ),
        };
        if self.failed() {
            (Style::warn, format!("{} {text}", style.warning_icon()))
        } else {
            (Style::ok, format!("{} {text}", style.ok_icon()))
        }
    }
}

fn receive(
    archive: &Path,
    config: &Config,
    style: &Style,
    refresh_only: bool,
    approved: Option<&crate::review::ArchiveChanges>,
    cancel: &Cancellation,
) -> Result<Outcome> {
    let _lock = archive::lock(archive)?;
    let git = Repository::new(archive);
    if !git.has_upstream()? {
        return Ok(Outcome::NoRemote);
    }
    picker::phase("Contacting the archive remote");
    if refresh_only {
        if !git.fetch_archive(config.get("fetch_timeout").parse().unwrap_or(30), cancel)? {
            return Ok(Outcome::Unreachable);
        }
        crate::archive_format::incoming(&git)?;
        return Ok(match git.commit_count("HEAD..@{upstream}")? {
            0 => Outcome::Current,
            count => Outcome::Waiting(count),
        });
    }
    let mut log = RunLog::start(config);
    log.line("Engramma · receive");
    let mut memory = MemoryReport::default();
    let before = git.read(&["rev-parse", "HEAD"])?;
    let result = archive_sync::receive(
        archive,
        config,
        &mut log,
        &mut memory,
        &crate::activity::Activity::new(config, style, true),
        cancel,
        approved.map_or(
            archive_sync::ReceiveMode::Quiet,
            archive_sync::ReceiveMode::Reviewed,
        ),
    );
    memory.finish(&mut log);
    let outcome = result.and_then(|reached| {
        if !reached {
            return Ok(Outcome::Unreachable);
        }
        let waiting = git.commit_count("HEAD..@{upstream}")?;
        if waiting == 0 {
            let before = String::from_utf8_lossy(&before);
            let received = git.commit_count(&format!("{}..HEAD", before.trim()))?;
            Ok(if received == 0 {
                Outcome::Current
            } else {
                Outcome::Received(received)
            })
        } else if git.commit_count("@{upstream}..HEAD")? > 0 {
            Ok(Outcome::Diverged)
        } else {
            Ok(Outcome::Kept(waiting))
        }
    });
    let code = match &outcome {
        Ok(outcome) => {
            log.line(&format!(
                "Run summary · {}",
                outcome.line("the remote", style).1
            ));
            u8::from(outcome.failed())
        }
        Err(error) => error.code,
    };
    log.line(&format!("Engramma · receive · result {code}"));
    outcome
}

pub(crate) fn run(
    explicit: Option<&str>,
    words: &[&str],
    config: &Config,
    style: &Style,
    json: bool,
) -> Result<()> {
    let refresh_only = match words {
        [] => false,
        ["-n" | "--dry-run"] => true,
        _ => {
            return Err(Error::usage(
                "receive",
                "Expected no arguments or --dry-run",
            ));
        }
    };
    let archive = archive::locate(explicit)?;
    crate::archive_format::check_receivable(&archive)?;
    let outcome = receive(
        &archive,
        config,
        style,
        refresh_only,
        None,
        &Cancellation::new()?,
    )?;
    let claude_memory = match ComputerProfile::load(&archive, config, style) {
        Ok(profile) => profile.agents.claude_memory,
        // The waiting commits can make the archive readable: list them.
        Err(_) if matches!(outcome, Outcome::Waiting(_)) => false,
        Err(error) => return Err(error),
    };
    let overview = Overview::load(&archive, claude_memory)?;
    let (tone, text) = outcome.line(overview.host(), style);
    if json {
        let (name, commits) = outcome.name();
        let files = overview
            .branch
            .iter()
            .filter(|_| matches!(outcome, Outcome::Waiting(_)))
            .flat_map(|branch| &branch.incoming)
            .map(|file| serde_json::json!({"path": file.path, "change": file.change.name()}))
            .collect::<Vec<_>>();
        let result = if outcome.failed() {
            Err(Error::fail(text.trim_start_matches(style.warning_icon())))
        } else {
            Ok(())
        };
        return crate::output::report(
            "receive",
            serde_json::json!({"outcome": name, "commits": commits, "files": files}),
            result,
        );
    }
    println!(" {}", tone(style, &text));
    if matches!(outcome, Outcome::Waiting(_)) {
        for file in overview.branch.iter().flat_map(|branch| &branch.incoming) {
            println!(
                "   {} {}",
                file.change.tone()(style, file.change.mark()),
                crate::log::sanitize(&file.path)
            );
        }
        println!("   receive: {}", style.command("eng receive"));
    }
    if outcome.failed() {
        Err(Error::fail(""))
    } else {
        Ok(())
    }
}

/// Runs behind the progress screen. Cancelling leaves the archive as it was.
pub(crate) fn app(
    archive: &Path,
    config: &Config,
    host: &str,
    approved: Option<&crate::review::ArchiveChanges>,
    style: &Style,
) -> Result<Line> {
    let refresh_only = approved.is_none();
    let cancel = Cancellation::new()?;
    let screen = picker::ScanBrowser::open(
        if refresh_only { "Refresh" } else { "Receive" },
        if refresh_only {
            "Reads the archive remote. Your files stay as they are.".into()
        } else {
            "Updates the archive on this computer. Projects stay as they are.".into()
        },
        style,
        true,
    )?;
    let outcome = receive(archive, config, style, refresh_only, approved, &cancel);
    drop(screen);
    match outcome {
        Ok(outcome) => Ok(outcome.line(host, style)),
        Err(error) if error.code == 130 => Ok((Style::warn, "Canceled. Nothing received.".into())),
        Err(error) => Ok((
            Style::warn,
            format!("{} {}", style.warning_icon(), error.message),
        )),
    }
}
