mod agents;
mod links;
mod targets;
mod uninstall;

pub(crate) use agents::{profile_transition, release_integration};

use crate::{
    Error, Result, archive, archive_config,
    cancellation::Cancellation,
    config::{self, Config, Workspace, WorkspacePaths},
    destination,
    log::RunLog,
    report, session,
    style::Style,
    workspace_checks::{Audit, AuditScope, Mode, Notice, Status},
};
use links::Detacher;
use std::{path::Path, time::Instant};

const USAGE: &str = "Usage: eng detach <workspace | shared | all>";

struct Request<'a> {
    target: &'a str,
    dry: bool,
    uninstall: bool,
    verbose: bool,
}

impl<'a> Request<'a> {
    fn parse(words: &[&'a str]) -> Result<Self> {
        let mut target = None;
        let (mut dry, mut uninstall, mut verbose) = (false, false, false);
        for &word in words {
            match word {
                "-n" | "--dry-run" => dry = true,
                "-v" | "--verbose" => verbose = true,
                "--uninstall" => uninstall = true,
                flag if flag.starts_with('-') => {
                    return Err(Error::usage("detach", format!("Unknown option: {flag}")));
                }
                name if target.is_none() => target = Some(name),
                _ => return Err(Error::usage("detach", USAGE)),
            }
        }
        let target = target.ok_or_else(|| Error::usage("detach", USAGE))?;
        if uninstall && target != "all" {
            return Err(Error::usage(
                "detach",
                "--uninstall works only with detach all",
            ));
        }
        Ok(Self {
            target,
            dry,
            uninstall,
            verbose,
        })
    }
}

/// How the results are printed.
#[derive(Clone, Copy)]
struct View<'a> {
    style: &'a Style,
    width: usize,
    verbose: bool,
}

impl View<'_> {
    fn block(self, title: &str, detail: &str, items: &[Notice]) {
        report::block(
            title,
            detail,
            items,
            self.style,
            self.width,
            self.verbose,
            !items.is_empty(),
        );
    }
}

/// Shows what would change and asks, unless the caller already approved it.
pub(crate) fn run(
    explicit: Option<&str>,
    words: &[&str],
    config: &Config,
    style: &Style,
    interactive: bool,
) -> Result<()> {
    let yes = |word: &&str| matches!(*word, "-y" | "--yes");
    let dry = words.iter().any(|word| matches!(*word, "-n" | "--dry-run"));
    let approved = words.iter().any(yes);
    let words = words
        .iter()
        .copied()
        .filter(|word| !yes(word))
        .collect::<Vec<_>>();
    if dry && approved {
        return Err(Error::usage(
            "detach",
            "--yes and --dry-run cannot be combined",
        ));
    }
    if !dry && !approved {
        let plan = [&words[..], &["--dry-run"]].concat();
        crate::terminal_prompt::planned(detach(explicit, &plan, config, style))?;
        let question = if words.contains(&"--uninstall") {
            "Detach everything and uninstall Engramma from this computer?".into()
        } else {
            let target = words.iter().find(|word| !word.starts_with('-'));
            format!("Detach {}?", target.copied().unwrap_or("this selection"))
        };
        if !crate::terminal_prompt::approved(&question, interactive)? {
            return Ok(());
        }
    }
    detach(explicit, &words, config, style)
}

fn detach(explicit: Option<&str>, words: &[&str], config: &Config, style: &Style) -> Result<()> {
    let started = Instant::now();
    let request = Request::parse(words)?;
    let archive = archive::select(explicit)?;
    let (cancel, _guard) = if request.dry {
        (None, None)
    } else {
        (Some(Cancellation::new()?), Some(archive::lock(&archive)?))
    };
    let other = archive_config::saved()?.is_some_and(|path| {
        destination::resolve(Path::new(&path))
            .as_ref()
            .is_ok_and(|path| path != &archive)
    });
    if request.uninstall && other {
        return Err(Error::fail(
            "select the active archive to uninstall Engramma",
        ));
    }
    let title = format!("detach {}", request.target);
    let view = View {
        style,
        width: report::width(config),
        verbose: report::verbose(config, request.verbose),
    };
    let mut log = RunLog::start(config);
    report::header(
        &mut log,
        if request.uninstall {
            "detach all --uninstall"
        } else {
            &title
        },
        if request.dry {
            "--dry-run local preview"
        } else {
            ""
        },
        Some(&archive),
        None,
        config,
        style,
        view.verbose,
    );
    let mode = if request.dry { Mode::Dry } else { Mode::Apply };
    let tool = Detacher::new(&archive, AuditScope::Detach, title, mode);
    let audits = apply(tool, &request, other, config, view)?;
    outcome(
        &audits,
        request.dry,
        cancel.as_ref(),
        started,
        view,
        &mut log,
    )
}

/// Detaches the target in order. The command and the archive selection go last, and
/// only when nothing else is left, so a failed detach can be repeated.
fn apply(
    mut tool: Detacher<'_>,
    request: &Request<'_>,
    other: bool,
    config: &Config,
    view: View<'_>,
) -> Result<Vec<Audit>> {
    let mut records = Vec::new();
    let mut audits = Vec::new();
    if request.uninstall {
        records = uninstall::remove_files(&mut tool)?;
        view.block("installation", "recorded files", &tool.audit.items);
    }
    if !has_problems(&tool.audit) {
        let paths = config::workspace_paths()?;
        if matches!(request.target, "all" | "shared") {
            let start = tool.audit.items.len();
            tool.shared()?;
            let items = &tool.audit.items[start..];
            view.block("shared", "skills and configuration", items);
        }
        if request.target != "shared" {
            audits = workspaces(&mut tool, request.target, config, &paths, view)?;
        }
        if request.target == "all" {
            let start = tool.audit.items.len();
            tool.previous_memories()?;
            let items = &tool.audit.items[start..];
            view.block("engramma", "memory in the previous locations", items);
            let start = tool.audit.items.len();
            if !other
                && !tool.audit.stopped()
                && !has_problems(&tool.audit)
                && !audits.iter().any(has_problems)
            {
                forget_archive(&mut tool, records, view.style)?;
            }
            let items = &tool.audit.items[start..];
            if !items.is_empty() {
                view.block("engramma", "command and archive choice", items);
            }
        }
    }
    if !tool.audit.items.is_empty() {
        audits.push(tool.audit);
    }
    Ok(audits)
}

fn workspaces(
    tool: &mut Detacher<'_>,
    target: &str,
    config: &Config,
    paths: &WorkspacePaths,
    view: View<'_>,
) -> Result<Vec<Audit>> {
    let archive = tool.archive;
    let names = if target == "all" {
        archive::workspaces(archive)?
    } else {
        vec![target.into()]
    };
    let mut audits = Vec::new();
    for name in names {
        if tool.audit.stopped() {
            break;
        }
        let notes = archive.join("workspaces").join(&name);
        if !archive::valid_workspace(&name) || !notes.is_dir() {
            return Err(Error::usage(
                "detach",
                archive::unknown_workspace(archive, &name, true)?,
            ));
        }
        let workspace = match Workspace::read(&notes, &name, config, paths) {
            Ok(workspace) => workspace,
            // The other workspaces can still be detached.
            Err(error) if target == "all" => {
                tool.notice(Status::Problem, error.message);
                continue;
            }
            Err(error) => return Err(error),
        };
        if destination::resolve(&workspace.directory)?.starts_with(archive) {
            return Err(Error::fail("workspace destination is inside the archive"));
        }
        let start = tool.audit.items.len();
        tool.workspace(&name, &workspace)?;
        let audit = Audit {
            scope: AuditScope::Workspace,
            name,
            directory: workspace.directory,
            mode: tool.audit.mode,
            items: tool.audit.items.split_off(start),
            repos: std::mem::take(&mut tool.audit.repos),
            memory: Vec::new(),
        };
        report::check_workspace(&audit, view.style, view.width, view.verbose, true);
        audits.push(audit);
    }
    Ok(audits)
}

/// Removes the session-start hook, the command, the records and the archive selection.
fn forget_archive(
    tool: &mut Detacher<'_>,
    records: Vec<uninstall::Record>,
    style: &Style,
) -> Result<()> {
    let dry = tool.dry();
    if !dry {
        session::detach(style)?;
    } else if session::configured() {
        let settings = config::directory("ENGRAMMA_CLAUDE_HOME", ".claude").join("settings.json");
        if !settings.is_symlink() {
            tool.notice(
                Status::Planned,
                format!(
                    "would remove the session-start hook from {}",
                    config::short(&settings)
                ),
            );
        }
    }
    tool.detach_commands()?;
    if has_problems(&tool.audit) {
        return Ok(());
    }
    if !dry {
        uninstall::forget(records)?;
    }
    if archive_config::forget(tool.archive, dry)? {
        let (status, message) = if dry {
            (Status::Planned, "would forget the archive")
        } else {
            (Status::Done, "archive detached from this computer")
        };
        tool.notice(status, message);
    }
    Ok(())
}

fn outcome(
    audits: &[Audit],
    dry: bool,
    cancel: Option<&Cancellation>,
    started: Instant,
    view: View<'_>,
    log: &mut RunLog,
) -> Result<()> {
    let interruption = cancel.and_then(|cancel| cancel.check().err());
    let failed = interruption.is_some() || audits.iter().any(has_problems);
    for audit in audits {
        report::log_audit(audit, log);
    }
    report::summary_details(audits, view.style, view.verbose, view.width, log);
    report::summary_outcome(
        audits,
        view.style,
        log,
        dry,
        failed,
        Some(started.elapsed()),
        view.verbose,
        view.width,
    );
    if let Some(error) = interruption {
        const INTERRUPTED: &str = "Detach interrupted. No further changes will be started.";
        eprintln!("{INTERRUPTED}");
        log.line(INTERRUPTED);
        log.line(&format!("Engramma · detach · result {}", error.code));
        return Err(error);
    }
    if failed { Err(Error::fail("")) } else { Ok(()) }
}

fn has_problems(audit: &Audit) -> bool {
    audit
        .items
        .iter()
        .any(|item| item.status == Status::Problem)
}
