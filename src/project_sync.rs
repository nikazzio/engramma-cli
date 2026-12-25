mod preview;

use crate::{
    Error, Result, archive,
    archive_overview::{self, Overview},
    archive_sync,
    config::{self, Config, ProjectRepository, Workspace, WorkspacePaths},
    destination,
    git::Repository,
    log::RunLog,
    memory_report::MemoryReport,
    profile::ComputerProfile,
    project_destinations,
    repository_sync::{align, current_branch, prepare_repo, short_head},
    storage,
    style::Style,
    workspace_checks::{self, Mode},
    workspace_environment::SshProbes,
};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
struct Arguments<'a> {
    names: Vec<&'a str>,
    directory: Option<&'a str>,
    repo: Option<&'a str>,
    jobs: Option<usize>,
    prune: bool,
    dry: bool,
    browse: bool,
    select: bool,
    screen: bool,
    verbose: bool,
    json: bool,
    /// Keeps the last known state of the remotes.
    local: bool,
    /// Applies without asking.
    yes: bool,
    /// Computes the plan and returns the work it covers.
    plan: bool,
    /// Uses the interactive screens for the results.
    show: bool,
    preview_action: bool,
    updated_preview: bool,
    confirmed_work: Option<&'a [Work]>,
}

impl<'a> Arguments<'a> {
    fn parse(words: &[&'a str]) -> Result<Self> {
        let mut options = Self::default();
        let bad = |message| Error::usage("sync", message);
        let mut words = words.iter().copied();
        while let Some(word) = words.next() {
            match word {
                "--path" => {
                    options.directory = Some(
                        words
                            .next()
                            .filter(|value| !value.is_empty() && !value.starts_with('-'))
                            .ok_or_else(|| bad("Missing directory after --path"))?,
                    )
                }
                "--repo" => {
                    options.repo = Some(
                        words
                            .next()
                            .filter(|value| !value.is_empty() && !value.starts_with('-'))
                            .ok_or_else(|| bad("Missing repository after --repo"))?,
                    )
                }
                "--jobs" | "-j" => {
                    options.jobs = Some(
                        words
                            .next()
                            .ok_or_else(|| {
                                Error::usage("sync", format!("Missing number after {word}"))
                            })?
                            .parse::<usize>()
                            .ok()
                            .filter(|&value| value > 0)
                            .ok_or_else(|| bad("--jobs needs a positive number"))?,
                    )
                }
                "--prune" => options.prune = true,
                "--local" => options.local = true,
                "-y" | "--yes" => options.yes = true,
                "-n" | "--dry-run" => options.dry = true,
                "--browse" => options.browse = true,
                "--select" => options.select = true,
                "-v" | "--verbose" => options.verbose = true,
                flag if flag.starts_with('-') => {
                    return Err(Error::usage("sync", format!("Unknown option: {flag}")));
                }
                name => options.names.push(name),
            }
        }
        let global = options.names.contains(&"global");
        if options.local && !options.dry {
            return Err(bad("--local requires --dry-run"));
        }
        if options.local && global {
            return Err(bad("--local works only with workspace sync"));
        }
        if options.dry && options.yes {
            return Err(bad("--yes and --dry-run cannot be combined"));
        }
        if options.browse && !options.dry {
            return Err(bad("--browse requires --dry-run"));
        }
        if global && options.browse {
            return Err(bad("--browse works only with workspace sync"));
        }
        if options.select
            && (global
                || options.names.len() > 1
                || options.repo.is_some()
                || options.directory.is_some())
        {
            return Err(bad(
                "--select accepts at most one workspace and cannot be combined with --repo or --path",
            ));
        }
        if global && options.names.len() != 1 {
            return Err(bad("global must be used alone: eng sync global"));
        }
        if global && (options.jobs.is_some() || options.prune) {
            return Err(bad("--jobs and --prune only work with sync"));
        }
        if options.repo.is_some() && (global || options.names.len() != 1) {
            return Err(bad("--repo works only with sync of a named workspace"));
        }
        if options.repo.is_some() && options.directory.is_some() {
            return Err(bad("--repo and --path cannot be used together"));
        }
        if let Some(path) = options.directory {
            if global || options.names.len() != 1 {
                return Err(bad("--path only works with sync of a single workspace"));
            }
            if path.chars().any(char::is_whitespace) {
                return Err(Error::usage(
                    "sync",
                    format!("The directory cannot contain spaces: '{path}'"),
                ));
            }
        }
        Ok(options)
    }
}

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
}

#[derive(Default)]
enum SelectionOutcome {
    #[default]
    Closed,
    Confirmed(Vec<Work>),
    /// Correct the address of this `workspace/repo` before syncing.
    Repair(String),
    Changed,
}

struct Prepared {
    result: std::result::Result<bool, crate::repository_sync::RepoFailure>,
    action: &'static str,
    started: Duration,
    elapsed: Duration,
    interrupted: bool,
}

#[derive(Default)]
struct SyncRun {
    repositories: Vec<String>,
    completed: HashSet<String>,
    changed: Vec<String>,
    verify: Vec<String>,
    finished: bool,
    selection: SelectionOutcome,
    delivery: archive_sync::SendProgress,
    json_workspaces: Vec<serde_json::Value>,
    references_refreshed: bool,
    archive_updated: bool,
    archive_committed: bool,
    archive_has_upstream: Option<bool>,
    archive_findings: Vec<String>,
}

impl SyncRun {
    fn write_json(&self, outcome: &Result<()>, log: &RunLog) {
        let push = if self.delivery.push_verified {
            "confirmed"
        } else if self.delivery.push_failed {
            "failed"
        } else if self.delivery.push_started {
            "unconfirmed"
        } else {
            "not_started"
        };
        let error = outcome.as_ref().err();
        let remaining = self
            .repositories
            .iter()
            .filter(|repo| !self.completed.contains(*repo))
            .collect::<Vec<_>>();
        let processed = self
            .repositories
            .iter()
            .filter(|repo| self.completed.contains(*repo))
            .collect::<Vec<_>>();
        println!(
            "{:#}",
            serde_json::json!({
                "format": "engramma.sync",
                "version": 1,
                "ok": outcome.is_ok(),
                "exit_status": error.map_or(0, |error| error.code),
                "interrupted": error.is_some_and(|error| error.code == 130),
                "error": error.filter(|error| !error.message.is_empty())
                    .map(|error| crate::log::sanitize(&error.message)),
                "log": log.path(),
                "log_id": log.id(),
                "workspaces": self.json_workspaces,
                "processed_repositories": processed,
                "remaining_repositories": remaining,
                "changes": self.changed.iter().map(|line| crate::log::sanitize(line)).collect::<Vec<_>>(),
                "archive": {
                    "references_refreshed": self.references_refreshed,
                    "updated": self.archive_updated,
                    "commit_created": self.archive_committed,
                    "changes_staged": self.delivery.staged,
                    "has_upstream": self.archive_has_upstream,
                    "push": push,
                    "findings": self.archive_findings,
                },
            })
        );
    }

    fn interrupted(&self, log: &mut RunLog) {
        let heading = "Sync interrupted. No further changes will be started.";
        eprintln!("{heading}");
        log.line(heading);
        for (label, items) in [
            (
                "Changed",
                self.changed.iter().map(String::as_str).collect::<Vec<_>>(),
            ),
            (
                "Verify before retrying",
                self.verify.iter().map(String::as_str).collect(),
            ),
            (
                "Repository work remaining",
                self.repositories
                    .iter()
                    .filter(|repo| !self.completed.contains(*repo))
                    .map(String::as_str)
                    .collect(),
            ),
        ] {
            if !items.is_empty() {
                eprintln!(" {label}");
                log.line(label);
                for item in items {
                    eprintln!("   {item}");
                    log.line(&format!("  {item}"));
                }
            }
        }
        let delivery = if self.delivery.push_confirmed {
            "Archive push confirmed."
        } else if self.delivery.push_started {
            "Archive push outcome unknown. Check the remote before retrying."
        } else {
            "Archive push was not started."
        };
        eprintln!(" {delivery}");
        log.line(delivery);
        eprintln!(" Details: eng log");
    }
}

impl Work {
    fn prepare(
        &self,
        threads: usize,
        probes: &SshProbes,
        cancel: &crate::cancellation::Cancellation,
        reporting: bool,
        stage: &dyn Fn(&str, &str, usize),
        started: Instant,
    ) -> Vec<Prepared> {
        let mut results = Vec::with_capacity(self.repos.len());
        for repos in self.repos.chunks(threads.max(1)) {
            if cancel.stopped() {
                break;
            }
            let starts = repos
                .iter()
                .map(|_| std::sync::OnceLock::new())
                .collect::<Vec<_>>();
            results.extend(std::thread::scope(|scope| {
                let workers = repos
                    .iter()
                    .zip(&starts)
                    .map(|(repo, operation_start)| {
                        let path = self.directory.join(&repo.folder);
                        let action = if path.join(".git").exists() {
                            "fetch"
                        } else {
                            "clone"
                        };
                        (
                            repo,
                            action,
                            operation_start,
                            scope.spawn(move || {
                                let start = Instant::now();
                                let _ = operation_start.set(start);
                                let result = prepare_repo(repo, &path, probes, cancel);
                                Prepared {
                                    result,
                                    action,
                                    started: start.duration_since(started),
                                    elapsed: start.elapsed(),
                                    interrupted: cancel.stopped(),
                                }
                            }),
                        )
                    })
                    .collect::<Vec<_>>();
                if reporting {
                    let mut previous = None;
                    loop {
                        if cancel.stopped() {
                            stage("stopping repository jobs", "", 0);
                            break;
                        }
                        let (mut fetch, mut clone) = (0, 0);
                        let mut longest = None;
                        for (repo, action, operation_start, worker) in &workers {
                            if worker.is_finished() {
                                continue;
                            }
                            if *action == "fetch" {
                                fetch += 1;
                            } else {
                                clone += 1;
                            }
                            if let Some(&start) = operation_start.get()
                                && longest.is_none_or(|(earliest, _, _)| start < earliest)
                            {
                                longest = Some((start, *action, repo.folder.as_str()));
                            }
                        }
                        if fetch + clone == 0 {
                            break;
                        }
                        let longest = longest
                            .map(|(start, action, repo)| (start.elapsed().as_secs(), action, repo));
                        let current = (fetch, clone, longest);
                        if previous != Some(current) {
                            let active = [(fetch, "fetch"), (clone, "clone")]
                                .into_iter()
                                .filter(|(count, _)| *count != 0)
                                .map(|(count, action)| format!("{action} {count}"))
                                .collect::<Vec<_>>()
                                .join(" · ");
                            let detail =
                                longest.map_or_else(String::new, |(seconds, action, repo)| {
                                    format!("Longest active: {action} {repo} · {seconds}s")
                                });
                            stage(&active, &detail, 0);
                            previous = Some(current);
                        }
                        std::thread::sleep(Duration::from_millis(40));
                    }
                }
                workers
                    .into_iter()
                    .map(|(_, action, _, worker)| {
                        worker.join().unwrap_or_else(|_| Prepared {
                            result: Err("repository job failed".to_owned().into()),
                            action,
                            started: started.elapsed(),
                            elapsed: Duration::ZERO,
                            interrupted: cancel.stopped(),
                        })
                    })
                    .collect::<Vec<_>>()
            }));
        }
        results
    }
}

fn select(
    archive: &Path,
    args: &Arguments<'_>,
    config: &Config,
    paths: &WorkspacePaths,
) -> Result<Vec<Work>> {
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
    let mut jobs = Vec::new();
    for name in available {
        if !args.names.is_empty() && !args.names.contains(&name.as_str()) {
            continue;
        }
        let mut work = Workspace::read(
            &archive.join("workspaces").join(&name),
            &name,
            config,
            paths,
        )?;
        if args.names.is_empty() && !work.directory.is_dir() {
            continue;
        }
        if let Some(selected) = args.repo {
            work.repos.retain(|repo| repo.folder == selected);
            if work.repos.is_empty() {
                return Err(Error::fail(format!(
                    "{name}: repo '{selected}' missing or invalid"
                )));
            }
        }
        jobs.push(Work {
            name,
            directory: work.directory,
            repos: work.repos,
        });
    }
    Ok(jobs)
}

pub(crate) fn run(
    explicit: Option<&str>,
    words: &[&str],
    config: &Config,
    style: &Style,
    non_interactive: bool,
    unattended: bool,
    json_output: bool,
) -> Result<()> {
    let mut args = Arguments::parse(words)?;
    args.json = json_output;
    // Global sync parses its own options and does not know this one.
    let words = words
        .iter()
        .copied()
        .filter(|word| !matches!(*word, "-y" | "--yes"))
        .collect::<Vec<_>>();
    let words = words.as_slice();
    let run = |words: &[&str], args: Arguments<'_>| {
        run_selected(explicit, None, words, args, config, style, non_interactive)
    };
    if args.json && args.names == ["global"] {
        let apply = !args.dry && (args.yes || unattended);
        let (audits, outcome) =
            crate::workstation::sync_global(explicit, !apply, args.verbose, None, config, style)?;
        crate::report::json_problems(
            &audits,
            style,
            crate::report::verbose(config, args.verbose),
            crate::report::width(config),
        );
        let waiting = !args.dry && !apply;
        return crate::output::report(
            "sync-global",
            serde_json::json!({
                "applied": apply,
                "next_step": waiting
                    .then_some("Nothing changed. Repeat with --yes to apply this plan."),
                "results": crate::report::results(&audits, style),
            }),
            if waiting {
                Err(Error::fail(""))
            } else {
                outcome.map(|_| ())
            },
        );
    }
    if args.json && !args.dry && !args.yes && !unattended {
        // JSON cannot ask, so it answers with the plan.
        args.dry = true;
        args.plan = true;
    }
    if args.dry || args.yes || (unattended && !args.select) {
        return run(words, args).map(|_| ());
    }
    if args.names == ["global"] {
        return crate::workstation::confirm_global(
            explicit,
            &global_words(words),
            config,
            style,
            crate::terminal_prompt::interactive(non_interactive),
        );
    }
    if args.select {
        return select_and_sync(explicit, args, config, style, non_interactive);
    }
    // The plan and the sync cover the same work. If receiving the archive
    // changes it, the new plan needs a new answer.
    loop {
        let plan = Arguments {
            dry: true,
            plan: true,
            ..args.clone()
        };
        let SelectionOutcome::Confirmed(work) = run(words, plan)? else {
            return Ok(());
        };
        let scope = match (args.names.as_slice(), args.repo) {
            ([name], Some(repo)) => format!("{name}/{repo}"),
            ([], _) => "all workspaces on this computer".into(),
            (names, _) => names.join(", "),
        };
        if !crate::terminal_prompt::approved(&format!("Apply sync to {scope}?"))? {
            return Ok(());
        }
        let apply = Arguments {
            confirmed_work: Some(&work),
            ..args.clone()
        };
        if !matches!(run(words, apply)?, SelectionOutcome::Changed) {
            return Ok(());
        }
        println!("\n The archive changed the selection. This is the new plan.");
    }
}

/// Options of a global sync, without its target.
fn global_words<'a>(words: &[&'a str]) -> Vec<&'a str> {
    words
        .iter()
        .copied()
        .filter(|&word| word != "global")
        .collect()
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
    };
    preview_and_apply(&archive, base, config, style).map(|_| ())
}

/// Returns whether the user applied the sync.
pub(crate) fn app_preview(
    archive: &Path,
    names: Vec<&str>,
    repo: Option<&str>,
    config: &Config,
    style: &Style,
) -> Result<bool> {
    let base = Arguments {
        names,
        repo,
        ..Arguments::default()
    };
    preview_and_apply(archive, base, config, style)
}

fn preview_and_apply(
    archive: &Path,
    base: Arguments<'_>,
    config: &Config,
    style: &Style,
) -> Result<bool> {
    let _scope = crate::picker::scope("Sync", base.names.first().copied(), base.repo);
    let mut updated_preview = false;
    loop {
        let selection = run_selected(
            None,
            Some(archive),
            &[],
            Arguments {
                dry: true,
                browse: true,
                preview_action: true,
                updated_preview,
                ..base.clone()
            },
            config,
            style,
            false,
        )?;
        let work = match selection {
            SelectionOutcome::Confirmed(work) => work,
            SelectionOutcome::Repair(name) => {
                // Read the plan again: the repaired checkout can take part now.
                if let Some((workspace, repo)) = name.split_once('/')
                    && let Some(line) = crate::repair::app(archive, workspace, repo, config, style)?
                {
                    crate::picker::plan::acknowledge("Repair origin", line, style)?;
                }
                continue;
            }
            _ => return Ok(false),
        };
        let result = run_selected(
            None,
            Some(archive),
            &[],
            Arguments {
                show: true,
                confirmed_work: Some(&work),
                ..base.clone()
            },
            config,
            style,
            false,
        )?;
        if !matches!(result, SelectionOutcome::Changed) {
            return Ok(true);
        }
        updated_preview = true;
    }
}

fn run_selected(
    explicit: Option<&str>,
    selected_archive: Option<&Path>,
    words: &[&str],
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
    args.screen = args.browse || args.select || args.show;
    if args.names == ["global"] {
        return crate::workstation::apply(
            explicit,
            &global_words(words),
            None,
            config,
            style,
            crate::terminal_prompt::interactive(non_interactive) && !args.yes,
            crate::workstation::Operation::SyncGlobal,
        )
        .map(|_| SelectionOutcome::Closed);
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
            ..args
        },
        None => args,
    };
    let guard = if args.dry {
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
        && !args.json
    {
        println!(
            " was {} before: it is neither moved nor deleted",
            config::short(previous)
        );
    }
    let mut run = SyncRun::default();
    for job in select(&archive, &args, config, &paths)? {
        run.repositories.extend(
            job.repos
                .iter()
                .map(|repo| format!("{}/{}", job.name, repo.folder)),
        );
    }
    let cancel = crate::cancellation::Cancellation::new()?;
    let started = Instant::now();
    let mut log = RunLog::start(config);
    let mut memory = MemoryReport::default();
    memory.verbose(!args.json && !args.screen && crate::report::verbose(config, args.verbose));
    let outcome = sync(
        &archive,
        &args,
        config,
        style,
        &paths,
        directory.as_deref(),
        &mut log,
        &mut memory,
        !interactive,
        &cancel,
        &mut run,
        guard,
    );
    let cancellation = if run.finished { Ok(()) } else { cancel.check() };
    if !args.json && (outcome.is_err() || cancellation.is_err()) {
        memory.finish(&mut log);
    }
    let outcome = if let Err(error) = cancellation {
        run.interrupted(&mut log);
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
    if args.json && !args.dry {
        run.write_json(&outcome, &log);
    }
    // The app already showed the failed or partial result. Closing it goes
    // back to the selected target. The CLI and the recorded run keep the failure.
    match outcome {
        Err(error)
            if (crate::picker::in_app()
                || matches!(run.selection, SelectionOutcome::Confirmed(_)))
                && run.finished
                && error.code == 1
                && error.message.is_empty() =>
        {
            Ok(run.selection)
        }
        other => other.map(|()| run.selection),
    }
}

#[allow(clippy::too_many_arguments)]
fn sync(
    archive: &Path,
    args: &Arguments<'_>,
    config: &Config,
    style: &Style,
    paths: &WorkspacePaths,
    directory: Option<&Path>,
    log: &mut RunLog,
    memory: &mut MemoryReport,
    non_interactive: bool,
    cancel: &crate::cancellation::Cancellation,
    run: &mut SyncRun,
    guard: Option<fs::File>,
) -> Result<()> {
    let app = crate::picker::in_app();
    // A plan has its own output: the same steps that the app shows.
    let planning = args.dry && !args.json && !args.screen;
    let quiet = app || args.json || planning;
    let activity = crate::activity::Activity::new(config, style, non_interactive || app);
    let started = Instant::now();
    let progress = crate::project_progress::Progress::start(activity.enabled() && !args.screen);
    let git = Repository::new(archive);
    let previous = git.probe(&["rev-parse", "HEAD"])?;
    let threads = args.jobs.unwrap_or_else(|| {
        if config.get("parallel") == "false" {
            1
        } else {
            config.get("threads").parse().unwrap_or(3)
        }
    });
    let fetched = if args.dry && args.local {
        false
    } else if args.dry {
        // A plan needs the current state of the remote. Files and commits stay as they are.
        crate::picker::phase("Archive · git fetch");
        activity.during("archive", |detail| -> Result<bool> {
            detail("git fetch");
            if !git.has_upstream()? {
                return Ok(false);
            }
            match archive::lock(archive) {
                Ok(_lock) => {
                    git.fetch_archive(config.get("fetch_timeout").parse().unwrap_or(30), cancel)
                }
                Err(_) => Ok(false),
            }
        })?
    } else {
        let start = Instant::now();
        let receive = archive_sync::receive(archive, config, log, memory, &activity, cancel, quiet);
        if git.probe(&["rev-parse", "HEAD"])? != previous {
            run.archive_updated = true;
            run.changed.push("Archive updated from the remote".into());
        }
        let outcome = match &receive {
            Ok(true) => "checked",
            Ok(false) => "skipped or unavailable",
            Err(_) if cancel.stopped() => "interrupted",
            Err(_) => "failed",
        };
        log_operation(log, "archive", "receive", started, start, outcome);
        receive?
    };
    run.references_refreshed = fetched;
    cancel.check()?;
    let jobs = select(archive, args, config, paths)?;
    if args
        .confirmed_work
        .is_some_and(|confirmed| confirmed != jobs)
    {
        log.line("Engramma · sync");
        log.record_scope(&args.names);
        log.line("Run outcome · Review required");
        log.line("Run summary · The workspace scope changed after the local preview.");
        run.selection = SelectionOutcome::Changed;
        return Ok(());
    }
    let global_received = if let Some(previous) = &previous
        && let Ok(previous) = std::str::from_utf8(previous)
    {
        git.probe(&[
            "diff",
            "--quiet",
            previous.trim_end(),
            "HEAD",
            "--",
            "global",
            "skills",
            "skills-ignore.txt",
        ])?
        .is_none()
    } else {
        false
    };
    if quiet {
        crate::removed_links::report_to(archive, !args.dry, false, |line| {
            log.line(line);
            run.archive_findings.push(crate::log::sanitize(line));
        })?;
    } else {
        crate::removed_links::report(archive, !args.dry, false)?;
    }
    cancel.check()?;
    let profile = ComputerProfile::load(archive, config, style)?;
    if quiet {
        log.line(if args.dry {
            "Engramma · sync · --dry-run plan"
        } else {
            "Engramma · sync"
        });
    } else {
        crate::report::header(
            log,
            "sync",
            if args.dry {
                "--dry-run local preview"
            } else {
                ""
            },
            Some(archive),
            Some(&profile),
            config,
            style,
            args.verbose,
        );
    }
    let verbose = crate::report::verbose(config, args.verbose);
    let width = crate::report::width(config);
    run.repositories = jobs
        .iter()
        .flat_map(|job| {
            job.repos
                .iter()
                .map(|repo| format!("{}/{}", job.name, repo.folder))
        })
        .collect();
    let names = jobs.iter().map(|job| job.name.as_str()).collect::<Vec<_>>();
    let validation = activity.during("destinations", |detail| {
        detail("Checking for conflicting paths");
        project_destinations::validate_selected(
            archive,
            &names,
            config,
            paths,
            &profile.agents,
            args.repo,
        )
    })?;
    if !validation.problems.is_empty() {
        return Err(Error::fail(validation.problems.join("\n")));
    }
    // One wrong checkout must not stop the others. Syncing just that one has
    // nothing left to do, so it stops before any change.
    let blocked = validation.checkouts;
    if args.repo.is_some()
        && !args.dry
        && let Some((name, checkout)) = blocked.first_key_value()
        && let Some((workspace, repo)) = name.split_once('/')
    {
        return Err(Error::fail(format!(
            "{name}: {}\n  next step: {}",
            checkout.message(),
            checkout.suggestion(workspace, repo)
        )));
    }
    if !jobs.is_empty() && blocked.is_empty() {
        log.line(&format!("\n {} destinations   ok", style.ok_icon()));
        if !quiet {
            crate::report::block("destinations", "", &[], style, width, verbose, false);
        }
    }
    cancel.check()?;
    if let Some(directory) = directory {
        let path = config::short(directory);
        let config_path = config::short(&config::root().join("paths"));
        if args.dry {
            if !quiet {
                println!(" save {path} in {config_path}");
            }
        } else {
            remember(args.names[0], directory)
                .map_err(|_| Error::fail(format!("cannot save {path} in {config_path}")))?;
        }
    }
    let probes = if args.dry && args.local {
        SshProbes::default()
    } else {
        activity.during("SSH", |_| {
            SshProbes::run(jobs.iter().flat_map(|job| &job.repos))
        })
    };
    let unreachable = if args.dry && !args.local {
        let checkouts = jobs
            .iter()
            .flat_map(|job| job.repos.iter().map(move |repo| (job, repo)))
            .map(|(job, repo)| crate::repository_sync::Checkout {
                name: format!("{}/{}", job.name, repo.folder),
                path: job.directory.join(&repo.folder),
                url: &repo.url,
            })
            .filter(|checkout| {
                checkout.path.join(".git").exists() && !blocked.contains_key(&checkout.name)
            })
            .collect::<Vec<_>>();
        crate::picker::phase("Repositories · git fetch");
        activity.during("repositories", |detail| {
            detail("git fetch");
            crate::repository_sync::refresh(&checkouts, &probes, threads, cancel)
        })
    } else {
        std::collections::BTreeMap::new()
    };
    cancel.check()?;
    let mode = if args.dry { Mode::Dry } else { Mode::Apply };
    let mut archive_notes = Vec::new();
    let has_upstream = git.has_upstream()?;
    run.archive_has_upstream = Some(has_upstream);
    if !has_upstream {
        archive_notes.push(crate::workspace_checks::Notice::no_upstream());
    } else if fetched && git.commit_count("HEAD..@{upstream}")? == 0 {
        archive_notes.push(crate::workspace_checks::Notice::new(
            None,
            "fine",
            "in line with the remote reference",
        ));
    }
    if !quiet {
        crate::report::block(
            "archive",
            &config::short(archive),
            &archive_notes,
            style,
            width,
            verbose,
            !fetched,
        );
    }
    crate::report::log_block(
        log,
        "archive",
        &config::short(archive),
        &archive_notes,
        style,
        !fetched,
    );
    for item in &archive_notes {
        crate::report::log_notice(log, item, style, "     ", 0);
    }
    let executable = std::env::current_exe()?;
    let installed = config::home().join(".local/bin/eng");
    if installed.canonicalize().as_deref().ok() != Some(&executable) {
        log.line(&format!(
            "   set up this computer: {} setup",
            crate::style::shell_path(&executable)
        ));
        if !quiet || planning {
            println!(
                "   {} {}",
                style.dim("set up this computer:"),
                style.command(&format!("{} setup", crate::style::shell_path(&executable)))
            );
        }
    } else if global_received || verbose {
        let hint = if global_received {
            "global updates received, to apply them:"
        } else {
            "update the configuration of this computer:"
        };
        log.line(&format!("   {hint} eng sync global"));
        if !quiet {
            println!(
                "   {} {}",
                style.dim(hint),
                style.command("eng sync global")
            );
        }
    }
    if !jobs.is_empty() {
        log.line(&format!(
            "\n WORKSPACE {}",
            "━".repeat(width.saturating_sub(12))
        ));
        if !quiet {
            crate::report::section("WORKSPACE", style, width);
        }
    }
    let title = preview::title(args.dry);
    let target = match (args.names.as_slice(), args.repo) {
        ([workspace], Some(repo)) => Some(format!("{workspace}/{repo}")),
        ([workspace], None) => Some((*workspace).into()),
        _ => None,
    };
    let preview_target = args.preview_action.then(|| {
        target
            .clone()
            .unwrap_or_else(|| "all workspaces on this computer".into())
    });
    let details = preview::scope(jobs.len(), run.repositories.len());
    let scope = match preview_target.as_ref().or(target.as_ref()) {
        Some(target) => format!("{target} · {details}"),
        None => details,
    };
    let open_browser =
        || crate::picker::ScanBrowser::open(title, scope.clone(), style, activity.enabled());
    let log_scope = if let (Some(name), Some(repo)) = (names.first(), args.repo) {
        vec![format!("{name}/{repo}")]
    } else {
        names.iter().map(|name| (*name).to_owned()).collect()
    };
    let log_scope = log_scope.iter().map(String::as_str).collect::<Vec<_>>();
    log.record_scope(&log_scope);
    let mut browser = if args.screen {
        Some(open_browser()?)
    } else {
        None
    };
    let mut preview = args
        .screen
        .then(|| preview::Preview::new(args.dry, verbose))
        .or_else(|| planning.then(|| preview::Preview::new(true, verbose)));
    let inspector = workspace_checks::Inspector {
        archive,
        config,
        paths,
        agents: &profile.agents,
        probes: &probes,
        mode,
        blocked: &blocked,
    };
    let mut failures = false;
    let mut summaries = Vec::new();
    let mut slow = Vec::new();
    let mut failed_repos = Vec::new();
    let slow_after = config::variable("ENGRAMMA_SLOW_REPO_SECONDS")
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(30);
    let total = run.repositories.len();
    progress.repository_count(0, total);
    for (job_index, selected) in jobs.iter().enumerate() {
        cancel.check()?;
        let is_blocked = |repo: &ProjectRepository| {
            blocked.contains_key(&format!("{}/{}", selected.name, repo.folder))
        };
        let job = &Work {
            name: selected.name.clone(),
            directory: selected.directory.clone(),
            repos: selected
                .repos
                .iter()
                .filter(|repo| !is_blocked(repo))
                .cloned()
                .collect(),
        };
        let count = job.repos.len();
        let mut planned_repositories = Vec::new();
        let scan = browser.as_ref().map(crate::picker::ScanBrowser::progress);
        // Keep inline and alternate-screen renderers mutually exclusive.
        let workspace_activity =
            crate::activity::Activity::new(config, style, args.screen || non_interactive);
        if let Some(scan) = &scan {
            scan.phase(format!("{} · 0/{count} repos", job.name));
        }
        let (mut audit, branches) =
            workspace_activity.repositories(&job.name, count, |inline| -> Result<_> {
                let report = &|task: &str, detail: &str, done| {
                    if let Some(scan) = &scan {
                        let detail = if detail.starts_with("Longest active:") {
                            format!(" · {detail}")
                        } else {
                            String::new()
                        };
                        scan.phase(format!(
                            "{} · {done}/{count} repos · {task}{detail}",
                            job.name
                        ));
                    } else {
                        inline(task, detail, done);
                    }
                };
                let git_results = if args.dry {
                    Vec::new()
                } else {
                    job.prepare(
                        threads,
                        &probes,
                        cancel,
                        progress.active() || scan.is_some(),
                        report,
                        started,
                    )
                };
                for (repo, prepared) in job.repos.iter().zip(&git_results) {
                    let name = format!("{}/{}", job.name, repo.folder);
                    let outcome = match &prepared.result {
                        Ok(true) => {
                            run.changed.push(format!("{name}: cloned"));
                            "done"
                        }
                        Ok(false) => "done",
                        Err(_) if prepared.interrupted => {
                            run.verify
                                .push(format!("{name}: {} interrupted", prepared.action));
                            "interrupted"
                        }
                        Err(_) => "failed",
                    };
                    log.line(&format!(
                        " +{:.3}s · {name} · {} · {outcome} · {:.3}s",
                        prepared.started.as_secs_f64(),
                        prepared.action,
                        prepared.elapsed.as_secs_f64(),
                    ));
                }
                cancel.check()?;
                let inspect =
                    &|task: &str, detail: &str| report(&format!("check {task}"), detail, 0);
                let inspection = Instant::now();
                let mut audit = inspector.workspace_with_activity(&job.name, args.repo, inspect)?;
                log_operation(
                    log,
                    &job.name,
                    "check context",
                    started,
                    inspection,
                    if cancel.stopped() {
                        "interrupted"
                    } else {
                        "done"
                    },
                );
                for repo in selected.repos.iter().filter(|repo| is_blocked(repo)) {
                    let name = format!("{}/{}", job.name, repo.folder);
                    let path = job.directory.join(&repo.folder);
                    let start = audit.items.len();
                    audit.blocked_checkout(&repo.folder, &blocked[&name]);
                    if let Some(preview) = &mut preview {
                        preview.repository(&audit, repo, false, start);
                    }
                    if args.json {
                        let notices = &audit.items[start..];
                        planned_repositories.push(if args.dry {
                            preview::repository_json(repo, &path, false, notices)
                        } else {
                            preview::repository_result_json(repo, &path, false, notices)
                        });
                    }
                    log.line(&format!(" {name} · skipped · {}", blocked[&name].message()));
                    run.completed.insert(name.clone());
                    failed_repos.push(name);
                }
                let mut branches = Vec::new();
                for (index, repo) in job.repos.iter().enumerate() {
                    if cancel.stopped() {
                        break;
                    }
                    let path = job.directory.join(&repo.folder);
                    let start = Instant::now();
                    let name = format!("{}/{}", job.name, repo.folder);
                    let stage = &|_: &str, detail: &str| {
                        report(&format!("update {}", repo.folder), detail, index)
                    };
                    stage(&repo.folder, "");
                    let git_start = audit.items.len();
                    let job_result = git_results.get(index);
                    let mut checkout_complete = false;
                    let mut would_clone = false;
                    match job_result.map(|prepared| &prepared.result) {
                        Some(Ok(true)) => {
                            let branch =
                                current_branch(&Repository::new(&path))?.unwrap_or_default();
                            audit.notice(
                                Some(&repo.folder),
                                "done",
                                format!(
                                    "cloned · {branch} @ {}",
                                    short_head(&Repository::new(&path))?
                                ),
                            );
                            checkout_complete = true;
                        }
                        Some(Ok(false)) => {
                            if let Some(default) = align(&mut audit, repo, &path, stage)? {
                                checkout_complete = true;
                                if !cancel.stopped() {
                                    branches.extend(crate::prune::collect(
                                        &mut audit,
                                        &repo.folder,
                                        &path,
                                        &default,
                                    )?);
                                }
                            }
                        }
                        Some(Err(error)) => {
                            audit.notice(Some(&repo.folder), "problem", &error.message);
                            if !error.detail.is_empty() {
                                audit.private(
                                    Some(&repo.folder),
                                    "info",
                                    error.detail.clone(),
                                    None,
                                );
                            }
                        }
                        None if path.join(".git").exists() => {
                            if let Some(reason) = unreachable.get(&name) {
                                audit.notice(
                                    Some(&repo.folder),
                                    "warning",
                                    format!("not compared with its remote: {reason}"),
                                );
                            }
                            align(&mut audit, repo, &path, stage)?;
                        }
                        None => {
                            would_clone = true;
                            audit.notice(
                                Some(&repo.folder),
                                "planned",
                                format!("git clone {}", repo.url),
                            );
                        }
                    }
                    if let Some(preview) = &mut preview {
                        preview.repository(&audit, repo, would_clone, git_start);
                    }
                    if args.json && !cancel.stopped() {
                        let notices = &audit.items[git_start..];
                        planned_repositories.push(if args.dry {
                            preview::repository_json(repo, &path, would_clone, notices)
                        } else {
                            preview::repository_result_json(
                                repo,
                                &path,
                                job_result.is_some_and(|job| matches!(job.result, Ok(true))),
                                notices,
                            )
                        });
                    }
                    let outcome = if cancel.stopped() && !checkout_complete {
                        "interrupted"
                    } else {
                        run.completed.insert(name.clone());
                        report(&repo.folder, "", index + 1);
                        progress.repository_count(run.completed.len(), total);
                        if let Some(scan) = &scan {
                            scan.count(run.completed.len(), total);
                        }
                        audit.items[git_start..]
                            .iter()
                            .rev()
                            .find(|item| {
                                matches!(
                                    item.status,
                                    "done"
                                        | "current"
                                        | "planned"
                                        | "local"
                                        | "skipped"
                                        | "problem"
                                )
                            })
                            .map_or("checked", |item| item.status)
                    };
                    if outcome == "problem" {
                        failed_repos.push(name.clone());
                    }
                    log_operation(
                        log,
                        &name,
                        if args.dry { "plan update" } else { "checkout" },
                        started,
                        start,
                        outcome,
                    );
                    if let Some(prepared) = job_result {
                        let elapsed = (prepared.elapsed + start.elapsed()).as_secs();
                        if slow_after < 0 || elapsed > slow_after as u64 {
                            slow.push(format!("{name} {elapsed}s"));
                        }
                    }
                }
                Ok((audit, branches))
            })?;
        let asks_prune = !args.dry
            && !cancel.stopped()
            && crate::prune::needs_prompt(&branches, config, args.prune, non_interactive);
        if asks_prune {
            drop(browser.take());
        }
        let prune = if !args.dry && !cancel.stopped() {
            let start = Instant::now();
            let result = crate::prune::apply(
                &mut audit,
                &branches,
                config,
                args.prune,
                non_interactive,
                style,
            );
            if !branches.is_empty() {
                log_operation(
                    log,
                    &job.name,
                    "branch cleanup",
                    started,
                    start,
                    if cancel.stopped() {
                        "interrupted"
                    } else if result.is_ok() {
                        "checked"
                    } else {
                        "failed"
                    },
                );
            }
            result
        } else {
            Ok(0)
        };
        for notice in &audit.items {
            if notice.status == "done" && !notice.message.starts_with("cloned ·") {
                let scope = notice
                    .repo
                    .as_ref()
                    .map_or_else(|| job.name.clone(), |repo| format!("{}/{repo}", job.name));
                run.changed.push(format!("{scope}: {}", notice.message));
            }
        }
        for observation in &audit.memory {
            memory.observe(observation, log);
        }
        if args.dry && !args.screen && !profile.agents.claude_memory {
            memory.excluded_worktree(log, archive, &job.name, args.repo);
        }
        cancel.check()?;
        let deleted_branches = prune?;
        if asks_prune && args.screen && (app || job_index + 1 < jobs.len()) {
            browser = Some(open_browser()?);
        }
        if args.json {
            let mut workspace = preview::workspace_json(&audit, planned_repositories);
            if !args.dry {
                workspace["local_branches_deleted"] = deleted_branches.into();
            }
            run.json_workspaces.push(workspace);
        }
        if let Some(preview) = &mut preview {
            preview.workspace(&audit, !selected.repos.is_empty(), deleted_branches);
        } else {
            failures |= crate::report::sync_audit(
                &audit, style, log, width, verbose, args.repo, !args.json,
            );
        }
        summaries.push(audit);
        cancel.check()?;
    }
    if !args.dry {
        cancel.check()?;
        let scan = browser.as_ref().map(crate::picker::ScanBrowser::progress);
        if let Some(scan) = &scan {
            scan.phase("Archive · save and send".into());
        }
        let archive_activity =
            crate::activity::Activity::new(config, style, non_interactive).with_scan(scan);
        run.delivery.defer_output = browser.is_some() || quiet;
        run.delivery.structured = quiet;
        let previous = git.probe(&["rev-parse", "HEAD"])?;
        let start = Instant::now();
        let sent = archive_sync::send(
            archive_sync::Selection {
                archive,
                workspaces: &names,
                repo: args.repo,
                claude_memory: profile.agents.claude_memory,
            },
            fetched,
            log,
            memory,
            &archive_activity,
            cancel,
            &mut run.delivery,
        );
        if git.probe(&["rev-parse", "HEAD"])? != previous {
            run.archive_committed = true;
            run.changed
                .push("Archive context committed on this computer".into());
        }
        if run.delivery.staged {
            run.changed.push("Archive changes staged for commit".into());
        }
        log_operation(
            log,
            "archive",
            "save and send",
            started,
            start,
            if sent.is_ok() {
                "done"
            } else if cancel.stopped() {
                "interrupted"
            } else {
                "failed"
            },
        );
        cancel.check()?;
        if let Err(error) = sent {
            let mut item = crate::check::archive_state(archive, config, None, true)?;
            item.name = "archive".into();
            if args.json {
                run.archive_findings
                    .push(crate::log::sanitize(&error.message));
            }
            item.notice(None, "problem", error.message);
            if args.json || args.screen {
                failures = true;
                crate::report::log_audit(&item, log);
            } else {
                failures |= crate::report::audit(&item, style, log, args.verbose);
            }
            summaries.push(item);
        } else {
            log.line(&format!(
                " archive save and send complete  {}",
                config::short(archive)
            ));
        }
    }
    cancel.check()?;
    let failed = failures
        || summaries
            .iter()
            .any(|audit| audit.items.iter().any(|notice| notice.status == "problem"));
    let retry_stamp = if run.delivery.push_failed && !run.delivery.push_verified {
        run.delivery.retry_stamp.clone()
    } else {
        None
    };
    if !args.dry {
        log.line(&format!(
            "Run outcome · {}",
            if !failed {
                "Completed"
            } else if run.changed.is_empty() {
                "Failed"
            } else {
                "Partially completed"
            }
        ));
        if run.archive_committed {
            log.line("Run summary · Archive commit saved on this computer.");
        }
        if run.delivery.push_failed {
            log.line("Run summary · Archive push failed.");
        } else if run.delivery.push_verified {
            log.line("Run summary · Archive push confirmed.");
        }
        if let Some(stamp) = &retry_stamp {
            log.record_retry(stamp);
        }
    }
    run.finished = true;
    drop(guard);
    let elapsed = activity.elapsed();
    if args.json {
        log.line(&format!(" Sync elapsed · {:.3}s", elapsed.as_secs_f64()));
        log.line(&format!("Engramma · sync · result {}", u8::from(failures)));
        if args.dry {
            // Asked to sync, answered with a plan: scripts must not read it as done.
            let waiting = args.plan;
            failures |= waiting;
            println!(
                "{:#}",
                serde_json::json!({
                    "format": "engramma.sync-preview",
                    "version": 1,
                    "ok": !failures,
                    "exit_status": u8::from(failures),
                    "applied": false,
                    "next_step": waiting.then_some("Nothing changed. Repeat with --yes to apply this plan."),
                    "reference_state": if fetched { "refreshed" } else { "local" },
                    "archive_has_upstream": has_upstream,
                    "workspace_path_override": directory,
                    "log_id": log.id(),
                    "workspaces": run.json_workspaces,
                })
            );
        }
        return if failures {
            Err(Error::fail(""))
        } else {
            Ok(())
        };
    }
    let mut browse_result = Ok(());
    if !args.dry && args.screen {
        if let Some(preview) = &mut preview {
            preview.archive(
                run.delivery.push_started,
                run.delivery.push_confirmed,
                &run.delivery.messages,
                summaries
                    .last()
                    .filter(|audit| audit.scope == workspace_checks::AuditScope::Archive),
            );
        }
        if browser.is_none() {
            match open_browser() {
                Ok(view) => browser = Some(view),
                Err(error) => browse_result = Err(error),
            }
        }
    }
    if let Some(preview) = preview {
        let overview = preview.overview();
        if args.dry && (planning || preview_target.is_some()) {
            let state = Overview::load(archive, profile.agents.claude_memory)?;
            let files = names
                .iter()
                .flat_map(|name| state.area_files(name))
                .filter(|file| {
                    args.repo
                        .is_none_or(|repo| archive_overview::in_repo(&file.path, names[0], repo))
                })
                .map(|file| (file.change.tone(), file.change.mark(), file.path.clone()))
                .collect();
            let everything = "all workspaces on this computer".to_owned();
            let target = preview::Target {
                name: preview_target
                    .as_ref()
                    .or(target.as_ref())
                    .unwrap_or(&everything),
                files,
                overview: &state,
                notes: run
                    .archive_findings
                    .iter()
                    .cloned()
                    .chain(directory.map(|directory| {
                        format!(
                            "remember {} for this workspace in {}",
                            config::short(directory),
                            config::short(&config::root().join("paths"))
                        )
                    }))
                    .collect(),
                local: args.local,
                refreshed: fetched,
                blocked: summaries.is_empty() || (args.repo.is_some() && !blocked.is_empty()),
                repair: blocked
                    .iter()
                    .find(|(_, checkout)| checkout.repairable())
                    .map(|(name, _)| name.as_str()),
                changed: args.updated_preview,
            };
            if let Some(browser) = browser {
                browse_result = preview
                    .confirm(browser, &scope, &target, style)
                    .map(|decision| match decision {
                        preview::Decision::Apply => {
                            run.selection = SelectionOutcome::Confirmed(jobs);
                        }
                        preview::Decision::Repair => {
                            if let Some(name) = target.repair {
                                run.selection = SelectionOutcome::Repair(name.to_owned());
                            }
                        }
                        preview::Decision::Cancel => {}
                    });
            } else {
                preview.print(&scope, &target, style, width);
                if args.plan && !target.blocked {
                    run.selection = SelectionOutcome::Confirmed(jobs);
                }
            }
        } else if let Some(browser) = browser {
            browse_result = show_results(
                browser,
                &preview,
                &scope,
                (!args.dry).then_some(&*log),
                retry_stamp.as_deref(),
                (archive, config, style),
            );
        }
        if !app && !planning {
            println!(" {}  {overview}", style.title(title));
            for message in &run.delivery.messages {
                println!("{message}");
            }
        }
        for audit in &summaries {
            if args.dry && !profile.agents.claude_memory {
                memory.excluded_worktree(log, archive, &audit.name, args.repo);
            }
            failures |=
                crate::report::sync_audit(audit, style, log, width, verbose, args.repo, false);
        }
    }
    log.line(&format!(" Sync elapsed · {:.3}s", elapsed.as_secs_f64()));
    if !args.screen && !planning {
        crate::report::summary_details(&summaries, style, verbose, width, log);
    }
    if verbose && !args.screen && !failed_repos.is_empty() {
        println!(
            " {}  {}",
            style.title("failed repos"),
            failed_repos.join(", ")
        );
    }
    if !app && !slow.is_empty() {
        println!(
            " {}  over {slow_after}s  {}",
            style.title("slow repos"),
            slow.join(" · ")
        );
    }
    std::mem::take(memory).finish(log);
    crate::report::summary_outcome(
        &summaries,
        style,
        log,
        args.dry,
        failures,
        Some(elapsed),
        verbose && !args.screen,
        width,
    );
    browse_result?;
    if failures {
        Err(Error::fail(""))
    } else {
        Ok(())
    }
}

/// Keeps the results open after a retry.
fn show_results(
    browser: crate::picker::ScanBrowser,
    preview: &preview::Preview,
    scope: &str,
    log: Option<&RunLog>,
    mut retry: Option<&str>,
    (archive, config, style): (&Path, &Config, &Style),
) -> Result<()> {
    let mut browser = Some(browser);
    let mut notice = None;
    let mut cursor = 0;
    loop {
        let mut report = preview.report(scope, retry.is_some(), notice.take(), style);
        report.findings.extend(
            log.and_then(RunLog::path)
                .and_then(|path| crate::log::finding(path, style)),
        );
        let choice = match browser.take() {
            Some(browser) => browser.findings(&report, &mut cursor, style)?,
            None => crate::picker::findings::open(&report, &mut cursor, style)?,
        };
        let (Some(preview::Choice::Retry), Some(log), Some(stamp)) = (choice, log, retry) else {
            return Ok(());
        };
        if !crate::log::confirm_retry(log.id().unwrap_or("this run"), style)? {
            continue;
        }
        let screen =
            crate::picker::ScanBrowser::open("Send commits", "Archive".into(), style, true)?;
        let result = crate::save::retry_recorded_push(archive, config, style, stamp);
        drop(screen);
        if result.is_ok() {
            log.clear_retry();
            retry = None;
        }
        notice = Some(crate::log::retry_result(result, style)?);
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
