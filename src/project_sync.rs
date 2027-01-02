mod arguments;
mod checkout;
mod completion;
mod delivery;
mod outcome;
mod preflight;
mod preview;
mod shared;
mod workspace;

use arguments::{Arguments, Output, Phase};
use completion::{Completion, Heading, View};

use crate::{
    Error, Result, archive, archive_sync,
    config::{self, Config, ProjectRepository, Workspace, WorkspacePaths},
    destination,
    git::Repository,
    log::RunLog,
    memory_report::MemoryReport,
    programs::{Inventory, List, Program},
    storage,
    style::Style,
    workspace_checks::{self, Audit, AuditScope, Mode, Status},
};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

fn remember(name: &str, directory: &Path) -> Result<()> {
    let root = config::root();
    fs::create_dir_all(&root)?;
    let _guard = storage::lock(fs::File::open(&root)?, 5)?;
    let file = root.join("paths");
    let previous = storage::Snapshot::read(&file)?;
    let value = previous.text()?.unwrap_or_default();
    if value.lines().any(|line| {
        let mut words = line.split_whitespace();
        words.next() == Some(name)
            && words
                .next()
                .is_some_and(|path| Path::new(path) == directory)
    }) {
        return Ok(());
    }
    let mut next = String::new();
    for line in value
        .lines()
        .filter(|line| line.split_whitespace().next() != Some(name))
    {
        next.push_str(line);
        next.push('\n');
    }
    next.push_str(&format!("{name} {}\n", directory.display()));
    previous.publish(next.as_bytes())?;
    Ok(())
}

#[derive(PartialEq, Eq)]
struct Work {
    name: String,
    directory: PathBuf,
    repos: Vec<ProjectRepository>,
    /// Programs of the workspace that mise has to install.
    programs: Vec<Program>,
}

/// Everything the user approved. A sync applies nothing else.
#[derive(Default, PartialEq, Eq)]
struct Plan {
    jobs: Vec<Work>,
    /// Files of the shared files, saved or not, when they are part of the sync.
    shared: Option<Vec<u8>>,
}

/// The plan as the app shows it.
struct PlanScreen {
    report: crate::picker::findings::Report<'static, preview::Decision>,
    /// `workspace/repo` whose address the screen offers to correct.
    repair: Option<String>,
    /// Nothing can be applied: the screen only explains why, and can repair.
    blocked: bool,
}

#[derive(Default)]
enum SelectionOutcome {
    #[default]
    Closed,
    /// The plan, with its screen for who asks for the details in the shell.
    Confirmed(Plan, Option<Box<PlanScreen>>),
    /// Correct the address of this `workspace/repo` before syncing.
    Repair(String),
    Changed,
    Applied(crate::picker::Line),
}

#[derive(Default)]
struct SyncRun {
    repositories: Vec<String>,
    failed_repos: Vec<String>,
    slow: Vec<String>,
    completed: HashSet<String>,
    changed: Vec<String>,
    verify: Vec<String>,
    finished: bool,
    selection: SelectionOutcome,
    delivery: archive_sync::SendProgress,
    json_workspaces: Vec<serde_json::Value>,
    shared: Vec<serde_json::Value>,
    /// The archive takes settings changed on this computer.
    settings_adopted: bool,
    references_refreshed: bool,
    archive_updated: bool,
    /// Shared files arrived, and this sync does not cover them.
    shared_waiting: bool,
    archive_committed: bool,
    archive_has_upstream: Option<bool>,
    archive_findings: Vec<String>,
    programs: Vec<serde_json::Value>,
}

/// A workspace whose file cannot be read, and why.
#[derive(Clone)]
struct Unreadable {
    name: String,
    reason: String,
}

#[derive(Default)]
struct Selected {
    jobs: Vec<Work>,
    /// Why the other workspaces of the selection cannot be read.
    unreadable: Vec<Unreadable>,
}

fn select(
    archive: &Path,
    args: &Arguments<'_>,
    config: &Config,
    paths: &WorkspacePaths,
) -> Result<Selected> {
    let available = archive::workspaces(archive)?;
    for &name in &args.names {
        if !archive::valid_workspace(name) || !available.iter().any(|candidate| candidate == name) {
            let available = if available.is_empty() {
                "none".into()
            } else {
                available.join(" ")
            };
            return Err(Error::usage(
                "sync",
                format!("Unknown workspace: '{name}' (available: {available})"),
            ));
        }
    }
    let mut selected = Selected::default();
    if args.only_shared {
        return Ok(selected);
    }
    for name in available {
        if !args.names.is_empty() && !args.names.contains(&name.as_str()) {
            continue;
        }
        let notes = archive.join("workspaces").join(&name);
        let mut work = match Workspace::read(&notes, &name, config, paths) {
            Ok(work) => work,
            Err(error) => {
                selected.unreadable.push(Unreadable {
                    name,
                    reason: error.message,
                });
                continue;
            }
        };
        if args.names.is_empty() && !work.directory.is_dir() {
            continue;
        }
        if let Some(wanted) = args.repo {
            work.repos.retain(|repo| repo.folder == wanted);
            if work.repos.is_empty() {
                return Err(Error::fail(format!(
                    "{name}: repo '{wanted}' missing or invalid"
                )));
            }
        }
        selected.jobs.push(Work {
            name,
            directory: work.directory,
            repos: work.repos,
            programs: Vec::new(),
        });
    }
    Ok(selected)
}

pub(crate) fn run(
    explicit: Option<&str>,
    words: &[&str],
    config: &Config,
    style: &Style,
    non_interactive: bool,
    json_output: bool,
) -> Result<()> {
    let mut args = Arguments::parse(words)?;
    if json_output {
        args.output = Output::Json;
    }
    if args.names == ["tools"] {
        return tools(explicit, args, config, style, non_interactive);
    }
    let run =
        |args: Arguments<'_>| run_selected(explicit, None, args, config, style, non_interactive);
    if args.json() && !args.dry() && !args.yes {
        // JSON cannot ask, so it answers with the plan.
        args.phase = Phase::Plan;
    }
    // Totals first, for a person in front of a terminal. `-v`, `--plain`, a pipe and
    // JSON keep the complete text.
    args.brief = crate::terminal_prompt::interactive(non_interactive)
        && !args.json()
        && !style.plain
        && !crate::report::verbose(config, args.verbose)
        && config.get("progress") == "live"
        && config::variable("TERM").is_some_and(|term| term != "dumb");
    if args.dry() || args.yes {
        return run(args).map(|_| ());
    }
    if args.select {
        return select_and_sync(explicit, args, config, style, non_interactive);
    }
    // The plan and the sync cover the same work. If receiving the archive
    // changes it, the new plan needs a new answer.
    loop {
        let plan = Arguments {
            phase: Phase::Plan,
            ..args.clone()
        };
        let (plan, screen) = match run(plan)? {
            SelectionOutcome::Confirmed(plan, screen) => (plan, screen),
            _ => return Ok(()),
        };
        let scope = match (args.names.as_slice(), args.repo) {
            ([name], Some(repo)) => format!("{name}/{repo}"),
            ([], _) if args.only_shared => completion::SHARED.into(),
            ([], _) => completion::EVERYTHING.into(),
            (names, _) => names.join(", "),
        };
        let interactive = crate::terminal_prompt::interactive(non_interactive);
        let question = format!("Apply sync to {scope}?");
        let answer = match &screen {
            Some(screen) => approve(
                &question,
                screen,
                style,
                args.only_shared.then(|| crate::report::width(config)),
            )?,
            None if crate::terminal_prompt::approved(&question, interactive)? => {
                preview::Decision::Apply
            }
            None => preview::Decision::Cancel,
        };
        match answer {
            preview::Decision::Apply => {}
            preview::Decision::Cancel => return Ok(()),
            preview::Decision::Repair => {
                if let Some(name) = screen.and_then(|screen| screen.repair)
                    && let Some((workspace, repo)) = name.split_once('/')
                {
                    let archive = archive::select(explicit)?;
                    if let Some((tone, line)) =
                        crate::repair::app(&archive, workspace, repo, None, config, style)?
                    {
                        println!(" {}", tone(style, &line));
                    }
                }
                continue;
            }
        }
        let apply = Arguments {
            approved: Some(&plan),
            ..args.clone()
        };
        if !matches!(run(apply)?, SelectionOutcome::Changed) {
            return Ok(());
        }
        println!("\n The archive changed after the plan. This is the new plan.");
    }
}

/// Shared-only plans have no repository repair actions and can stay in the shell.
fn approve(
    question: &str,
    screen: &PlanScreen,
    style: &Style,
    inline_width: Option<usize>,
) -> Result<preview::Decision> {
    let mut cursor = 0;
    let details = |cursor: &mut usize| {
        if let Some(width) = inline_width {
            preview::Preview::print_details(&screen.report, style, width, true);
            Ok(None)
        } else {
            crate::picker::findings::open(&screen.report, cursor, style)
        }
    };
    loop {
        println!();
        if screen.blocked {
            let prompt = format!(
                "{}  {} details · {} close",
                style.title("Sync cannot start."),
                style.command("[d]"),
                style.command("[Enter]")
            );
            if crate::terminal_prompt::read(&prompt)? == "d"
                && let Some(preview::Decision::Repair) = details(&mut cursor)?
            {
                return Ok(preview::Decision::Repair);
            }
            return Err(Error::fail(""));
        }
        let prompt = format!(
            "{}  {} yes · {} no · {} details",
            style.title(question),
            style.command("[y]"),
            style.command("[n]"),
            style.command("[d]")
        );
        match crate::terminal_prompt::read(&prompt)?.as_str() {
            "y" | "yes" => return Ok(preview::Decision::Apply),
            "d" => {
                let choice = details(&mut cursor)?;
                // Cancel closes the details: the question is still there.
                if let Some(decision) = choice
                    && decision != preview::Decision::Cancel
                {
                    return Ok(decision);
                }
            }
            _ => {
                println!(" Nothing changed.");
                return Ok(preview::Decision::Cancel);
            }
        }
    }
}

/// Installs programs alone, without touching settings and repositories.
fn tools(
    explicit: Option<&str>,
    args: Arguments<'_>,
    config: &Config,
    style: &Style,
    non_interactive: bool,
) -> Result<()> {
    let approved = args.yes;
    if !args.json() {
        return crate::workstation::sync_tools(
            explicit,
            args.dry(),
            approved,
            args.verbose,
            config,
            style,
            crate::terminal_prompt::interactive(non_interactive),
        );
    }
    let apply = !args.dry() && approved;
    let (audits, outcome) =
        crate::workstation::sync_tools_silently(explicit, !apply, args.verbose, config, style)?;
    crate::report::json_problems(
        &audits,
        style,
        crate::report::verbose(config, args.verbose),
        crate::report::width(config),
    );
    let waiting = !args.dry() && !apply;
    let interrupted = outcome.as_ref().is_err_and(Error::interrupted);
    crate::output::report(
        "sync-tools",
        serde_json::json!({
            "applied": apply,
            "interrupted": interrupted,
            "next_step": waiting
                .then_some("Nothing changed. Repeat with --yes to apply this plan."),
            "results": crate::report::results(&audits, style),
        }),
        if waiting {
            Err(Error::fail(""))
        } else {
            outcome.map(|_| ())
        },
    )
}

fn select_and_sync(
    explicit: Option<&str>,
    args: Arguments<'_>,
    config: &Config,
    style: &Style,
    non_interactive: bool,
) -> Result<()> {
    if !crate::terminal_prompt::interactive(non_interactive) {
        return Err(Error::usage(
            "sync",
            "--select requires an interactive terminal",
        ));
    }
    let archive = archive::select(explicit)?;
    let Some((workspace, repo)) = crate::workspace_picker::select(
        &archive,
        config,
        style,
        args.names.first().copied(),
        "Select what to sync",
    )?
    else {
        return Ok(());
    };
    let base = Arguments {
        names: vec![&workspace],
        repo: repo.as_deref(),
        select: false,
        ..args
    }
    .target();
    preview_and_apply(&archive, base, config, style).map(|_| ())
}

/// Return the result the user closed, including any retry made on that screen.
pub(crate) fn app_preview(
    archive: &Path,
    names: Vec<&str>,
    repo: Option<&str>,
    tree: &crate::picker::board::Tree,
    config: &Config,
    style: &Style,
) -> Result<Option<crate::picker::Line>> {
    let base = Arguments {
        tree: Some(tree),
        names,
        repo,
        ..Arguments::default()
    }
    .target();
    preview_and_apply(archive, base, config, style)
}

fn preview_and_apply(
    archive: &Path,
    base: Arguments<'_>,
    config: &Config,
    style: &Style,
) -> Result<Option<crate::picker::Line>> {
    let _scope = crate::picker::scope("Sync", base.names.first().copied(), base.repo);
    let mut updated_preview = false;
    loop {
        let selection = run_selected(
            None,
            Some(archive),
            Arguments {
                phase: Phase::Confirm {
                    updated: updated_preview,
                },
                output: Output::Screen,
                ..base.clone()
            },
            config,
            style,
            false,
        )?;
        let plan = match selection {
            SelectionOutcome::Confirmed(plan, _) => plan,
            SelectionOutcome::Repair(name) => {
                // Read the plan again: the repaired checkout can take part now.
                if let Some((workspace, repo)) = name.split_once('/') {
                    let result =
                        crate::repair::app(archive, workspace, repo, base.tree, config, style)?;
                    if let (None, Some(line)) = (base.tree, result) {
                        crate::picker::plan::acknowledge("Repair origin", vec![line], style)?;
                    }
                }
                continue;
            }
            _ => return Ok(None),
        };
        let result = run_selected(
            None,
            Some(archive),
            Arguments {
                output: Output::Screen,
                approved: Some(&plan),
                ..base.clone()
            },
            config,
            style,
            false,
        )?;
        match result {
            SelectionOutcome::Changed => updated_preview = true,
            SelectionOutcome::Applied(line) => return Ok(Some(line)),
            _ => return Ok(None),
        }
    }
}

fn run_selected(
    explicit: Option<&str>,
    selected_archive: Option<&Path>,
    mut args: Arguments<'_>,
    config: &Config,
    style: &Style,
    non_interactive: bool,
) -> Result<SelectionOutcome> {
    let interactive = crate::terminal_prompt::interactive(non_interactive);
    if (args.browse || args.select) && !interactive {
        return Err(Error::usage(
            "sync",
            if args.select {
                "--select requires an interactive terminal"
            } else {
                "--browse requires an interactive terminal"
            },
        ));
    }
    if args.browse || args.select {
        args.output = Output::Screen;
    }
    let archive = match selected_archive {
        Some(archive) => archive.to_path_buf(),
        None => archive::select(explicit)?,
    };
    let selected = if args.select {
        let Some((workspace, repository)) = crate::workspace_picker::select(
            &archive,
            config,
            style,
            args.names.first().copied(),
            "Select what to sync",
        )?
        else {
            return Ok(SelectionOutcome::Closed);
        };
        Some((workspace, repository))
    } else {
        None
    };
    let args = match &selected {
        Some((workspace, repository)) => Arguments {
            names: vec![workspace],
            repo: repository.as_deref(),
            select: false,
            ..args
        }
        .target(),
        None => args,
    };
    let guard = if args.dry() {
        None
    } else {
        Some(archive::lock(&archive)?)
    };
    let mut paths = config::workspace_paths()?;
    let directory = args
        .directory
        .map(Path::new)
        .map(destination::resolve)
        .transpose()?;
    let saved = args
        .names
        .first()
        .and_then(|name| paths.get(*name))
        .cloned();
    if let Some(directory) = &directory {
        paths.insert(args.names[0].into(), directory.clone());
    }
    if let (Some(directory), Some(previous)) = (&directory, &saved)
        && previous != directory
        && !args.json()
    {
        println!(
            " was {} before: it is neither moved nor deleted",
            config::short(previous)
        );
    }
    let mut run = SyncRun::default();
    // Receiving the archive can correct a workspace that cannot be read now.
    run.record_selection(&select(&archive, &args, config, &paths)?.jobs);
    let cancel = crate::cancellation::Cancellation::new()?;
    let started = Instant::now();
    let mut log = RunLog::start(config);
    let mut memory = MemoryReport::default();
    memory.silent = args.brief;
    memory.verbose(!args.json() && !args.screen() && crate::report::verbose(config, args.verbose));
    let session = Session {
        archive: &archive,
        args: &args,
        config,
        style,
        paths: &paths,
        directory: directory.as_deref(),
        non_interactive: !interactive,
        cancel: &cancel,
        started,
    };
    let outcome = session.sync(&mut log, &mut memory, &mut run, guard);
    let cancellation = if run.finished { Ok(()) } else { cancel.check() };
    if !args.json() && (outcome.is_err() || cancellation.is_err()) {
        memory.finish(&mut log);
    }
    let mut interrupted = Vec::new();
    let outcome = if let Err(error) = cancellation {
        interrupted = run.interrupted(&mut log);
        log.line(&format!(
            " Sync elapsed · {:.3}s",
            started.elapsed().as_secs_f64()
        ));
        Err(error)
    } else {
        outcome
    };
    if let Err(error) = &outcome
        && (!run.finished || error.code == 1)
    {
        log.line(&format!("Engramma · sync · result {}", error.code));
    }
    if args.json() && !args.dry() {
        run.write_json(&outcome, &log);
    }
    if !interrupted.is_empty() {
        // Ctrl+C stops the sync, not the app.
        if crate::picker::in_app()
            && !args.dry()
            && outcome.as_ref().is_err_and(|error| error.code == 130)
        {
            let failed = run
                .programs
                .iter()
                .filter(|item| item["status"] == "problem");
            interrupted.extend(
                failed.filter_map(|item| Some(format!("   {}", item["message"].as_str()?))),
            );
            let lines = interrupted
                .into_iter()
                .map(|line| (Style::text as crate::picker::TextStyle, line))
                .collect();
            crate::picker::plan::acknowledge("Sync results", lines, style)?;
            return Ok(SelectionOutcome::Applied((
                Style::warn,
                "Last sync interrupted".into(),
            )));
        }
        for line in &interrupted {
            eprintln!("{line}");
        }
        eprintln!(" Details: eng log");
    }
    // The app already showed the failed or partial result. Closing it goes
    // back to the selected target. The CLI and the recorded run keep the failure.
    match outcome {
        Err(error)
            if (crate::picker::in_app()
                || matches!(run.selection, SelectionOutcome::Confirmed(..)))
                && run.finished
                && error.code == 1
                && error.message.is_empty() =>
        {
            Ok(run.selection)
        }
        other => other.map(|()| run.selection),
    }
}

struct Session<'a> {
    archive: &'a Path,
    args: &'a Arguments<'a>,
    config: &'a Config,
    style: &'a Style,
    paths: &'a WorkspacePaths,
    directory: Option<&'a Path>,
    non_interactive: bool,
    cancel: &'a crate::cancellation::Cancellation,
    started: Instant,
}

impl Session<'_> {
    /// Reads the lists after receiving the archive. One repository leaves them out.
    fn programs(&self, jobs: &mut [Work]) -> Inventory {
        let mode = if self.args.dry() {
            Mode::Dry
        } else {
            Mode::Apply
        };
        let shared = self.args.shared.then(|| List::shared(self.archive));
        let workspaces = jobs
            .iter()
            .filter(|_| self.args.repo.is_none())
            .map(|job| List::workspace(self.archive, &job.name, &job.directory));
        let lists = shared.into_iter().chain(workspaces).collect();
        let inventory = Inventory::new(self.archive, lists, mode, self.args.shared);
        for job in jobs {
            job.programs = inventory.of(&job.name);
        }
        inventory
    }

    fn sync(
        &self,
        log: &mut RunLog,
        memory: &mut MemoryReport,
        run: &mut SyncRun,
        guard: Option<fs::File>,
    ) -> Result<()> {
        let _timer = crate::timing::phase("Sync");
        let Session {
            archive,
            args,
            config,
            style,
            paths,
            non_interactive,
            cancel,
            ..
        } = *self;
        let app = crate::picker::in_app();
        let planning = completion::planning(args);
        let quiet = app || args.json() || planning || args.brief;
        let activity = crate::activity::Activity::new(config, style, non_interactive || app);
        let progress =
            crate::project_progress::Progress::start(activity.enabled() && !args.screen());
        let git = Repository::new(archive);
        let previous = git.probe(&["rev-parse", "HEAD"])?;
        let threads = args.jobs.unwrap_or_else(|| {
            if config.get("parallel") == "false" {
                1
            } else {
                config.get("threads").parse().unwrap_or(3)
            }
        });
        let fetched = args.syncs_archive()
            && self.receive(&activity, previous.as_deref(), log, memory, run, quiet)?;
        run.references_refreshed = fetched;
        cancel.check()?;
        let Selected {
            mut jobs,
            unreadable,
        } = select(archive, args, config, paths)?;
        if !args.names.is_empty() && !unreadable.is_empty() {
            let reasons = unreadable.into_iter().map(|workspace| workspace.reason);
            return Err(Error::fail(reasons.collect::<Vec<_>>().join("\n")));
        }
        let mut programs = self.programs(&mut jobs);
        let plan = Plan {
            jobs,
            shared: args
                .shared
                .then(|| crate::review::shared_contents(archive))
                .transpose()?,
        };
        if args.approved.is_some_and(|approved| *approved != plan) {
            log.line("Engramma · sync");
            log.record_scope(&args.names);
            log.line("Run outcome · Review required");
            log.line("Run summary · The archive changed after the plan. Nothing was applied.");
            run.selection = SelectionOutcome::Changed;
            return Ok(());
        }
        let jobs = &plan.jobs;
        run.record_selection(jobs);
        let verbose = crate::report::verbose(config, args.verbose);
        let width = crate::report::width(config);
        let heading = Heading::new(args, jobs.len(), run.repositories.len());
        let mut view = View::open(&heading, args, style, activity.enabled(), verbose)?;
        let (profile, global_received) = self.load_profile(previous.as_deref(), log, run, quiet)?;
        let names = jobs.iter().map(|job| job.name.as_str()).collect::<Vec<_>>();
        let log_scope = if let (Some(name), Some(repo)) = (names.first(), args.repo) {
            vec![format!("{name}/{repo}")]
        } else {
            let shared = args.shared.then_some("shared");
            names
                .iter()
                .copied()
                .chain(shared)
                .map(str::to_owned)
                .collect()
        };
        let log_scope = log_scope.iter().map(String::as_str).collect::<Vec<_>>();
        log.record_scope(&log_scope);
        let blocked = self.destinations(&names, &profile, &activity, log, quiet)?;
        let (probes, unreachable) = self.remotes(jobs, &blocked, threads, &activity);
        cancel.check()?;
        let mode = if args.dry() { Mode::Dry } else { Mode::Apply };
        self.archive_notes(run, log, quiet, planning, global_received, verbose)?;
        let shared = args
            .shared
            // A question of the shared files needs the terminal also in a short sync.
            .then(|| self.shared(&profile, &mut view, log, run, quiet && !args.brief))
            .transpose()?;
        cancel.check()?;
        if !jobs.is_empty() {
            log.line(&format!(
                "\n WORKSPACE {}",
                "━".repeat(width.saturating_sub(12))
            ));
            if !quiet {
                crate::report::section("WORKSPACE", style, width);
            }
        }
        let inspector = workspace_checks::Inspector {
            archive,
            config,
            paths,
            agents: &profile.agents,
            probes: &probes,
            mode,
            blocked: &blocked,
        };
        let slow_after = config::variable("ENGRAMMA_SLOW_REPO_SECONDS")
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or(30);
        let total = run.repositories.len();
        progress.repository_count(0, total);
        let batch = workspace::Batch {
            session: self,
            inspector,
            progress: &progress,
            threads,
            slow_after,
            unreachable,
        };
        let (mut summaries, mut failures, finished) =
            batch.run(jobs, &mut view, log, memory, run)?;
        failures |= shared
            .iter()
            .flat_map(|audit| &audit.items)
            .any(|item| item.status == Status::Problem);
        summaries.splice(0..0, shared);
        // A complete sync goes on without the workspaces that cannot be read.
        if !unreadable.is_empty() {
            let mut skipped = Audit {
                scope: AuditScope::Destinations,
                mode,
                name: "skipped workspaces".into(),
                directory: archive.to_owned(),
                items: Vec::new(),
                repos: Vec::new(),
                memory: Vec::new(),
            };
            if let Some(preview) = &mut view.preview {
                preview.unreadable(&unreadable);
            }
            for workspace in unreadable {
                run.archive_findings
                    .push(crate::log::sanitize(&workspace.reason));
                skipped.notice(None, Status::Problem, workspace.reason);
            }
            failures = true;
            summaries.push(skipped);
        }
        if !args.dry() && args.syncs_archive() {
            let selection = archive_sync::Selection {
                archive,
                shared: args.shared,
                workspaces: &names,
                claude_memory: profile.agents.claude_memory,
            };
            if let Some(item) =
                self.deliver(selection, view.browser.as_ref(), quiet, log, memory, run)?
            {
                failures = true;
                summaries.push(item);
            }
        }
        cancel.check()?;
        drop(guard);
        // Downloads come last: the work is already saved and sent.
        if !args.dry() && !programs.missing().is_empty() {
            let scan = view
                .browser
                .as_ref()
                .map(crate::picker::ScanBrowser::progress);
            let start = Instant::now();
            crate::activity::Activity::new(config, style, non_interactive || app)
                .with_scan(scan.clone())
                .during("programs", |detail| {
                    programs.install(cancel, &|names| {
                        detail(&format!("Installing {names}"));
                        if let Some(scan) = &scan {
                            scan.phase(format!("Programs · {names}"));
                        }
                    });
                });
            log_operation(
                log,
                "programs",
                "install",
                self.started,
                start,
                if programs.failed() { "failed" } else { "done" },
            );
            run.record_changes(&programs.audit);
        }
        failures |= programs.failed();
        run.programs = crate::report::results(std::slice::from_ref(&programs.audit), style);
        if let Some(preview) = &mut view.preview {
            preview.programs(&programs.audit);
        } else if !quiet {
            programs.print(style, width, verbose);
        }
        programs.log(log);
        cancel.check()?;
        if !programs.audit.items.is_empty() {
            summaries.push(programs.audit);
        }
        // The work is done and sent. Ctrl+C at the question keeps the branches and
        // leaves the outcome as it is.
        cancel.check()?;
        run.finished = true;
        if let Some(branches) = self.finished_branches(&finished, &mut view, log)? {
            run.record_changes(&branches);
            summaries.push(branches);
        }
        let failed = failures
            || summaries.iter().any(|audit| {
                audit
                    .items
                    .iter()
                    .any(|notice| notice.status == Status::Problem)
            });
        let retry_stamp = run.retry_stamp().map(str::to_owned);
        if !args.dry() {
            run.record_outcome(log, failed, retry_stamp.as_deref());
        }
        Completion {
            session: self,
            view,
            plan,
            blocked: &blocked,
            claude_memory: profile.agents.claude_memory,
            summaries,
            failures,
            retry_stamp,
            slow_after,
            elapsed: activity.elapsed(),
        }
        .finish(log, memory, run)
    }
}

fn log_operation(
    log: &mut RunLog,
    scope: &str,
    action: &str,
    started: Instant,
    start: Instant,
    outcome: &str,
) {
    log.line(&format!(
        " +{:.3}s · {scope} · {action} · {outcome} · {:.3}s",
        start.duration_since(started).as_secs_f64(),
        start.elapsed().as_secs_f64(),
    ));
}
