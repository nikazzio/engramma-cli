//! The shared files: linked files, agent settings, plugins, skills and commands.
use super::{Session, SyncRun, completion::View};
use crate::{
    Result,
    log::RunLog,
    profile::ComputerProfile,
    project_destinations, session,
    workspace_checks::{Audit, AuditScope, Mode},
};

impl Session<'_> {
    /// Compares the shared files with this computer and, in a real sync, applies them.
    pub(super) fn shared(
        &self,
        profile: &ComputerProfile,
        view: &mut View<'_>,
        log: &mut RunLog,
        run: &mut SyncRun,
        quiet: bool,
    ) -> Result<Audit> {
        let Self {
            archive,
            args,
            config,
            style,
            non_interactive,
            cancel,
            ..
        } = *self;
        let mode = if args.dry() { Mode::Dry } else { Mode::Apply };
        let interactive = !quiet && !args.screen() && !non_interactive && !args.yes;
        let mut inspection = {
            // The screen, the plan and JSON present the findings themselves.
            let _silence = (quiet || args.screen())
                .then(crate::output::Silence::everything)
                .transpose()?;
            let inspect = |detail: &dyn Fn(&str)| {
                crate::workstation::inspect(archive, config, profile, mode, interactive, detail)
            };
            let activity = crate::activity::Activity::new(config, style, quiet);
            if interactive && !args.brief {
                inspect(&|_| {})?
            } else if args.brief && (interactive && !args.dry() || !activity.enabled()) {
                // A live region would erase questions about conflicts or plugin installs.
                let label = if args.dry() {
                    "Checking shared files"
                } else {
                    "Applying shared files"
                };
                stages(&style.cyan(label), inspect)?
            } else {
                let scan = view
                    .browser
                    .as_ref()
                    .map(crate::picker::ScanBrowser::progress);
                activity.with_scan(scan).during("Shared files", inspect)?
            }
        };
        if !cancel.stopped() && project_destinations::agent(&profile.agents, "claude") {
            let start = inspection.audit.items.len();
            session::inspect(&mut inspection.audit, archive, &config.get("session_start"))?;
            inspection
                .audit
                .mark_area(start, crate::workspace_checks::Area::Claude);
        }
        run.settings_adopted = inspection.adopted;
        if let Some(preview) = &mut view.preview {
            preview.shared(&inspection.audit);
        } else if !quiet {
            let width = crate::report::width(config);
            let verbose = crate::report::verbose(config, args.verbose);
            crate::report::section("SHARED FILES", style, width);
            // The sync has already reported the archive.
            let known = Audit {
                scope: AuditScope::Archive,
                mode,
                name: "engramma".into(),
                directory: archive.to_owned(),
                items: Vec::new(),
                repos: Vec::new(),
                memory: Vec::new(),
            };
            inspection.display(&known, style, width, verbose, true);
        }
        let audit = inspection.audit;
        crate::report::log_audit(&audit, log);
        run.record_changes(&audit);
        run.shared = crate::report::results(std::slice::from_ref(&audit), style);
        Ok(audit)
    }
}

/// Show slow steps even when a subprocess sends no progress of its own.
fn stages<T>(label: &str, inspect: impl FnOnce(&dyn Fn(&str)) -> T) -> T {
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };
    println!("\n {label}");
    std::thread::scope(|scope| {
        let (send, receive) = mpsc::channel::<String>();
        scope.spawn(move || {
            let mut phase = String::new();
            let mut start = Instant::now();
            loop {
                match receive.recv_timeout(Duration::from_secs(5)) {
                    Ok(next) => {
                        phase = next;
                        start = Instant::now();
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        crate::terminal_prompt::when_idle(|| {
                            println!(
                                "     Still working · {phase} · {}s",
                                start.elapsed().as_secs()
                            )
                        });
                    }
                }
            }
        });
        inspect(&move |phase| {
            println!("   {phase}");
            let _ = send.send(phase.to_owned());
        })
    })
}
