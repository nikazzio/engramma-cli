//! Inspect one workspace at a time. Only validated checkouts reach Git workers.
use super::{
    Session, SyncRun, Work,
    checkout::{self, Prepared},
    log_operation, preview,
};
use crate::{
    Result,
    config::ProjectRepository,
    log::RunLog,
    picker::{ScanBrowser, ScanProgress},
    project_progress::Progress,
    prune::Branch,
    workspace_checks::{Audit, Inspector, Status},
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

pub(super) struct Inspected {
    pub audit: Audit,
    pub branches: Vec<Branch>,
    pub planned_repositories: Vec<serde_json::Value>,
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
    pub(super) fn inspect(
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
                job.record_preparation(&git_results, run, log);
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
                    if let Some(preview) = preview.as_mut() {
                        preview.repository(&audit, repo, false, start);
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
            if let Some(preview) = updates.preview.as_mut() {
                preview.repository(audit, repo, result.would_clone, git_start);
            }
            if args.json() && !cancel.stopped() {
                let notices = &audit.items[git_start..];
                updates.planned_repositories.push(if args.dry() {
                    preview::repository_json(repo, &path, result.would_clone, notices)
                } else {
                    preview::repository_result_json(
                        repo,
                        &path,
                        job_result.is_some_and(|job| matches!(job.result, Ok(true))),
                        notices,
                    )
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
    pub(super) fn prune(
        &self,
        audit: &mut Audit,
        branches: &[Branch],
        log: &mut RunLog,
    ) -> Result<usize> {
        let Self {
            args,
            config,
            style,
            started,
            non_interactive,
            cancel,
            ..
        } = *self;
        if !args.dry() && !cancel.stopped() {
            let start = Instant::now();
            let result =
                crate::prune::apply(audit, branches, config, args.prune, non_interactive, style);
            if !branches.is_empty() {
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
            Ok(0)
        }
    }
}
