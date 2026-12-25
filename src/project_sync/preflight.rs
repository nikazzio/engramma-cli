//! Resolve destinations and remote state only after revalidating the approved scope.
use super::{Session, SyncRun, Work, remember};
use crate::{
    Error, Result,
    activity::Activity,
    config,
    git::Repository,
    log::RunLog,
    profile::ComputerProfile,
    project_destinations::{self, BlockedCheckouts},
    workspace_environment::SshProbes,
};
use std::collections::BTreeMap;

impl SyncRun {
    pub(super) fn record_selection(&mut self, jobs: &[Work]) {
        self.repositories = jobs
            .iter()
            .flat_map(|job| {
                job.repos
                    .iter()
                    .map(|repo| format!("{}/{}", job.name, repo.folder))
            })
            .collect();
    }
}

impl Session<'_> {
    pub(super) fn load_profile(
        &self,
        previous: Option<&[u8]>,
        log: &mut RunLog,
        run: &mut SyncRun,
        quiet: bool,
    ) -> Result<(ComputerProfile, bool)> {
        let Self {
            archive,
            args,
            config,
            style,
            cancel,
            ..
        } = *self;
        let git = Repository::new(archive);
        let global_received = if let Some(previous) = previous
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
            crate::removed_links::report_to(archive, !args.dry(), false, |line| {
                log.line(line);
                run.archive_findings.push(crate::log::sanitize(line));
            })?;
        } else {
            crate::removed_links::report(archive, !args.dry(), false)?;
        }
        cancel.check()?;
        let profile = ComputerProfile::load(archive, config, style)?;
        if quiet {
            log.line(if args.dry() {
                "Engramma · sync · --dry-run plan"
            } else {
                "Engramma · sync"
            });
        } else {
            crate::report::header(
                log,
                "sync",
                if args.dry() {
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

        Ok((profile, global_received))
    }

    pub(super) fn destinations(
        &self,
        names: &[&str],
        profile: &ComputerProfile,
        activity: &Activity<'_>,
        log: &mut RunLog,
        quiet: bool,
    ) -> Result<BlockedCheckouts> {
        let Self {
            archive,
            args,
            config,
            style,
            cancel,
            paths,
            directory,
            ..
        } = *self;
        let verbose = crate::report::verbose(config, args.verbose);
        let width = crate::report::width(config);
        let validation = activity.during("destinations", |detail| {
            detail("Checking for conflicting paths");
            project_destinations::validate_selected(
                archive,
                names,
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
            && !args.dry()
            && let Some((name, checkout)) = blocked.first_key_value()
            && let Some((workspace, repo)) = name.split_once('/')
        {
            return Err(Error::fail(format!(
                "{name}: {}\n  next step: {}",
                checkout.message(),
                checkout.suggestion(workspace, repo)
            )));
        }
        if !names.is_empty() && blocked.is_empty() {
            log.line(&format!("\n {} destinations   ok", style.ok_icon()));
            if !quiet {
                crate::report::block("destinations", "", &[], style, width, verbose, false);
            }
        }
        cancel.check()?;
        if let Some(directory) = directory {
            let path = config::short(directory);
            let config_path = config::short(&config::root().join("paths"));
            if args.dry() {
                if !quiet {
                    println!(" save {path} in {config_path}");
                }
            } else {
                remember(args.names[0], directory)
                    .map_err(|_| Error::fail(format!("cannot save {path} in {config_path}")))?;
            }
        }

        Ok(blocked)
    }

    pub(super) fn remotes(
        &self,
        jobs: &[Work],
        blocked: &BlockedCheckouts,
        threads: usize,
        activity: &Activity<'_>,
    ) -> (SshProbes, BTreeMap<String, String>) {
        let Self { args, cancel, .. } = *self;
        let probes = if args.dry() && args.local {
            SshProbes::default()
        } else {
            activity.during("SSH", |_| {
                SshProbes::run(jobs.iter().flat_map(|job| &job.repos))
            })
        };
        let unreachable = if args.dry() && !args.local {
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

        (probes, unreachable)
    }
}
