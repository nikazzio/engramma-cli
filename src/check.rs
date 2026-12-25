pub(crate) mod actions;
mod arguments;
mod inspection;
mod outcome;
use crate::report::plural;
use crate::{
    Error, Result, archive,
    config::{self, Config},
    git::Repository,
    log::RunLog,
    profile::ComputerProfile,
    project_destinations,
    style::Style,
    workspace_checks::{self, Audit, Status},
};
use actions::{CheckAction, CheckTargets};
use arguments::Arguments;
use serde_json::json;
use std::path::Path;

pub(crate) fn app_report(
    explicit: Option<&str>,
    words: &[&str],
    config: &Config,
    style: &Style,
) -> Result<()> {
    loop {
        // Finish the check (including its log and terminal guard) before starting sync.
        match run_once(explicit, words, config, style, false, false, false) {
            Ok(Some((archive, action))) => match action {
                CheckAction::Preview { workspace, repo } => crate::project_sync::app_preview(
                    &archive,
                    vec![&workspace],
                    repo.as_deref(),
                    config,
                    style,
                )
                .map(|_| ())?,
                CheckAction::Again => {}
                CheckAction::Command(command) => crate::picker::copy(&command, style)?,
                CheckAction::Conflicts(target) => {
                    crate::conflicts::app(&archive, &target, config, style)?
                }
                CheckAction::Shared => {
                    crate::project_sync::app_preview(
                        &archive,
                        vec!["shared"],
                        None,
                        config,
                        style,
                    )?;
                }
                CheckAction::Repair(workspace, repo) => {
                    if let Some(line) =
                        crate::repair::app(&archive, &workspace, &repo, config, style)?
                    {
                        crate::picker::plan::acknowledge("Repair origin", vec![line], style)?;
                    }
                }
                CheckAction::Review(workspace) => {
                    crate::review::app(&archive, Some((&workspace, None)), config, style)?
                }
                CheckAction::Retry(run) => {
                    if !crate::log::confirm_retry(run.id(), style)? {
                        continue;
                    }
                    let screen = crate::picker::ScanBrowser::open(
                        "Send commits",
                        "Archive".into(),
                        style,
                        true,
                    )?;
                    let line = crate::log::retry_result(run.send(&archive, config, style), style)?;
                    drop(screen);
                    crate::picker::plan::acknowledge("Send commits", vec![line], style)?
                }
            },
            Ok(None) => return Ok(()),
            Err(error) if error.code == 1 && error.message.is_empty() => return Ok(()),
            Err(error) => return Err(error),
        }
    }
}

/// Repeats the check for the synced target and reports the outcome in one line.
pub(crate) fn after_sync(
    explicit: Option<&str>,
    workspace: Option<&str>,
    repo: Option<&str>,
    config: &Config,
    style: &Style,
) -> Result<crate::picker::Line> {
    let mut words = workspace.into_iter().collect::<Vec<_>>();
    if let Some(repo) = repo {
        words.extend(["--repo", repo]);
    }
    // The sync has just contacted the remotes.
    words.extend(["--local", "--browse"]);
    match run_once(explicit, &words, config, style, false, false, true) {
        Err(error) if error.code != 1 || !error.message.is_empty() => Err(error),
        _ => Ok(crate::log::LastRuns::read().after_sync(style)),
    }
}

fn check_memory_directory(audit: &mut Audit) {
    let file = config::directory("ENGRAMMA_CLAUDE_HOME", ".claude").join("settings.json");
    if file.is_file()
        && let Ok(bytes) = std::fs::read(file)
        && let Ok(settings) = serde_json::from_slice::<serde_json::Value>(&bytes)
        && settings["autoMemoryDirectory"]
            .as_str()
            .is_some_and(|path| !path.trim().is_empty())
    {
        audit.notice(
            None,
            Status::Warning,
            "Claude Code sets autoMemoryDirectory. Check /memory before relying on sync. Engramma manages only the default project memory directories.",
        );
    }
}

pub(crate) fn run(
    explicit: Option<&str>,
    args: &[&str],
    config: &Config,
    style: &Style,
    json_output: bool,
    non_interactive: bool,
) -> Result<()> {
    run_once(
        explicit,
        args,
        config,
        style,
        json_output,
        non_interactive,
        false,
    )
    .map(|_| ())
}

fn run_once(
    explicit: Option<&str>,
    args: &[&str],
    config: &Config,
    style: &Style,
    json_output: bool,
    non_interactive: bool,
    // Records the outcome without opening the report.
    unattended: bool,
) -> Result<Option<(std::path::PathBuf, CheckAction)>> {
    let interactive = crate::terminal_prompt::interactive(non_interactive);
    let Arguments {
        mut names,
        mut repo,
        select,
        browse,
        refresh,
        verbose,
    } = Arguments::parse(args, config, interactive, json_output)?;
    let source = if refresh {
        "Complete check"
    } else {
        "Local check"
    };
    let check_computer = !select && (names.is_empty() || names == ["shared"]);
    let directory = match archive::select(explicit) {
        Ok(directory) => directory,
        Err(error) => return unavailable(error, config, style, verbose, browse, json_output),
    };
    let dir = directory.as_path();
    let profile = ComputerProfile::load(dir, config, style)?;
    let available = archive::workspaces(dir)?;
    // Programs alone: neither the workspaces nor the rest of this computer.
    let tools = names == ["tools"];
    if tools {
        names.clear();
    }
    for &name in &names {
        if name != "shared"
            && (!archive::valid_workspace(name) || !available.iter().any(|entry| entry == name))
        {
            let available = if available.is_empty() {
                "none".into()
            } else {
                available.join(" ")
            };
            return Err(Error::usage(
                "check",
                format!("Unknown workspace: '{name}' (available: {available})"),
            ));
        }
    }
    let selected = if select {
        let Some(selected) = crate::workspace_picker::select(
            dir,
            config,
            style,
            names.first().copied(),
            "Choose what to check",
        )?
        else {
            return Ok(None);
        };
        Some(selected)
    } else {
        None
    };
    if let Some((workspace, selected_repo)) = &selected {
        names.clear();
        names.push(workspace.as_str());
        repo = selected_repo.as_deref();
    }
    if let Some(repo) = repo {
        let workspace = dir.join("workspaces").join(names[0]);
        if !config::Workspace::repositories(&workspace)?
            .iter()
            .any(|candidate| candidate.folder == repo)
        {
            return Err(Error::usage(
                "check",
                format!("Unknown repository: '{repo}' in {}", names[0]),
            ));
        }
    }
    let _scope = crate::picker::scope(
        "Check",
        names.first().copied().filter(|n| *n != "shared"),
        repo,
    );
    let mut log = RunLog::start(config);
    if let Some(repo) = repo {
        let scope = format!("{}/{}", names[0], repo);
        log.record_scope(&[&scope]);
    } else if !names.is_empty() {
        log.record_scope(&names);
    }
    let width = crate::report::width(config);
    if browse {
        log.line(&format!(
            "Engramma · check · {source} · {}",
            config::short(dir)
        ));
    } else if !json_output {
        crate::report::header(
            &mut log,
            "check",
            if refresh {
                "complete check"
            } else {
                "local check · remotes not contacted"
            },
            Some(dir),
            Some(&profile),
            config,
            style,
            verbose,
        );
    }
    let progress = crate::activity::Activity::new(config, style, json_output || !interactive);
    let cancel = crate::cancellation::Cancellation::new()?;
    let browser = if browse {
        let selection = if tools {
            "programs".into()
        } else if names.is_empty() {
            "this computer and present workspaces".into()
        } else if let Some(repo) = repo {
            format!("{}/{}", names[0], repo)
        } else {
            names.join(" · ")
        };
        Some(crate::picker::ScanBrowser::open(
            "Check diagnostics",
            format!("{source} · {selection}"),
            style,
            progress.enabled(),
        )?)
    } else {
        None
    };
    let progress = progress.with_scan(browser.as_ref().map(crate::picker::ScanBrowser::progress));
    let _cursor = crate::project_progress::Progress::start(progress.enabled() && !browse);
    let show_details = !json_output && !browse && verbose;
    let mut problems = Vec::new();
    let mut blocked = project_destinations::BlockedCheckouts::new();
    let paths = progress.during("destinations", |detail| -> Result<_> {
        detail("Looking up workspace directories");
        let paths = if names == ["shared"] {
            config::WorkspacePaths::new()
        } else {
            config::workspace_paths()?
        };
        if names.is_empty() && !tools {
            for name in &available {
                let manifest = dir.join("workspaces").join(name);
                if config::Workspace::directory(&manifest, name, config, &paths)?.is_dir() {
                    names.push(name);
                }
            }
        }
        if !names.is_empty() && names != ["shared"] {
            detail("Checking for conflicting paths");
            let validation = project_destinations::validate_selected(
                dir,
                &names,
                config,
                &paths,
                &profile.agents,
                repo,
            )?;
            blocked = validation.checkouts;
            problems = validation.problems;
        }
        Ok(paths)
    })?;
    if show_details && names != ["shared"] && !names.is_empty() && problems.is_empty() {
        crate::report::block("destinations", "", &[], style, width, verbose, false);
    }
    if !select && check_computer && names != ["shared"] {
        log.record_scope(&names);
    }
    let destinations_ok = problems.is_empty();
    let mut audits = Vec::new();
    let mut actions = Vec::new();
    cancel.check()?;
    if destinations_ok {
        let inspection = inspection::Inspection {
            dir,
            config,
            style,
            profile: &profile,
            paths: &paths,
            blocked: &blocked,
            progress: &progress,
            cancel: &cancel,
            refresh,
            show_details,
            verbose,
            width,
        };
        if !tools && (check_computer || refresh) {
            inspection.computer(
                check_computer,
                names == ["shared"],
                &mut actions,
                &mut audits,
            )?;
        }
        if !tools && names != ["shared"] {
            inspection.workspaces(&names, repo, &mut audits)?;
        }
        if repo.is_none() {
            inspection.programs(tools, check_computer, &names, &mut audits)?;
        }
    }
    cancel.check()?;
    let elapsed = progress.elapsed();
    if !destinations_ok {
        let mut item = Audit {
            scope: workspace_checks::AuditScope::Destinations,
            mode: workspace_checks::Mode::Check,
            name: "destinations".into(),
            directory: dir.to_owned(),
            items: Vec::new(),
            repos: Vec::new(),
            memory: Vec::new(),
        };
        for problem in problems {
            item.notice(None, Status::Problem, problem);
        }
        if show_details {
            crate::report::block(&item.name, "", &item.items, style, width, verbose, false);
        }
        audits.push(item);
    }
    let outcome = outcome::Outcome {
        audits,
        elapsed,
        style,
        verbose,
        width,
    };
    outcome.record(&mut log, json_output);
    let failed = outcome.failed();
    let scope = if tools {
        "the programs of this computer and its workspaces".into()
    } else {
        outcome.scope(
            check_computer && destinations_ok,
            repo.map(|repo| (names[0], repo)),
        )
    };
    let missing = if check_computer && names != ["shared"] {
        available
            .iter()
            .filter(|name| !names.contains(&name.as_str()))
            .map(String::as_str)
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    if json_output {
        outcome.json();
    } else {
        let audits = &outcome.audits;
        if let Some(browser) = browser {
            cancel.check()?;
            let targets = CheckTargets {
                missing: &missing,
                include_computer: check_computer,
                repo,
                actions,
            };
            let scope_label = format!("{source} · {scope}");
            let browse_result = if unattended {
                drop(browser);
                Ok(None)
            } else if crate::picker::in_app() {
                let entry = log.path().and_then(|path| crate::log::finding(path, style));
                crate::report::check_findings(browser, audits, &scope_label, targets, entry, style)
            } else {
                crate::report::browse_findings(
                    browser,
                    audits,
                    &scope_label,
                    targets.missing,
                    verbose,
                    style,
                )
                .map(|()| None)
            };
            outcome.memory(&mut log, false);
            let action = browse_result?;
            if !crate::picker::in_app() {
                println!(" Checked {scope}");
            }
            outcome.summary(&mut log, false);
            if let Some(target) = action {
                return Ok(Some((dir.to_owned(), target)));
            }
            return if failed {
                Err(Error::fail(""))
            } else {
                Ok(None)
            };
        }
        outcome.print(&scope, &missing, &mut log);
    }
    cancel.check()?;
    if failed {
        Err(Error::fail(""))
    } else {
        Ok(None)
    }
}

pub(crate) fn archive_state(
    dir: &Path,
    config: &Config,
    refresh: Option<&crate::cancellation::Cancellation>,
    include_computer: bool,
) -> Result<Audit> {
    archive_inspection(dir, config, refresh, include_computer, None)
}

fn archive_inspection(
    dir: &Path,
    config: &Config,
    refresh: Option<&crate::cancellation::Cancellation>,
    include_computer: bool,
    mut actions: Option<&mut Vec<CheckAction>>,
) -> Result<Audit> {
    let git = Repository::new(dir);
    let mut audit = Audit {
        scope: crate::workspace_checks::AuditScope::Archive,
        mode: workspace_checks::Mode::Check,
        name: if include_computer {
            "engramma"
        } else {
            "archive"
        }
        .into(),
        directory: dir.to_owned(),
        items: Vec::new(),
        repos: Vec::new(),
        memory: Vec::new(),
    };
    if include_computer && let Some(revision) = git.probe(&["log", "-1", "--format=%h · %cs"])? {
        audit.notice(
            None,
            Status::Info,
            String::from_utf8_lossy(&revision).trim_end(),
        );
    }
    workspace_checks::report_lock(&mut audit, None, dir);
    let upstream = git.has_upstream()?;
    if !upstream {
        audit.items.push(workspace_checks::Notice::no_upstream());
    } else {
        let fetched = match refresh {
            // Another operation may hold the archive. Its state is then the last known one.
            Some(cancel) => match archive::lock(dir) {
                Ok(_lock) => {
                    git.fetch_archive(config.get("fetch_timeout").parse().unwrap_or(30), cancel)?
                }
                Err(_) => false,
            },
            None => false,
        };
        if refresh.is_some() && !fetched {
            audit.notice(None, Status::Warning, "git fetch failed: the archive was not compared with its remote (check network and SSH key)");
        } else {
            let behind = git.commit_count("HEAD..@{upstream}")?;
            let ahead = git.commit_count("@{upstream}..HEAD")?;
            let remote = if fetched {
                "on the remote"
            } else {
                "in the local Git reference"
            };
            let suffix = if fetched { "" } else { " · last known state" };
            if behind > 0 && ahead > 0 {
                audit.notice(None, Status::Problem, format!("engramma: {} only on this computer and {behind} only {remote}; a rebase is needed{suffix}", plural(ahead, "commit")));
            } else if behind > 0 {
                audit.sync_updates(
                    None,
                    format!("{} to receive{suffix}", plural(behind, "commit")),
                );
                audit.suggest("eng sync, or eng receive for the archive alone");
            } else {
                audit.notice(
                    None,
                    Status::Fine,
                    format!("in line with the remote reference{suffix}"),
                );
            }
        }
    }
    if include_computer {
        let changed = git.changed_files()?;
        if changed != 0 {
            let pronoun = if changed == 1 { "it" } else { "them" };
            audit.notice(
                None,
                Status::Local,
                format!(
                    "{} (other computers cannot see {pronoun})",
                    plural(changed, "uncommitted file")
                ),
            );
            let mut suggestions = Vec::new();
            let names = archive::workspaces(dir)?;
            for name in names {
                if git
                    .probe(&[
                        "status",
                        "--porcelain",
                        "--",
                        &format!(":(literal)workspaces/{name}"),
                    ])?
                    .is_some_and(|changed| !changed.is_empty())
                {
                    if let Some(list) = actions.as_deref_mut()
                        && archive::valid_workspace(&name)
                        && name != "shared"
                    {
                        list.push(CheckAction::Review(name.clone()));
                    }
                    suggestions.push(format!("eng save {name}"));
                }
            }
            if git
                .probe(&[
                    "status",
                    "--porcelain",
                    "--",
                    "shared",
                    "skills",
                    "skills-ignore.txt",
                ])?
                .is_some_and(|changed| !changed.is_empty())
            {
                suggestions.push("eng save shared".to_owned());
            }
            if !suggestions.is_empty() {
                audit.suggest(suggestions.join(" · "));
            }
        }
        if upstream {
            let ahead = git.commit_count("@{upstream}..HEAD")?;
            if ahead > 0 {
                audit.notice(
                    None,
                    Status::Local,
                    format!("{} not pushed to the remote", plural(ahead, "commit")),
                );
                if let Some(list) = actions
                    && git.commit_count("HEAD..@{upstream}")? == 0
                    && let Some(run) = crate::log::RecordedRetry::matching(dir)
                {
                    list.push(CheckAction::Retry(run));
                } else {
                    audit.suggest("push engramma: eng save --push-only");
                }
            }
        }
    }
    Ok(audit)
}

fn unavailable(
    error: Error,
    config: &Config,
    style: &Style,
    verbose: bool,
    browse: bool,
    json_output: bool,
) -> Result<Option<(std::path::PathBuf, CheckAction)>> {
    let mut log = RunLog::start(config);
    log.line("Engramma · check · archive unavailable");
    if json_output {
        let suggestion = "eng init creates a new archive; eng setup <address or directory> links an existing one";
        println!(
            "{:#}",
            json!({
                "format": "engramma.check", "version": 1, "ok": false, "exit_status": 1,
                "problems": 1, "results": [{
                    "section": "engramma", "detail": null, "repo": null, "status": "problem",
                    "message": error.message, "suggestion": suggestion
                }], "repos": []
            })
        );
        return Err(Error::fail(""));
    }
    let mut audit = crate::workstation::unavailable(
        &error.message,
        config,
        style,
        false,
        workspace_checks::Mode::Check,
    )?;
    if !browse {
        crate::report::header(
            &mut log,
            "check",
            "local check · remotes not contacted",
            None,
            None,
            config,
            style,
            verbose,
        );
        crate::report::audit(&audit, style, &mut log, verbose);
    }
    audit.notice(None, Status::Problem, error.message);
    audit.suggest(
        "eng init creates a new archive; eng setup <address or directory> links an existing one",
    );
    let audits = [audit];
    if browse {
        crate::report::log_audit(&audits[0], &mut log);
        let browser = crate::picker::ScanBrowser::open(
            "Check diagnostics",
            "Archive unavailable".into(),
            style,
            false,
        )?;
        crate::report::browse_findings(
            browser,
            &audits,
            "Archive unavailable",
            &[],
            verbose,
            style,
        )?;
        crate::report::summary_outcome(&audits, style, &mut log, false, true, None, false, 80);
    } else {
        crate::report::summary(&audits, style, &mut log, false, verbose, true);
    }
    Err(Error::fail(""))
}
