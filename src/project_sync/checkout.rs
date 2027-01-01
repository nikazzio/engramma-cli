//! Prepare repositories concurrently, then inspect each result in manifest order.
use super::{SyncRun, Work};
use crate::{
    Result,
    config::ProjectRepository,
    git::Repository,
    log::RunLog,
    prune::Branch,
    repository_sync::{align, current_branch, prepare_repo, short_head},
    workspace_checks::{Audit, Status},
    workspace_environment::SshProbes,
};
use std::{
    path::Path,
    time::{Duration, Instant},
};

/// Starts the detail of a stage with the slowest repository.
pub(super) const LONGEST_ACTIVE: &str = "Longest active: ";
pub(super) struct Prepared {
    pub(super) result: std::result::Result<bool, crate::repository_sync::RepoFailure>,
    action: &'static str,
    started: Duration,
    pub(super) elapsed: Duration,
    interrupted: bool,
}

impl Work {
    pub(super) fn record_preparation(
        &self,
        archive: &Path,
        git_results: &[Prepared],
        run: &mut SyncRun,
        log: &mut RunLog,
    ) {
        for (repo, prepared) in self.repos.iter().zip(git_results) {
            let name = format!("{}/{}", self.name, repo.folder);
            if !prepared.interrupted && (prepared.action == "fetch" || prepared.result.is_ok()) {
                let _ = crate::check_state::Target {
                    archive,
                    name: &name,
                    path: &self.directory.join(&repo.folder),
                    url: &repo.url,
                }
                .key()
                .and_then(|key| key.record(prepared.result.is_ok()));
            }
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
    }

    pub(super) fn prepare(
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
                                    format!("{LONGEST_ACTIVE}{action} {repo} · {seconds}s")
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

pub(super) struct Checkout {
    pub(super) complete: bool,
    pub(super) would_clone: bool,
    /// Only a preview with a matching local and remote tip can skip approval.
    pub(super) current: Option<String>,
}

pub(super) fn inspect(
    repo: &ProjectRepository,
    path: &Path,
    job_result: Option<&Prepared>,
    unreachable: Option<&String>,
    audit: &mut Audit,
    branches: &mut Vec<Branch>,
    stage: &dyn Fn(&str, &str),
) -> Result<Checkout> {
    let mut checkout_complete = false;
    let mut current = None;
    let mut would_clone = false;
    match job_result.map(|prepared| &prepared.result) {
        Some(Ok(true)) => {
            let branch = current_branch(&Repository::new(path))?.unwrap_or_default();
            audit.notice(
                Some(&repo.folder),
                Status::Done,
                format!(
                    "cloned · {branch} @ {}",
                    short_head(&Repository::new(path))?
                ),
            );
            checkout_complete = true;
        }
        Some(Ok(false)) => {
            if let Some(default) = align(audit, repo, path, stage)? {
                checkout_complete = true;
                if !crate::cancellation::interrupted() {
                    branches.extend(crate::prune::collect(audit, &repo.folder, path, &default)?);
                }
            }
        }
        Some(Err(error)) => {
            audit.notice(Some(&repo.folder), Status::Problem, &error.message);
            if !error.detail.is_empty() {
                audit.private(Some(&repo.folder), Status::Info, error.detail.clone(), None);
            }
        }
        None if path.join(".git").exists() => {
            if let Some(reason) = unreachable {
                audit.notice(
                    Some(&repo.folder),
                    Status::Warning,
                    format!("not compared with its remote: {reason}"),
                );
            }
            let matched = align(audit, repo, path, stage)?;
            if unreachable.is_none() {
                current = matched;
            }
        }
        None => {
            would_clone = true;
            audit.notice(
                Some(&repo.folder),
                Status::Planned,
                format!("git clone {}", repo.url),
            );
        }
    }

    Ok(Checkout {
        complete: checkout_complete,
        would_clone,
        current,
    })
}
