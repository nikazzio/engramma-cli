use crate::{
    Error, Result, archive, archive_sync,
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
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Arguments<'a> {
    names: Vec<&'a str>,
    directory: Option<&'a str>,
    repo: Option<&'a str>,
    jobs: Option<usize>,
    prune: bool,
    dry: bool,
    verbose: bool,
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
                "-n" | "--dry-run" => options.dry = true,
                "-v" | "--verbose" => options.verbose = true,
                flag if flag.starts_with('-') => {
                    return Err(Error::usage("sync", format!("Unknown option: {flag}")));
                }
                name => options.names.push(name),
            }
        }
        let global = options.names.contains(&"global");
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

struct Work {
    name: String,
    directory: PathBuf,
    repos: Vec<ProjectRepository>,
}

type Prepared = (
    std::result::Result<bool, crate::repository_sync::RepoFailure>,
    Duration,
);

impl Work {
    fn prepare(
        &self,
        threads: usize,
        probes: &SshProbes,
        cancel: &crate::cancellation::Cancellation,
        progress: &crate::project_progress::Progress,
        stage: &dyn Fn(&str, &str, usize),
    ) -> Result<Vec<Prepared>> {
        let mut git_results = Vec::with_capacity(self.repos.len());
        progress.repository_count(0, self.repos.len());
        for repos in self.repos.chunks(threads.max(1)) {
            let done = git_results.len();
            let results = std::thread::scope(|scope| {
                let workers = repos
                    .iter()
                    .map(|repo| {
                        let path = self.directory.join(&repo.folder);

                        (
                            (
                                &repo.folder,
                                if path.join(".git").exists() {
                                    "git fetch"
                                } else {
                                    "git clone"
                                },
                            ),
                            scope.spawn(move || {
                                let start = Instant::now();
                                let result = prepare_repo(repo, &path, probes, cancel);
                                (result, start.elapsed())
                            }),
                        )
                    })
                    .collect::<Vec<_>>();
                if progress.active() {
                    let started = Instant::now();
                    for ((repo, action), _) in &workers {
                        stage(repo, &format!("{} › {repo} › {action}", self.name), done);
                    }
                    loop {
                        let waiting = workers.iter().find(|(_, worker)| !worker.is_finished());
                        let Some(((repo, _), _)) = waiting else {
                            break;
                        };
                        let finished = workers
                            .iter()
                            .filter(|(_, worker)| worker.is_finished())
                            .count();
                        let completed = done + finished;
                        let total = self.repos.len();
                        progress.repository_count(completed, total);
                        let elapsed = started.elapsed().as_secs();
                        if elapsed > 0 {
                            stage(
                                repo,
                                &format!("{}/{repo} · waiting for remote · {elapsed}s", self.name),
                                completed,
                            );
                        } else {
                            stage(repo, "", completed);
                        }
                        std::thread::sleep(std::time::Duration::from_millis(40));
                    }
                }
                workers
                    .into_iter()
                    .map(|(_, worker)| {
                        worker.join().unwrap_or_else(|_| {
                            (
                                Err("repository job failed".to_owned().into()),
                                Duration::ZERO,
                            )
                        })
                    })
                    .collect::<Vec<_>>()
            });
            cancel.check()?;
            git_results.extend(results);
            progress.repository_count(git_results.len(), self.repos.len());
        }

        Ok(git_results)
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
) -> Result<()> {
    let args = Arguments::parse(words)?;
    if args.names == ["global"] {
        return crate::workstation::apply(
            explicit,
            &words
                .iter()
                .copied()
                .filter(|&word| word != "global")
                .collect::<Vec<_>>(),
            config,
            style,
            crate::terminal_prompt::interactive(non_interactive),
            crate::workstation::Operation::SyncGlobal,
        );
    }
    let archive = archive::select(explicit)?;
    let _guard = if args.dry {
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
    {
        println!(
            " was {} before: it is neither moved nor deleted",
            config::short(previous)
        );
    }
    select(&archive, &args, config, &paths)?;
    let mut log = RunLog::start(config);
    let mut memory = MemoryReport::default();
    memory.verbose(crate::report::verbose(config, args.verbose));
    let outcome = sync(
        &archive,
        &args,
        config,
        style,
        &paths,
        directory.as_deref(),
        &mut log,
        &mut memory,
        non_interactive,
    );
    if outcome.is_err() {
        memory.finish(&mut log);
    }
    if let Err(error) = &outcome {
        log.line(&format!("Engramma · sync · result {}", error.code));
    }
    outcome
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
) -> Result<()> {
    let activity = crate::activity::Activity::new(config, style, false);
    let cancel = crate::cancellation::Cancellation::new()?;
    let progress = crate::project_progress::Progress::start(activity.enabled());
    let git = Repository::new(archive);
    let previous = git.probe(&["rev-parse", "HEAD"])?;
    let fetched =
        !args.dry && archive_sync::receive(archive, config, log, memory, &activity, &cancel)?;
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
    crate::removed_links::report(archive, !args.dry, false)?;
    let profile = ComputerProfile::load(archive, config, style)?;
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
    let verbose = crate::report::verbose(config, args.verbose);
    let width = crate::report::width(config);
    let jobs = select(archive, args, config, paths)?;
    let names = jobs.iter().map(|job| job.name.as_str()).collect::<Vec<_>>();
    let problems = activity.during("destinations", |detail| {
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
    if !problems.is_empty() {
        return Err(Error::fail(problems.join("\n")));
    }
    if !jobs.is_empty() {
        log.line(&format!("\n {} destinations   ok", style.ok_icon()));
        crate::report::block("destinations", "", &[], style, width, verbose, false);
    }
    if let Some(directory) = directory {
        let path = config::short(directory);
        let config_path = config::short(&config::root().join("paths"));
        if args.dry {
            println!(" save {path} in {config_path}");
        } else {
            remember(args.names[0], directory)
                .map_err(|_| Error::fail(format!("cannot save {path} in {config_path}")))?;
        }
    }
    let probes = if args.dry {
        SshProbes::default()
    } else {
        activity.during("SSH", |_| {
            SshProbes::run(jobs.iter().flat_map(|job| &job.repos))
        })
    };
    let mode = if args.dry { Mode::Dry } else { Mode::Apply };
    let threads = args.jobs.unwrap_or_else(|| {
        if config.get("parallel") == "false" {
            1
        } else {
            config.get("threads").parse().unwrap_or(3)
        }
    });
    let mut archive_notes = Vec::new();
    if !git.has_upstream()? {
        archive_notes.push(crate::workspace_checks::Notice::no_upstream());
    } else if fetched && git.commit_count("HEAD..@{upstream}")? == 0 {
        archive_notes.push(crate::workspace_checks::Notice::new(
            None,
            "fine",
            "in line with the remote reference",
        ));
    }
    crate::report::block(
        "archive",
        &config::short(archive),
        &archive_notes,
        style,
        width,
        verbose,
        !fetched,
    );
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
        println!(
            "   {} {}",
            style.dim("set up this computer:"),
            style.command(&format!("{} setup", crate::style::shell_path(&executable)))
        );
    } else {
        let hint = if global_received {
            "global updates received, to apply them:"
        } else {
            "update the configuration of this computer:"
        };
        log.line(&format!("   {hint} eng sync global"));
        println!(
            "   {} {}",
            style.dim(hint),
            style.command("eng sync global")
        );
    }
    if !jobs.is_empty() {
        log.line(&format!(
            "\n WORKSPACE {}",
            "━".repeat(width.saturating_sub(12))
        ));
        crate::report::section("WORKSPACE", style, width);
    }
    let inspector = workspace_checks::Inspector {
        archive,
        config,
        paths,
        agents: &profile.agents,
        probes: &probes,
        mode,
        review: None,
    };
    let mut failures = false;
    let mut summaries = Vec::new();
    let mut slow = Vec::new();
    let mut failed_repos = Vec::new();
    let slow_after = config::variable("ENGRAMMA_SLOW_REPO_SECONDS")
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(30);
    for job in &jobs {
        let count = job.repos.len();
        let (mut audit, branches) =
            activity.repositories(&job.name, count, |report| -> Result<_> {
                let git_results = if args.dry {
                    Vec::new()
                } else {
                    job.prepare(threads, &probes, &cancel, &progress, report)?
                };
                let completed = if args.dry { 0 } else { count };
                let inspect = &|task: &str, detail: &str| report(task, detail, completed);
                let mut audit = inspector.workspace_with_activity(&job.name, args.repo, inspect)?;
                let mut branches = Vec::new();
                for (index, repo) in job.repos.iter().enumerate() {
                    let path = job.directory.join(&repo.folder);
                    let start = Instant::now();
                    let done = if args.dry { index } else { count };
                    let stage = &|task: &str, detail: &str| report(task, detail, done);
                    stage(&repo.folder, "");
                    let git_start = audit.items.len();
                    let job_result = git_results.get(index);
                    match job_result.map(|(result, _)| result) {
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
                        }
                        Some(Ok(false)) => {
                            if let Some(default) = align(&mut audit, repo, &path, stage)? {
                                branches.extend(crate::prune::collect(
                                    &mut audit,
                                    &repo.folder,
                                    &path,
                                    &default,
                                )?);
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
                            audit.notice(
                                Some(&repo.folder),
                                "planned",
                                "git fetch origin to check for updates",
                            );
                            align(&mut audit, repo, &path, stage)?;
                        }
                        None => audit.notice(
                            Some(&repo.folder),
                            "planned",
                            format!("git clone {}", repo.url),
                        ),
                    }
                    if args.dry {
                        report(&repo.folder, "", index + 1);
                    }
                    if audit.items[git_start..]
                        .iter()
                        .any(|item| item.status == "problem")
                    {
                        failed_repos.push(format!("{}/{}", job.name, repo.folder));
                    }
                    if let Some((_, prepare_duration)) = job_result {
                        let elapsed = (*prepare_duration + start.elapsed()).as_secs();
                        if slow_after < 0 || elapsed > slow_after as u64 {
                            slow.push(format!("{}/{} {elapsed}s", job.name, repo.folder));
                        }
                    }
                }
                Ok((audit, branches))
            })?;
        if !args.dry {
            crate::prune::apply(&mut audit, &branches, config, args.prune, non_interactive)?;
        }
        for observation in &audit.memory {
            memory.observe(observation, log);
        }
        if args.dry && !profile.agents.claude_memory {
            memory.excluded_worktree(log, archive, &job.name, args.repo);
        }
        failures |= crate::report::sync_audit(&audit, style, log, width, verbose, args.repo);
        summaries.push(audit);
        cancel.check()?;
    }
    if !args.dry
        && let Err(error) = archive_sync::send(
            archive,
            archive_sync::Selection {
                workspaces: &names,
                repo: args.repo,
                claude_memory: profile.agents.claude_memory,
            },
            fetched,
            log,
            memory,
            &activity,
            &cancel,
        )
    {
        cancel.check()?;
        let mut item = crate::check::archive_state(archive, config, None, true)?;
        item.name = "archive".into();
        item.notice(None, "problem", error.message);
        failures |= crate::report::audit(&item, style, log, args.verbose);
        summaries.push(item);
    } else if !args.dry {
        log.line(&format!(
            "\n {} archive        ok  {}",
            style.ok_icon(),
            config::short(archive)
        ));
        crate::report::block(
            "archive",
            &config::short(archive),
            &[],
            style,
            width,
            verbose,
            false,
        );
    }
    crate::report::summary_details(&summaries, style, verbose, width, log);
    if !failed_repos.is_empty() {
        println!(
            " {}  {}",
            style.title("failed repos"),
            failed_repos.join(", ")
        );
    }
    if !slow.is_empty() {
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
        Some(activity.elapsed()),
        verbose,
        width,
    );
    if failures {
        Err(Error::fail(""))
    } else {
        Ok(())
    }
}
