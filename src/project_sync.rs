mod arguments;
mod checkout;
mod delivery;
mod outcome;
mod preflight;
mod preview;
mod workspace;

use arguments::{Arguments, Output, Phase};

use crate::{
    Error, Result, archive,
    archive_overview::{self, Overview},
    archive_sync,
    config::{self, Config, ProjectRepository, Workspace, WorkspacePaths},
    destination,
    git::Repository,
    log::RunLog,
    memory_report::MemoryReport,
    storage,
    style::Style,
    workspace_checks::{self, Mode, Status},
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
    references_refreshed: bool,
    archive_updated: bool,
    archive_committed: bool,
    archive_has_upstream: Option<bool>,
    archive_findings: Vec<String>,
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
    if json_output {
        args.output = Output::Json;
    }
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
    if args.json() && args.names == ["global"] {
        let apply = !args.dry() && (args.yes || unattended);
        let (audits, outcome) =
            crate::workstation::sync_global(explicit, !apply, args.verbose, None, config, style)?;
        crate::report::json_problems(
            &audits,
            style,
            crate::report::verbose(config, args.verbose),
            crate::report::width(config),
        );
        let waiting = !args.dry() && !apply;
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
    if args.json() && !args.dry() && !args.yes && !unattended {
        // JSON cannot ask, so it answers with the plan.
        args.phase = Phase::Plan;
    }
    if args.dry() || args.yes || (unattended && !args.select) {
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
            phase: Phase::Plan,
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
                output: Output::Screen,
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
    if args.browse || args.select {
        args.output = Output::Screen;
    }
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
    run.record_selection(&select(&archive, &args, config, &paths)?);
    let cancel = crate::cancellation::Cancellation::new()?;
    let started = Instant::now();
    let mut log = RunLog::start(config);
    let mut memory = MemoryReport::default();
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
    if args.json() && !args.dry() {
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
    fn sync(
        &self,
        log: &mut RunLog,
        memory: &mut MemoryReport,
        run: &mut SyncRun,
        guard: Option<fs::File>,
    ) -> Result<()> {
        let Session {
            archive,
            args,
            config,
            style,
            paths,
            directory,
            non_interactive,
            cancel,
            ..
        } = *self;
        let app = crate::picker::in_app();
        // A plan has its own output: the same steps that the app shows.
        let planning = args.dry() && args.output == Output::Text;
        let quiet = app || args.json() || planning;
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
        let fetched = self.receive(&activity, previous.as_deref(), log, memory, run, quiet)?;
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
        let (profile, global_received) = self.load_profile(previous.as_deref(), log, run, quiet)?;
        let verbose = crate::report::verbose(config, args.verbose);
        let width = crate::report::width(config);
        run.record_selection(&jobs);
        let names = jobs.iter().map(|job| job.name.as_str()).collect::<Vec<_>>();
        let blocked = self.destinations(&names, &profile, &activity, log, quiet)?;
        let (probes, unreachable) = self.remotes(&jobs, &blocked, threads, &activity);
        cancel.check()?;
        let mode = if args.dry() { Mode::Dry } else { Mode::Apply };
        self.archive_notes(run, log, quiet, planning, global_received, verbose)?;
        if !jobs.is_empty() {
            log.line(&format!(
                "\n WORKSPACE {}",
                "━".repeat(width.saturating_sub(12))
            ));
            if !quiet {
                crate::report::section("WORKSPACE", style, width);
            }
        }
        let title = preview::title(args.dry());
        let target = match (args.names.as_slice(), args.repo) {
            ([workspace], Some(repo)) => Some(format!("{workspace}/{repo}")),
            ([workspace], None) => Some((*workspace).into()),
            _ => None,
        };
        let preview_target = matches!(args.phase, Phase::Confirm { .. }).then(|| {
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
        let mut browser = if args.screen() {
            Some(open_browser()?)
        } else {
            None
        };
        let mut preview =
            (args.screen() || planning).then(|| preview::Preview::new(args.dry(), verbose));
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
        for (job_index, selected) in jobs.iter().enumerate() {
            cancel.check()?;
            let workspace::Inspected {
                mut audit,
                branches,
                planned_repositories,
            } = batch.inspect(selected, browser.as_ref(), &mut preview, run, log)?;
            let asks_prune = !args.dry()
                && !cancel.stopped()
                && crate::prune::needs_prompt(&branches, config, args.prune, non_interactive);
            if asks_prune {
                drop(browser.take());
            }
            let prune = self.prune(&mut audit, &branches, log);
            for notice in &audit.items {
                if notice.status == Status::Done && !notice.message.starts_with("cloned ·") {
                    let scope = notice.repo.as_ref().map_or_else(
                        || selected.name.clone(),
                        |repo| format!("{}/{repo}", selected.name),
                    );
                    run.changed.push(format!("{scope}: {}", notice.message));
                }
            }
            for observation in &audit.memory {
                memory.observe(observation, log);
            }
            if args.dry() && !args.screen() && !profile.agents.claude_memory {
                memory.excluded_worktree(log, archive, &selected.name, args.repo);
            }
            cancel.check()?;
            let deleted_branches = prune?;
            if asks_prune && args.screen() && (app || job_index + 1 < jobs.len()) {
                browser = Some(open_browser()?);
            }
            if args.json() {
                let mut workspace = preview::workspace_json(&audit, planned_repositories);
                if !args.dry() {
                    workspace["local_branches_deleted"] = deleted_branches.into();
                }
                run.json_workspaces.push(workspace);
            }
            if let Some(preview) = &mut preview {
                preview.workspace(&audit, !selected.repos.is_empty(), deleted_branches);
            } else {
                failures |= crate::report::sync_audit(
                    &audit,
                    style,
                    log,
                    width,
                    verbose,
                    args.repo,
                    !args.json(),
                );
            }
            summaries.push(audit);
            cancel.check()?;
        }
        if !args.dry() {
            let selection = archive_sync::Selection {
                archive,
                workspaces: &names,
                repo: args.repo,
                claude_memory: profile.agents.claude_memory,
            };
            if let Some(item) =
                self.deliver(selection, browser.as_ref(), quiet, log, memory, run)?
            {
                failures = true;
                summaries.push(item);
            }
        }
        cancel.check()?;
        let failed = failures
            || summaries.iter().any(|audit| {
                audit
                    .items
                    .iter()
                    .any(|notice| notice.status == Status::Problem)
            });
        let retry_stamp = if run.delivery.push_failed && !run.delivery.push_verified {
            run.delivery.retry_stamp.clone()
        } else {
            None
        };
        if !args.dry() {
            run.record_outcome(log, failed, retry_stamp.as_deref());
        }
        run.finished = true;
        drop(guard);
        let elapsed = activity.elapsed();
        if args.json() {
            log.line(&format!(" Sync elapsed · {:.3}s", elapsed.as_secs_f64()));
            log.line(&format!("Engramma · sync · result {}", u8::from(failures)));
            if args.dry() {
                failures |= args.phase == Phase::Plan;
                run.write_preview(log, directory, args.phase == Phase::Plan, failures);
            }
            return if failures {
                Err(Error::fail(""))
            } else {
                Ok(())
            };
        }
        let mut browse_result = Ok(());
        if !args.dry() && args.screen() {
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
            if args.dry() && (planning || preview_target.is_some()) {
                let state = Overview::load(archive, profile.agents.claude_memory)?;
                let files = names
                    .iter()
                    .flat_map(|name| state.area_files(name))
                    .filter(|file| {
                        args.repo.is_none_or(|repo| {
                            archive_overview::in_repo(&file.path, names[0], repo)
                        })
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
                    changed: matches!(args.phase, Phase::Confirm { updated: true }),
                };
                if let Some(browser) = browser {
                    browse_result =
                        preview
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
                    if args.phase == Phase::Plan && !target.blocked {
                        run.selection = SelectionOutcome::Confirmed(jobs);
                    }
                }
            } else if let Some(browser) = browser {
                browse_result = show_results(
                    browser,
                    &preview,
                    &scope,
                    (!args.dry()).then_some(&*log),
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
                if args.dry() && !profile.agents.claude_memory {
                    memory.excluded_worktree(log, archive, &audit.name, args.repo);
                }
                failures |=
                    crate::report::sync_audit(audit, style, log, width, verbose, args.repo, false);
            }
        }
        log.line(&format!(" Sync elapsed · {:.3}s", elapsed.as_secs_f64()));
        if !args.screen() && !planning {
            crate::report::summary_details(&summaries, style, verbose, width, log);
        }
        if verbose && !args.screen() && !run.failed_repos.is_empty() {
            println!(
                " {}  {}",
                style.title("failed repos"),
                run.failed_repos.join(", ")
            );
        }
        if !app && !run.slow.is_empty() {
            println!(
                " {}  over {slow_after}s  {}",
                style.title("slow repos"),
                run.slow.join(" · ")
            );
        }
        std::mem::take(memory).finish(log);
        crate::report::summary_outcome(
            &summaries,
            style,
            log,
            args.dry(),
            failures,
            Some(elapsed),
            verbose && !args.screen(),
            width,
        );
        browse_result?;
        if failures {
            Err(Error::fail(""))
        } else {
            Ok(())
        }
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
