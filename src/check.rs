use crate::report::{CheckAction, CheckTargets, plural};
use crate::{
    Error, Result, archive,
    config::{self, Config},
    git::Repository,
    log::RunLog,
    profile::ComputerProfile,
    project_destinations, repository_sync,
    style::Style,
    workspace_checks::{self, Audit},
    workspace_environment::SshProbes,
};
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
                CheckAction::Repair(workspace, repo) => {
                    if let Some(line) =
                        crate::repair::app(&archive, &workspace, &repo, config, style)?
                    {
                        crate::picker::plan::acknowledge("Repair origin", line, style)?;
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
                    crate::picker::plan::acknowledge("Send commits", line, style)?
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
            "warning",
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
    let explicit_browse = args.contains(&"--browse");
    let select = args.contains(&"--select");
    let interactive = crate::terminal_prompt::interactive(non_interactive);
    for (enabled, option) in [(explicit_browse, "--browse"), (select, "--select")] {
        if enabled && json_output {
            return Err(Error::usage(
                "check",
                format!("{option} cannot be combined with --json"),
            ));
        }
        if enabled && !interactive {
            return Err(Error::usage(
                "check",
                format!("{option} requires an interactive terminal"),
            ));
        }
    }
    let browse = explicit_browse || select;
    // --refresh is the default. It stays valid for existing scripts.
    let refresh = !args.contains(&"--local");
    if !refresh && args.contains(&"--refresh") {
        return Err(Error::usage(
            "check",
            "--local and --refresh cannot be combined",
        ));
    }
    let source = if refresh {
        "Complete check"
    } else {
        "Local check"
    };
    let verbose = crate::report::verbose(
        config,
        args.iter().any(|arg| matches!(*arg, "-v" | "--verbose")),
    );
    let mut names = Vec::new();
    let mut repo = None;
    let mut words = args.iter().copied();
    while let Some(arg) = words.next() {
        match arg {
            "--local" | "--refresh" | "--browse" | "--select" | "-v" | "--verbose" => {}
            "--repo" => {
                if repo.is_some() {
                    return Err(Error::usage("check", "--repo may be specified once"));
                }
                repo = Some(
                    words
                        .next()
                        .filter(|value| !value.is_empty() && !value.starts_with('-'))
                        .ok_or_else(|| Error::usage("check", "Missing repository after --repo"))?,
                );
            }
            "--" => return Err(Error::usage("check", "Unexpected --")),
            flag if flag.starts_with('-') => {
                return Err(Error::usage("check", format!("Unknown option: {flag}")));
            }
            name => names.push(name),
        }
    }
    if repo.is_some() && (names.len() != 1 || names == ["global"] || select) {
        return Err(Error::usage(
            "check",
            "--repo requires one named workspace without --select",
        ));
    }
    if select && (names.len() > 1 || names == ["global"]) {
        return Err(Error::usage(
            "check",
            "--select accepts at most one named workspace",
        ));
    }
    let check_computer = !select && (names.is_empty() || names == ["global"]);
    let directory = match archive::select(explicit) {
        Ok(directory) => directory,
        Err(error) => {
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
            audit.notice(None, "problem", error.message);
            audit.suggest("eng init creates a new archive; eng setup <address or directory> links an existing one");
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
                    CheckTargets::default(),
                    verbose,
                    style,
                )?;
                crate::report::summary_outcome(
                    &audits, style, &mut log, false, true, None, false, 80,
                );
            } else {
                crate::report::summary(&audits, style, &mut log, false, verbose, true);
            }
            return Err(Error::fail(""));
        }
    };
    let dir = directory.as_path();
    let profile = ComputerProfile::load(dir, config, style)?;
    let available = archive::workspaces(dir)?;
    if names.contains(&"global") && names.len() != 1 {
        return Err(Error::usage(
            "check",
            "global must be used alone: eng check global",
        ));
    }
    for &name in &names {
        if name != "global"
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
        names.first().copied().filter(|n| *n != "global"),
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
        let selection = if names.is_empty() {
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
    let mut groups = Vec::new();
    let mut blocked = project_destinations::BlockedCheckouts::new();
    let paths = progress.during("destinations", |detail| -> Result<_> {
        detail("Looking up workspace directories");
        let paths = if names == ["global"] {
            config::WorkspacePaths::new()
        } else {
            config::workspace_paths()?
        };
        if names.is_empty() {
            for name in &available {
                let manifest = dir.join("workspaces").join(name);
                if config::Workspace::directory(&manifest, name, config, &paths)?.is_dir() {
                    names.push(name);
                }
            }
        }
        if !names.is_empty() && names != ["global"] {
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
            if !validation.problems.is_empty() {
                groups.push(("destinations", validation.problems));
            }
        }
        Ok(paths)
    })?;
    if show_details && names != ["global"] && !names.is_empty() && groups.is_empty() {
        crate::report::block("destinations", "", &[], style, width, verbose, false);
    }
    if !select && check_computer && names != ["global"] {
        log.record_scope(&names);
    }
    let destinations_ok = groups.iter().all(|(name, _)| *name != "destinations");
    let mut audits = Vec::new();
    let mut actions = Vec::new();
    cancel.check()?;
    if destinations_ok && (check_computer || refresh) {
        if show_details && check_computer {
            crate::report::section("THIS COMPUTER", style, width);
            if names == ["global"] {
                println!(" global files");
            }
        }
        let archive_audit = progress.during(
            if refresh {
                "Refreshing archive references"
            } else {
                "archive"
            },
            |detail| {
                detail("Comparing the saved archive and Git references");
                archive_inspection(
                    dir,
                    config,
                    refresh.then_some(&cancel),
                    check_computer,
                    crate::picker::in_app().then_some(&mut actions),
                )
            },
        )?;
        if show_details && !check_computer {
            crate::report::block(
                "archive",
                &config::short(&archive_audit.directory),
                &archive_audit.items,
                style,
                width,
                verbose,
                true,
            );
        }
        if check_computer {
            let inspection =
                progress.during("Checking this computer", |activity| -> Result<_> {
                    let mut inspection = crate::workstation::inspect(
                        dir,
                        config,
                        &profile,
                        workspace_checks::Mode::Check,
                        false,
                        activity,
                    )?;
                    if crate::project_destinations::agent(&profile.agents, "claude") {
                        let start = inspection.audit.items.len();
                        if profile.agents.claude_memory {
                            check_memory_directory(&mut inspection.audit);
                        }
                        crate::session::inspect(
                            &mut inspection.audit,
                            dir,
                            &config.get("session_start"),
                        )?;
                        inspection.audit.mark_area(start, "claude code");
                    }
                    crate::removed_links::check(dir, &mut inspection.audit)?;
                    Ok(inspection)
                })?;
            if show_details {
                inspection.display(&archive_audit, style, width, verbose, false);
            }
            audits.push(archive_audit);
            audits.push(inspection.audit);
        } else {
            audits.push(archive_audit);
        }
    }
    if destinations_ok && names != ["global"] {
        let mut repos = Vec::new();
        let mut checkouts = Vec::new();
        if refresh {
            for name in &names {
                repos.extend(
                    config::Workspace::repositories(&dir.join("workspaces").join(name))?
                        .into_iter()
                        .filter(|candidate| {
                            repo.is_none_or(|selected| candidate.folder == selected)
                        }),
                );
            }
        }
        if show_details && !names.is_empty() {
            crate::report::section("WORKSPACE", style, width);
        }
        let probes = if refresh {
            progress.during("Remote access", |_| SshProbes::run(repos.iter()))
        } else {
            SshProbes::default()
        };
        let mut works = Vec::new();
        for &name in &names {
            let mut work =
                config::Workspace::read(&dir.join("workspaces").join(name), name, config, &paths)?;
            work.repos.retain(|candidate| {
                repo.is_none_or(|selected| candidate.folder == selected)
                    && candidate.checkout_present(&work.directory)
                    && !blocked.contains_key(&format!("{name}/{}", candidate.folder))
            });
            works.push(work);
        }
        for (work, name) in works.iter().zip(&names) {
            checkouts.extend(work.repos.iter().map(|entry| repository_sync::Checkout {
                name: format!("{name}/{}", entry.folder),
                path: work.directory.join(&entry.folder),
                url: &entry.url,
            }));
        }
        let unreachable = if refresh {
            progress.during("New commits in the repositories", |detail| {
                detail("git fetch");
                repository_sync::refresh(
                    &checkouts,
                    &probes,
                    config.get("threads").parse().unwrap_or(3),
                    &cancel,
                )
            })
        } else {
            std::collections::BTreeMap::new()
        };
        let inspector = workspace_checks::Inspector {
            archive: dir,
            config,
            paths: &paths,
            agents: &profile.agents,
            probes: &probes,
            mode: workspace_checks::Mode::Check,
            review: None,
            blocked: &blocked,
        };
        for (&name, work) in names.iter().zip(&works) {
            cancel.check()?;
            let mut audit = progress.workspace(name, |activity| {
                inspector.workspace_with_activity(name, repo, activity)
            })?;
            for entry in &work.repos {
                let failure = unreachable.get(&format!("{name}/{}", entry.folder));
                if let Some(reason) = failure {
                    audit.notice(
                        Some(&entry.folder),
                        "warning",
                        format!("not compared with its remote: {reason}"),
                    );
                }
                repository_sync::incoming(
                    &mut audit,
                    entry,
                    &work.directory.join(&entry.folder),
                    refresh && failure.is_none(),
                )?;
            }
            if show_details {
                crate::report::check_workspace(&audit, style, width, true, true);
            }
            audits.push(audit);
        }
    }
    cancel.check()?;
    let elapsed = progress.elapsed();
    let problem_count = groups
        .iter()
        .map(|(_, problems)| problems.len())
        .sum::<usize>()
        + audits
            .iter()
            .flat_map(|audit| &audit.items)
            .filter(|notice| notice.status == "problem")
            .count();
    let incomplete = "The check is incomplete for this configuration in the Rust build.";
    let pending = audits.iter().any(|audit| {
        audit
            .items
            .iter()
            .any(|notice| notice.status == "incomplete")
    });
    if json_output {
        log.line("Engramma · check");
    }
    for (name, problems) in &groups {
        log.line(name);
        for problem in problems {
            log.line(&format!("   problem · {problem}"));
        }
    }
    for audit in &audits {
        crate::report::log_audit(audit, &mut log);
    }
    if pending {
        log.line(incomplete);
    }
    let failed = problem_count > 0 || pending;
    let mut group_audits = Vec::new();
    for (section, problems) in &groups {
        let mut item = Audit {
            mode: workspace_checks::Mode::Check,
            review: None,
            name: section.to_string(),
            directory: dir.to_owned(),
            items: Vec::new(),
            repos: Vec::new(),
            memory: Vec::new(),
        };
        for problem in problems {
            item.notice(None, "problem", problem.as_str());
        }
        if show_details {
            crate::report::block(&item.name, "", &item.items, style, width, verbose, false);
        }
        group_audits.push(item);
    }
    let repositories: usize = audits.iter().map(|audit| audit.repos.len()).sum();
    let workspaces = names
        .iter()
        .filter(|name| audits.iter().any(|audit| audit.name == **name))
        .count();
    let computer = if check_computer && destinations_ok {
        "this computer · "
    } else {
        ""
    };
    let repository_label = if repositories == 1 {
        "repository"
    } else {
        "repositories"
    };
    let scope = if let Some(repo) = repo {
        format!("{}/{}", names[0], repo)
    } else {
        format!(
            "{computer}{} · {repositories} {repository_label}",
            plural(workspaces, "workspace")
        )
    };
    let missing = if check_computer && names != ["global"] {
        available
            .iter()
            .filter(|name| !names.contains(&name.as_str()))
            .map(String::as_str)
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    if json_output {
        let mut results = groups.iter().flat_map(|(section, problems)| problems.iter().map(move |message| {
            json!({"section": section, "detail": null, "repo": null, "status": "problem", "message": message, "suggestion": null})
        })).collect::<Vec<_>>();
        let mut repos = Vec::new();
        for audit in &audits {
            let detail = config::short(&audit.directory);
            results.extend(audit.items.iter().filter(|notice| notice.safe_message.as_deref() != Some("")).map(|notice| {
                json!({
                    "section": audit.name, "detail": detail, "repo": notice.repo,
                    "status": notice.status, "message": style.message(&notice.message), "suggestion": notice.suggestion,
                    "solved_by": notice.fix.map(workspace_checks::Fix::command)
                })
            }));
            repos.extend(audit.repos.iter().map(|notice| json!({
                "section": audit.name, "repo": notice.repo, "status": notice.status, "message": style.message(&notice.message)
            })));
        }
        if pending {
            results.push(json!({
                "section": "check", "detail": null, "repo": null, "status": "warning",
                "message": incomplete, "suggestion": null
            }));
        }
        println!(
            "{:#}",
            json!({
                "format": "engramma.check", "version": 1, "ok": !failed, "exit_status": u8::from(failed),
                "problems": problem_count, "results": results, "repos": repos,
            })
        );
        audits.extend(group_audits);
        crate::report::json_problems(&audits, style, verbose, width);
    } else {
        audits.extend(group_audits);
        if let Some(browser) = browser {
            cancel.check()?;
            let targets = CheckTargets {
                missing: &missing,
                workspaces: &names,
                repo,
                actions,
            };
            let scope_label = format!("{source} · {scope}");
            let browse_result = if unattended {
                drop(browser);
                Ok(None)
            } else if crate::picker::in_app() {
                {
                    let entry = log.path().and_then(|path| crate::log::finding(path, style));
                    crate::report::check_findings(
                        browser,
                        &audits,
                        &scope_label,
                        targets,
                        entry,
                        style,
                    )
                }
            } else {
                crate::report::browse_findings(
                    browser,
                    &audits,
                    &scope_label,
                    targets,
                    verbose,
                    style,
                )
            };
            let mut memory = crate::memory_report::MemoryReport::default();
            for observation in audits.iter().flat_map(|audit| &audit.memory) {
                memory.observe(observation, &mut log);
            }
            let action = browse_result?;
            if !crate::picker::in_app() {
                println!(" Checked {scope}");
            }
            crate::report::summary_outcome(
                &audits,
                style,
                &mut log,
                false,
                failed,
                Some(elapsed),
                false,
                width,
            );
            if let Some(target) = action {
                return Ok(Some((dir.to_owned(), target)));
            }
            return if failed {
                Err(Error::fail(""))
            } else {
                Ok(None)
            };
        }
        if !verbose {
            println!(" Checked {scope}");
            crate::report::summary_outcome(
                &audits,
                style,
                &mut log,
                false,
                failed,
                Some(elapsed),
                false,
                width,
            );
        }
        if !missing.is_empty() {
            println!(
                "\n {} {}",
                style.info(),
                style.title("not yet on this computer")
            );
            for name in missing {
                println!(
                    "     {}  {} {}",
                    style.repo(name),
                    style.arrow(),
                    style.command(&format!("eng sync {name}"))
                );
            }
        }
        if pending {
            eprintln!("{incomplete}");
        }
        crate::report::summary_details(&audits, style, verbose, width, &mut log);
        let mut memory = crate::memory_report::MemoryReport::default();
        memory.verbose(verbose);
        for observation in audits.iter().flat_map(|audit| &audit.memory) {
            memory.observe(observation, &mut log);
        }
        if verbose {
            memory.finish(&mut log);
        }
        if verbose {
            crate::report::summary_outcome(
                &audits,
                style,
                &mut log,
                false,
                failed,
                Some(elapsed),
                true,
                width,
            );
        } else if let Some(notice) = audits
            .iter()
            .flat_map(|audit| &audit.items)
            .find(|notice| notice.missing_upstream())
        {
            println!(" {}", notice.message);
        }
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
        mode: workspace_checks::Mode::Check,
        review: None,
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
        audit.notice(None, "info", String::from_utf8_lossy(&revision).trim_end());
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
            audit.notice(None, "warning", "git fetch failed: the archive was not compared with its remote (check network and SSH key)");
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
                audit.notice(None, "problem", format!("engramma: {} only on this computer and {behind} only {remote}; a rebase is needed{suffix}", plural(ahead, "commit")));
            } else if behind > 0 {
                audit.sync_updates(
                    None,
                    format!("{} to receive{suffix}", plural(behind, "commit")),
                );
                audit.suggest("eng sync, or eng receive for the archive alone");
            } else {
                audit.notice(
                    None,
                    "fine",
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
                "local",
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
                        && name != "global"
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
                    "global",
                    "skills",
                    "skills-ignore.txt",
                ])?
                .is_some_and(|changed| !changed.is_empty())
            {
                suggestions.push("eng save global".to_owned());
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
                    "local",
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
