//! Inspect one workspace at a time. Only validated checkouts reach Git workers.
use super::{
    Session, SyncRun, Work,
    checkout::{self, Prepared},
    completion::View,
    log_operation, preview,
};
use crate::{
    Result,
    config::ProjectRepository,
    log::RunLog,
    memory_report::MemoryReport,
    picker::{ScanBrowser, ScanProgress},
    project_progress::Progress,
    prune::Branch,
    workspace_checks::{Audit, AuditScope, Inspector, Mode, Status},
};
use std::{collections::BTreeMap, time::Instant};

pub(super) struct Batch<'a> {
    pub session: &'a Session<'a>,
    pub inspector: Inspector<'a>,
    pub progress: &'a Progress,
    pub threads: usize,
    pub slow_after: i64,
    pub unreachable: BTreeMap<String, String>,
}

struct Inspected {
    audit: Audit,
    branches: Vec<Branch>,
    planned_repositories: Vec<serde_json::Value>,
}

struct Updates<'a> {
    run: &'a mut SyncRun,
    log: &'a mut RunLog,
    preview: &'a mut Option<preview::Preview>,
    scan: Option<&'a ScanProgress>,
    planned_repositories: &'a mut Vec<serde_json::Value>,
    branches: &'a mut Vec<Branch>,
}

impl Batch<'_> {
    /// Returns the findings of every workspace, whether one of them failed and the
    /// finished branches to ask about.
    pub(super) fn run(
        &self,
        jobs: &[Work],
        view: &mut View<'_>,
        log: &mut RunLog,
        memory: &mut MemoryReport,
        run: &mut SyncRun,
    ) -> Result<(Vec<Audit>, bool, Vec<Branch>)> {
        let _timer = crate::timing::phase("Workspace sync");
        let Session {
            archive,
            args,
            config,
            style,
            cancel,
            ..
        } = *self.session;
        let verbose = crate::report::verbose(config, args.verbose);
        let width = crate::report::width(config);
        let mut failures = false;
        let mut summaries = Vec::new();
        let mut waiting = Vec::new();
        for selected in jobs {
            cancel.check()?;
            let Inspected {
                mut audit,
                branches,
                planned_repositories,
            } = self.inspect(selected, view.browser.as_ref(), &mut view.preview, run, log)?;
            let prune = self.session.prune(&mut audit, branches, log);
            run.record_changes(&audit);
            for observation in &audit.memory {
                memory.observe(observation, log);
            }
            if args.dry() && !args.screen() && !self.inspector.agents.claude_memory {
                memory.excluded_worktree(log, archive, &selected.name, args.repo);
            }
            cancel.check()?;
            let (deleted_branches, asked_later) = prune?;
            waiting.extend(asked_later);
            if args.json() {
                let mut workspace = preview::workspace_json(&audit, planned_repositories);
                if !args.dry() {
                    workspace["local_branches_deleted"] = deleted_branches.into();
                }
                run.json_workspaces.push(workspace);
            }
            if let Some(preview) = &mut view.preview {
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
        Ok((summaries, failures, waiting))
    }

    fn inspect(
        &self,
        selected: &Work,
        browser: Option<&ScanBrowser>,
        preview: &mut Option<preview::Preview>,
        run: &mut SyncRun,
        log: &mut RunLog,
    ) -> Result<Inspected> {
        let Session {
            args,
            config,
            style,
            cancel,
            started,
            non_interactive,
            ..
        } = *self.session;
        let Self {
            ref inspector,
            threads,
            progress,
            ..
        } = *self;
        let blocked = inspector.blocked;
        let is_blocked = |repo: &ProjectRepository| {
            blocked.contains_key(&format!("{}/{}", selected.name, repo.folder))
        };
        let job = &Work {
            name: selected.name.clone(),
            directory: selected.directory.clone(),
            programs: Vec::new(),
            repos: selected
                .repos
                .iter()
                .filter(|repo| !is_blocked(repo))
                .cloned()
                .collect(),
        };
        let count = job.repos.len();
        let mut planned_repositories = Vec::new();
        let scan = browser.map(crate::picker::ScanBrowser::progress);
        // Keep inline and alternate-screen renderers mutually exclusive.
        let workspace_activity =
            crate::activity::Activity::new(config, style, args.screen() || non_interactive);
        if let Some(scan) = &scan {
            scan.phase(format!("{} · 0/{count} repos", job.name));
        }
        let (audit, branches) =
            workspace_activity.repositories(&job.name, count, |inline| -> Result<_> {
                let report = &|task: &str, detail: &str, done| {
                    if let Some(scan) = &scan {
                        let detail = if detail.starts_with(super::checkout::LONGEST_ACTIVE) {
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
                let git_results = if args.dry() {
                    Vec::new()
                } else {
                    job.prepare(
                        threads,
                        inspector.probes,
                        cancel,
                        progress.active() || scan.is_some(),
                        report,
                        started,
                    )
                };
                job.record_preparation(self.session.archive, &git_results, run, log);
                cancel.check()?;
                let inspect =
                    &|task: &str, detail: &str| report(&format!("check {task}"), detail, 0);
                let inspection = Instant::now();
                let mut audit = inspector.workspace_with_activity(&job.name, args.repo, inspect)?;
                if !args.dry() && !cancel.stopped() {
                    for repo in &job.repos {
                        let _ = crate::check_state::Target {
                            archive: self.session.archive,
                            name: &format!("{}/{}", job.name, repo.folder),
                            path: &job.directory.join(&repo.folder),
                            url: &repo.url,
                        }
                        .key()
                        .and_then(|key| key.record_context(&audit, &repo.folder));
                    }
                }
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
                    if let Some(preview) = preview.as_mut() {
                        preview.repository(&audit, repo, false, start, false);
                    }
                    if args.json() {
                        let notices = &audit.items[start..];
                        planned_repositories.push(if args.dry() {
                            preview::repository_json(repo, &path, false, notices)
                        } else {
                            preview::repository_result_json(repo, &path, false, notices)
                        });
                    }
                    log.line(&format!(" {name} · skipped · {}", blocked[&name].message()));
                    run.completed.insert(name.clone());
                    run.failed_repos.push(name);
                }
                let mut branches = Vec::new();
                let mut updates = Updates {
                    run,
                    log,
                    preview,
                    scan: scan.as_ref(),
                    planned_repositories: &mut planned_repositories,
                    branches: &mut branches,
                };
                self.update(job, &git_results, &mut audit, report, &mut updates)?;
                Ok((audit, branches))
            })?;

        Ok(Inspected {
            audit,
            branches,
            planned_repositories,
        })
    }

    fn update(
        &self,
        job: &Work,
        git_results: &[Prepared],
        audit: &mut Audit,
        report: &dyn Fn(&str, &str, usize),
        updates: &mut Updates<'_>,
    ) -> Result<()> {
        let Session {
            args,
            cancel,
            started,
            ..
        } = *self.session;
        let Self {
            ref unreachable,
            progress,
            slow_after,
            ..
        } = *self;
        let total = updates.run.repositories.len();

        for (index, repo) in job.repos.iter().enumerate() {
            if cancel.stopped() {
                break;
            }
            let path = job.directory.join(&repo.folder);
            let start = Instant::now();
            let name = format!("{}/{}", job.name, repo.folder);
            let stage =
                &|_: &str, detail: &str| report(&format!("update {}", repo.folder), detail, index);
            stage(&repo.folder, "");
            let git_start = audit.items.len();
            let job_result = git_results.get(index);
            let result = checkout::inspect(
                repo,
                &path,
                job_result,
                unreachable.get(&name),
                audit,
                updates.branches,
                stage,
            )?;
            let cloned = job_result.is_some_and(|job| matches!(job.result, Ok(true)));
            if let Some(preview) = updates.preview.as_mut() {
                if args.screen()
                    && args.repo.is_some()
                    && !args.local
                    && let Some(branch) = result.current
                {
                    // A clean checkout may still need the end-of-sync branch question.
                    match crate::prune::collect(audit, &repo.folder, &path, &branch) {
                        Ok(branches) if branches.is_empty() => preview.verified_current = true,
                        Ok(_) => audit.notice(
                            Some(&repo.folder),
                            Status::Warning,
                            "Finished branches remain. Sync checks which can be cleaned up.",
                        ),
                        Err(_) => audit.notice(
                            Some(&repo.folder),
                            Status::Warning,
                            "Could not check finished branches.",
                        ),
                    }
                }
                preview.repository(
                    audit,
                    repo,
                    result.would_clone,
                    git_start,
                    unreachable.contains_key(&name),
                );
                if cloned {
                    preview.cloned();
                }
            }
            if args.json() && !cancel.stopped() {
                let notices = &audit.items[git_start..];
                updates.planned_repositories.push(if args.dry() {
                    preview::repository_json(repo, &path, result.would_clone, notices)
                } else {
                    preview::repository_result_json(repo, &path, cloned, notices)
                });
            }
            let outcome = if cancel.stopped() && !result.complete {
                "interrupted"
            } else {
                updates.run.completed.insert(name.clone());
                report(&repo.folder, "", index + 1);
                progress.repository_count(updates.run.completed.len(), total);
                if let Some(scan) = updates.scan {
                    scan.count(updates.run.completed.len(), total);
                }
                audit.items[git_start..]
                    .iter()
                    .rev()
                    .find(|item| {
                        matches!(
                            item.status,
                            Status::Done
                                | Status::Current
                                | Status::Planned
                                | Status::Local
                                | Status::Skipped
                                | Status::Problem
                        )
                    })
                    .map_or("checked", |item| item.status.as_str())
            };
            if outcome == Status::Problem.as_str() {
                updates.run.failed_repos.push(name.clone());
            }
            log_operation(
                updates.log,
                &name,
                if args.dry() {
                    "plan update"
                } else {
                    "checkout"
                },
                started,
                start,
                outcome,
            );
            if let Some(prepared) = job_result {
                let elapsed = (prepared.elapsed + start.elapsed()).as_secs();
                if slow_after < 0 || elapsed > slow_after as u64 {
                    updates.run.slow.push(format!("{name} {elapsed}s"));
                }
            }
        }

        Ok(())
    }
}

impl Session<'_> {
    fn prune(
        &self,
        audit: &mut Audit,
        branches: Vec<Branch>,
        log: &mut RunLog,
    ) -> Result<(usize, Vec<Branch>)> {
        let Self {
            args,
            config,
            started,
            non_interactive,
            cancel,
            ..
        } = *self;
        if !args.dry() && !cancel.stopped() {
            let start = Instant::now();
            let found = !branches.is_empty();
            // A JSON client gets the answer in the result, never a question.
            let silent = non_interactive || args.json();
            let result = crate::prune::settle(audit, branches, config, args.prune, silent);
            if found {
                log_operation(
                    log,
                    &audit.name,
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
            Ok((0, Vec::new()))
        }
    }

    /// The question about the finished branches of every workspace, when the work is
    /// done and sent. The app and the shell delete the same branches.
    pub(super) fn finished_branches(
        &self,
        branches: &[Branch],
        view: &mut View<'_>,
        log: &mut RunLog,
    ) -> Result<Option<Audit>> {
        let Self {
            archive,
            args,
            config,
            style,
            started,
            cancel,
            ..
        } = *self;
        if branches.is_empty() || cancel.stopped() {
            return Ok(None);
        }
        let start = Instant::now();
        drop(view.browser.take());
        let width = crate::report::width(config);
        let screen = args.screen() || crate::picker::in_app();
        let chosen = match crate::prune::ask(branches, screen, style, width) {
            // Ended by a signal: nobody has agreed to delete anything.
            Err(error) if error.code > 128 => Vec::new(),
            answer => answer?,
        };
        let mut audit = Audit {
            scope: AuditScope::Branches,
            mode: Mode::Apply,
            name: "finished branches".into(),
            directory: archive.to_owned(),
            items: Vec::new(),
            repos: Vec::new(),
            memory: Vec::new(),
        };
        let deleted = crate::prune::delete(&mut audit, &chosen)?;
        log_operation(log, "branches", "cleanup", started, start, "checked");
        crate::report::log_audit(&audit, log);
        if let Some(preview) = &mut view.preview {
            preview.branches(&audit, deleted);
        } else {
            let verbose = crate::report::verbose(config, args.verbose);
            for item in &audit.items {
                crate::report::status_line(
                    "   ",
                    &item.message,
                    item.status,
                    style,
                    width,
                    verbose,
                );
            }
        }
        Ok((!audit.items.is_empty()).then_some(audit))
    }
}
