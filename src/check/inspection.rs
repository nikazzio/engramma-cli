use super::{
    CheckAction,
    archive::{self, Part},
    check_memory_directory,
};
use crate::{
    Result,
    activity::Activity,
    cancellation::Cancellation,
    config::{self, Config, WorkspacePaths},
    profile::ComputerProfile,
    programs::{Inventory, List},
    project_destinations::BlockedCheckouts,
    repository_sync,
    style::Style,
    workspace_checks::{self, Audit, Status},
    workspace_environment::SshProbes,
};
use std::path::Path;

pub(super) struct Inspection<'a> {
    pub dir: &'a Path,
    pub config: &'a Config,
    pub profile: &'a ComputerProfile,
    pub paths: &'a WorkspacePaths,
    pub blocked: &'a BlockedCheckouts,
    pub progress: &'a Activity<'a>,
    pub cancel: &'a Cancellation,
    pub refresh: bool,
    pub show_details: bool,
    pub style: &'a Style,
    pub width: usize,
    pub verbose: bool,
}
impl Inspection<'_> {
    pub fn computer(
        &self,
        part: Part<'_>,
        actions: &mut Vec<CheckAction>,
        audits: &mut Vec<Audit>,
    ) -> Result<()> {
        let Self {
            dir,
            config,
            profile,
            progress,
            cancel,
            refresh,
            show_details,
            style,
            width,
            verbose,
            ..
        } = *self;
        let shared = matches!(part, Part::Named(["shared"]));
        let check_computer = shared || matches!(part, Part::Everything);
        if show_details && check_computer {
            crate::report::section("THIS COMPUTER", style, width);
            if shared {
                println!(" shared files");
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
                archive::inspect(
                    dir,
                    config,
                    refresh.then_some(cancel),
                    part,
                    profile.agents.claude_memory,
                    crate::picker::in_app().then_some(actions),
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
                        profile,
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
                        inspection
                            .audit
                            .mark_area(start, crate::workspace_checks::Area::Claude);
                    }
                    crate::removed_links::check(dir, &mut inspection.audit)?;
                    for key in &profile.manifest.unknown {
                        inspection.audit.notice(None, Status::Warning, key);
                    }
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

        Ok(())
    }
    /// Programs of the checked targets. `tools` covers every list.
    pub fn programs(
        &self,
        tools: bool,
        computer: bool,
        names: &[&str],
        audits: &mut Vec<Audit>,
    ) -> Result<()> {
        let inventory = self.progress.during("Programs", |_| -> Result<_> {
            if tools {
                return Inventory::everything(self.dir, self.config, workspace_checks::Mode::Check);
            }
            let mut lists = Vec::new();
            if computer {
                lists.push(List::shared(self.dir));
            }
            for name in names.iter().filter(|name| **name != "shared") {
                let notes = self.dir.join("workspaces").join(name);
                let directory =
                    config::Workspace::directory(&notes, name, self.config, self.paths)?;
                lists.push(List::workspace(self.dir, name, &directory));
            }
            Ok(Inventory::new(
                self.dir,
                lists,
                workspace_checks::Mode::Check,
                computer,
            ))
        })?;
        if self.show_details {
            inventory.print(self.style, self.width, self.verbose);
        }
        if tools || !inventory.audit.items.is_empty() {
            audits.push(inventory.audit);
        }
        Ok(())
    }

    pub fn workspaces(
        &self,
        names: &[&str],
        repo: Option<&str>,
        audits: &mut Vec<Audit>,
    ) -> Result<()> {
        let Self {
            dir,
            config,
            profile,
            paths,
            blocked,
            progress,
            cancel,
            refresh,
            show_details,
            style,
            width,
            ..
        } = *self;

        let mut repos = Vec::new();
        let mut checkouts = Vec::new();
        if refresh {
            for name in names {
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
        for &name in names {
            let mut work =
                config::Workspace::read(&dir.join("workspaces").join(name), name, config, paths)?;
            work.repos.retain(|candidate| {
                repo.is_none_or(|selected| candidate.folder == selected)
                    && candidate.checkout_present(&work.directory)
                    && !blocked.contains_key(&format!("{name}/{}", candidate.folder))
            });
            works.push(work);
        }
        for (work, name) in works.iter().zip(names) {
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
                    cancel,
                )
            })
        } else {
            std::collections::BTreeMap::new()
        };
        let inspector = workspace_checks::Inspector {
            archive: dir,
            config,
            paths,
            agents: &profile.agents,
            probes: &probes,
            mode: workspace_checks::Mode::Check,
            blocked,
        };
        for (&name, work) in names.iter().zip(&works) {
            cancel.check()?;
            let mut audit = progress.workspace(name, |activity| {
                inspector.workspace_with_activity(name, repo, activity)
            })?;
            for entry in &work.repos {
                let owner = format!("{name}/{}", entry.folder);
                let failure = unreachable.get(&owner);
                let target = crate::check_state::Target {
                    archive: dir,
                    name: &owner,
                    path: &work.directory.join(&entry.folder),
                    url: &entry.url,
                };
                cancel.check()?;
                let history = target
                    .key()
                    .map(|key| {
                        let _ = key.record_context(&audit, &entry.folder);
                        if refresh {
                            key.record(failure.is_none()).unwrap_or_else(|_| key.read())
                        } else {
                            key.read()
                        }
                    })
                    .unwrap_or_default();
                if let Some(reason) = failure {
                    audit.notice(
                        Some(&entry.folder),
                        Status::Warning,
                        format!(
                            "not compared with its remote: {reason}. {}",
                            history.summary()
                        ),
                    );
                } else if !refresh && let Some(message) = history.failure() {
                    audit.notice(
                        Some(&entry.folder),
                        Status::Info,
                        format!("{message}. {}", history.summary()),
                    );
                }
                repository_sync::incoming(
                    &mut audit,
                    entry,
                    target.path,
                    refresh && failure.is_none(),
                )?;
            }
            if show_details {
                crate::report::check_workspace(&audit, style, width, true, true);
            }
            audits.push(audit);
        }

        Ok(())
    }
}
