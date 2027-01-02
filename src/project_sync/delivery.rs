//! Archive I/O and delivery diagnostics. The caller owns the archive lock.
use super::{Session, SyncRun, log_operation};
use crate::workspace_checks::Status;
use crate::{
    Result, activity::Activity, archive, archive_sync, config, git::Repository, log::RunLog,
    memory_report::MemoryReport, picker::ScanBrowser, workspace_checks::Audit,
};
use std::time::Instant;

impl Session<'_> {
    pub(super) fn receive(
        &self,
        activity: &Activity<'_>,
        previous: Option<&[u8]>,
        log: &mut RunLog,
        memory: &mut MemoryReport,
        run: &mut SyncRun,
        quiet: bool,
    ) -> Result<bool> {
        let _timer = crate::timing::phase("Archive receive");
        let Self {
            archive,
            args,
            config,
            cancel,
            started,
            ..
        } = *self;
        let git = Repository::new(archive);
        let fetched = if args.dry() && args.local {
            false
        } else if args.dry() {
            // A plan needs the current state of the remote. Files and commits stay as they are.
            crate::picker::phase("Archive · git fetch");
            activity.during("archive", |detail| -> Result<bool> {
                detail("git fetch");
                if !git.has_upstream()? {
                    return Ok(false);
                }
                let fetched = match archive::lock(archive) {
                    Ok(_lock) => git
                        .fetch_archive(config.get("fetch_timeout").parse().unwrap_or(30), cancel)?,
                    Err(_) => false,
                };
                // A plan for commits that this release cannot apply would mislead.
                crate::archive_format::incoming(&git)?;
                Ok(fetched)
            })?
        } else {
            let start = Instant::now();
            let receive = archive_sync::receive(
                archive,
                config,
                log,
                memory,
                activity,
                cancel,
                if quiet {
                    archive_sync::ReceiveMode::Quiet
                } else {
                    archive_sync::ReceiveMode::Shell
                },
            );
            if git.probe(&["rev-parse", "HEAD"])?.as_deref() != previous {
                run.archive_updated = true;
                run.changed.push("Archive updated from the remote".into());
            }
            let outcome = match &receive {
                Ok(true) => "checked",
                Ok(false) => "skipped or unavailable",
                Err(_) if cancel.stopped() => "interrupted",
                Err(_) => "failed",
            };
            log_operation(log, "archive", "receive", started, start, outcome);
            receive?
        };

        Ok(fetched)
    }

    pub(super) fn archive_notes(
        &self,
        run: &mut SyncRun,
        log: &mut RunLog,
        quiet: bool,
        planning: bool,
        global_received: bool,
        verbose: bool,
    ) -> Result<()> {
        let Self {
            archive,
            config,
            style,
            ..
        } = *self;
        let git = Repository::new(archive);
        let width = crate::report::width(config);
        let fetched = run.references_refreshed;
        let mut archive_notes = Vec::new();
        let has_upstream = git.has_upstream()?;
        run.archive_has_upstream = Some(has_upstream);
        if !self.args.syncs_archive() {
            if !quiet {
                println!(
                    "   Repository only · Uses local context. No archive pull, commit or push."
                );
            }
            return Ok(());
        }
        if !has_upstream {
            archive_notes.push(crate::workspace_checks::Notice::no_upstream());
        } else if fetched && git.commit_count("HEAD..@{upstream}")? == 0 {
            archive_notes.push(crate::workspace_checks::Notice::new(
                None,
                Status::Fine,
                "in line with the remote reference",
            ));
        }
        if !quiet {
            crate::report::block(
                "archive",
                &config::short(archive),
                &archive_notes,
                style,
                width,
                verbose,
                !fetched,
            );
        }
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
        // A sync of the shared files links the commands itself.
        if !self.args.shared && installed.canonicalize().as_deref().ok() != Some(&executable) {
            log.line(&format!(
                "   set up this computer: {} setup",
                crate::style::shell_path(&executable)
            ));
            if !quiet || planning {
                println!(
                    "   {} {}",
                    style.dim("set up this computer:"),
                    style.command(&format!("{} setup", crate::style::shell_path(&executable)))
                );
            }
        } else if global_received && !self.args.shared {
            let hint = "shared updates received, to apply them:";
            log.line(&format!("   {hint} eng sync shared"));
            run.shared_waiting = true;
            if !quiet {
                println!(
                    "   {} {}",
                    style.dim(hint),
                    style.command("eng sync shared")
                );
            }
        }

        Ok(())
    }

    pub(super) fn deliver(
        &self,
        selection: archive_sync::Selection<'_>,
        browser: Option<&ScanBrowser>,
        quiet: bool,
        log: &mut RunLog,
        memory: &mut MemoryReport,
        run: &mut SyncRun,
    ) -> Result<Option<Audit>> {
        let _timer = crate::timing::phase("Archive delivery");
        let Self {
            archive,
            args,
            config,
            style,
            cancel,
            started,
            non_interactive,
            ..
        } = *self;
        let git = Repository::new(archive);
        cancel.check()?;
        let scan = browser.map(crate::picker::ScanBrowser::progress);
        if let Some(scan) = &scan {
            scan.phase("Archive · save and send".into());
        }
        let archive_activity =
            crate::activity::Activity::new(config, style, non_interactive).with_scan(scan);
        run.delivery.defer_output = browser.is_some() || quiet;
        run.delivery.structured = quiet;
        let previous = git.probe(&["rev-parse", "HEAD"])?;
        let start = Instant::now();
        let sent = archive_sync::send(
            selection,
            run.references_refreshed,
            log,
            memory,
            &archive_activity,
            cancel,
            &mut run.delivery,
        );
        if git.probe(&["rev-parse", "HEAD"])? != previous {
            run.archive_committed = true;
            run.changed
                .push("Archive context committed on this computer".into());
        }
        if run.delivery.staged {
            run.changed.push("Archive changes staged for commit".into());
        }
        log_operation(
            log,
            "archive",
            "save and send",
            started,
            start,
            if sent.is_ok() {
                "done"
            } else if cancel.stopped() {
                "interrupted"
            } else {
                "failed"
            },
        );
        cancel.check()?;
        if let Err(error) = sent {
            // Report this operation's failures, not unrelated unsaved files.
            let mut item = Audit {
                scope: crate::workspace_checks::AuditScope::Archive,
                mode: crate::workspace_checks::Mode::Apply,
                name: "archive".into(),
                directory: archive.to_owned(),
                items: Vec::new(),
                repos: Vec::new(),
                memory: Vec::new(),
            };
            if args.json() {
                run.archive_findings
                    .push(crate::log::sanitize(&error.message));
            }
            // Each reason alone: sending the commits later solves only its own.
            let reasons = run.delivery.refused.iter().chain(&run.delivery.unsent);
            let reasons = reasons.cloned().collect::<Vec<_>>();
            if reasons.is_empty() {
                item.notice(None, Status::Problem, error.message);
            }
            for reason in reasons {
                item.notice(None, Status::Problem, reason);
            }
            if !quiet
                && let Ok(ahead) = git.commit_count("@{upstream}..HEAD")
                && ahead > 0
            {
                item.notice(
                    None,
                    Status::Planned,
                    format!("{} to send", crate::report::plural(ahead, "commit")),
                );
            }
            if args.json() || args.screen() || args.brief {
                crate::report::log_audit(&item, log);
            } else {
                crate::report::audit(&item, style, log, args.verbose);
            }
            return Ok(Some(item));
        } else {
            log.line(&format!(
                " archive save and send complete  {}",
                config::short(archive)
            ));
        }

        Ok(None)
    }
}
