pub(crate) mod actions;
pub(crate) mod archive;
mod arguments;
mod inspection;
mod outcome;
use crate::{
    Error, Result,
    config::{self, Config},
    log::RunLog,
    profile::ComputerProfile,
    project_destinations,
    style::Style,
    workspace_checks::{self, Audit, Status},
};
use actions::{CheckAction, CheckTargets};
use arguments::Arguments;
use serde_json::json;

/// Read-only snapshot of an explicit check. Never keep executable actions or log contents.
#[derive(Default)]
pub(crate) struct LastCheck {
    report: Option<crate::picker::findings::Report<'static, usize>>,
    cursor: usize,
}

impl LastCheck {
    pub(crate) fn available(&self) -> bool {
        self.report.is_some()
    }

    pub(crate) fn reopen(
        &mut self,
        tree: &crate::picker::board::Tree,
        style: &Style,
    ) -> Result<bool> {
        let Some(report) = &self.report else {
            return Ok(false);
        };
        Ok(crate::picker::findings::reopen(report, &mut self.cursor, style, tree)?.is_some())
    }

    pub(crate) fn remember(
        &mut self,
        mut report: crate::picker::findings::Report<'static, usize>,
        cursor: usize,
    ) {
        report.title = "Last check";
        report.summary.1 = format!("Previous results · {}", report.summary.1);
        report.findings.retain(|row| row.group != "Log");
        for row in &mut report.findings {
            row.buttons = vec![crate::picker::Button::new("c", "Check again", 0)];
        }
        self.cursor = cursor.min(report.findings.len().saturating_sub(1));
        self.report = Some(report);
    }
}

struct Dashboard<'a> {
    tree: &'a crate::picker::board::Tree,
    findings: &'a mut dyn FnMut(&[Audit]),
    /// Only explicit checks open a report and replace the saved selection.
    last: Option<&'a mut LastCheck>,
}

pub(crate) fn app_report(
    explicit: Option<&str>,
    words: &[&str],
    tree: &crate::picker::board::Tree,
    findings: &mut dyn FnMut(&[Audit]),
    config: &Config,
    style: &Style,
    last: &mut LastCheck,
) -> Result<Option<crate::picker::Line>> {
    loop {
        // Finish the check (including its log and terminal guard) before starting sync.
        match run_once(
            explicit,
            words,
            config,
            style,
            false,
            false,
            Some(Dashboard {
                tree,
                findings,
                last: Some(last),
            }),
        ) {
            Ok(Some((archive, action))) => match action {
                CheckAction::Sync { names, repo } => {
                    if let Some(result) = crate::project_sync::app_preview(
                        &archive,
                        names.iter().map(String::as_str).collect(),
                        repo.as_deref(),
                        tree,
                        config,
                        style,
                    )? {
                        return Ok(Some(result));
                    }
                }
                CheckAction::Again => {}
                CheckAction::Command(command) => crate::picker::copy(&command, style)?,
                CheckAction::Conflicts(target) => {
                    crate::conflicts::app(&archive, &target, config, style)?
                }
                CheckAction::Repair(workspace, repo) => {
                    crate::repair::app(&archive, &workspace, &repo, Some(tree), config, style)?;
                }
                CheckAction::Review(workspace, repo) => crate::review::app(
                    &archive,
                    Some((&workspace, repo.as_deref())),
                    tree,
                    config,
                    style,
                )?,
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
            Ok(None) => return Ok(None),
            Err(error) if error.code == 1 && error.message.is_empty() => return Ok(None),
            Err(error) => return Err(error),
        }
    }
}

/// Refresh dashboard findings locally without replacing the sync result.
pub(crate) fn after_sync(
    explicit: Option<&str>,
    workspace: Option<&str>,
    repo: Option<&str>,
    tree: &crate::picker::board::Tree,
    findings: &mut dyn FnMut(&[Audit]),
    config: &Config,
    style: &Style,
) -> Result<()> {
    let mut words = workspace.into_iter().collect::<Vec<_>>();
    if let Some(repo) = repo {
        words.extend(["--repo", repo]);
    }
    // The sync has just contacted the remotes.
    words.extend(["--local", "--browse"]);
    match run_once(
        explicit,
        &words,
        config,
        style,
        false,
        false,
        Some(Dashboard {
            tree,
            findings,
            last: None,
        }),
    ) {
        Err(error) if error.code != 1 || !error.message.is_empty() => Err(error),
        _ => Ok(()),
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
        None,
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
    dashboard: Option<Dashboard<'_>>,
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
    let directory = match crate::archive::select(explicit) {
        Ok(directory) => directory,
        // The archive is there, but this release cannot use it.
        Err(error) if crate::archive::locate(explicit).is_ok() && !json_output => {
            return Err(error);
        }
        Err(error) => {
            return unavailable(explicit, error, config, style, verbose, browse, json_output);
        }
    };
    let dir = directory.as_path();
    let profile = ComputerProfile::load(dir, config, style)?;
    let available = crate::archive::workspaces(dir)?;
    // Programs alone: neither the workspaces nor the rest of this computer.
    let tools = names == ["tools"];
    if tools {
        names.clear();
    }
    for &name in &names {
        if name != "shared"
            && (!crate::archive::valid_workspace(name)
                || !available.iter().any(|entry| entry == name))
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
    } else if tools {
        log.record_scope(&["tools"]);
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
    let silent = dashboard.as_ref().is_some_and(|view| view.last.is_none());
    let progress =
        crate::activity::Activity::new(config, style, silent || json_output || !interactive);
    let cancel = crate::cancellation::Cancellation::new()?;
    let browser = if browse && !silent {
        let selection = if tools {
            "programs".into()
        } else if names.is_empty() {
            "this computer and present workspaces".into()
        } else if let Some(repo) = repo {
            format!("{}/{}", names[0], repo)
        } else {
            names.join(" · ")
        };
        Some(crate::picker::ScanBrowser::with_tree(
            "Check diagnostics",
            format!("{source} · {selection}"),
            style,
            progress.enabled(),
            dashboard.as_ref().map(|view| view.tree.clone()),
        )?)
    } else {
        None
    };
    let progress = progress.with_scan(browser.as_ref().map(crate::picker::ScanBrowser::progress));
    let _cursor = crate::project_progress::Progress::start(progress.enabled() && !browse);
    let show_details = !json_output && !browse && verbose;
    let mut problems = Vec::new();
    // A complete check reports them and goes on with the others.
    let mut unreadable = Vec::new();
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
                match config::Workspace::directory(&manifest, name, config, &paths) {
                    Ok(directory) if directory.is_dir() => names.push(name),
                    Ok(_) => {}
                    Err(error) => unreadable.push((name.as_str(), error.message)),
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
        // Like a sync of everything, it covers the shared files too.
        let scope = names.iter().copied().chain(["shared"]);
        log.record_scope(&scope.collect::<Vec<_>>());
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
        if repo.is_none() {
            inspection.computer(
                if tools {
                    archive::Part::Tools
                } else if check_computer && names != ["shared"] {
                    archive::Part::Everything
                } else {
                    archive::Part::Named(&names)
                },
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
    problems.extend(unreadable.iter().map(|(_, message)| message.clone()));
    if !problems.is_empty() {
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
            .map(String::as_str)
            .filter(|name| {
                !names.contains(name) && !unreadable.iter().any(|(broken, _)| broken == name)
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    if json_output {
        outcome.json();
    } else {
        let audits = &outcome.audits;
        let last = if let Some(view) = dashboard {
            (view.findings)(audits);
            if view.last.is_none() {
                outcome.memory(&mut log, false);
                outcome.summary(&mut log, false);
                return Ok(None);
            }
            view.last
        } else {
            None
        };
        if let Some(browser) = browser {
            cancel.check()?;
            let targets = CheckTargets {
                missing: &missing,
                names: if check_computer && names != ["shared"] {
                    &[]
                } else {
                    &names
                },
                repo,
                actions,
            };
            let scope_label = match (names.as_slice(), repo) {
                (["shared"], _) => format!("{source} · Shared files"),
                ([name], None) if !check_computer => format!("{source} · {name} · {scope}"),
                _ => format!("{source} · {scope}"),
            };
            let browse_result = if crate::picker::in_app() {
                let entry = log.path().and_then(|path| crate::log::finding(path, style));
                crate::report::check_findings(
                    browser,
                    audits,
                    &scope_label,
                    targets,
                    entry,
                    style,
                    last,
                )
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

fn unavailable(
    explicit: Option<&str>,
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
        let suggestion = crate::archive::locate(explicit).is_err().then_some(
            "eng init creates a new archive; eng setup <address or directory> links an existing one",
        );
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
