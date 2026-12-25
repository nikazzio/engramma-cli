//! The shared settings: linked files, agent settings, plugins, skills and commands.
use super::{Session, SyncRun, completion::View};
use crate::{
    Result, config,
    git::Repository,
    log::RunLog,
    profile::ComputerProfile,
    project_destinations, session,
    workspace_checks::{Audit, AuditScope, Mode, Status},
};

/// Content of the shared settings in the last commit. A plan covers only this one.
pub(super) fn revision(archive: &std::path::Path) -> Result<Vec<u8>> {
    let mut command = vec!["ls-tree", "HEAD", "--"];
    command.extend(crate::archive::SHARED_PATHS);
    Ok(Repository::new(archive)
        .probe(&command)?
        .unwrap_or_default())
}

impl Session<'_> {
    /// Compares the shared settings with this computer and, in a real sync, applies them.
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
            if interactive {
                // A question needs the line that the animation would use.
                inspect(&|_| {})?
            } else {
                let scan = view
                    .browser
                    .as_ref()
                    .map(crate::picker::ScanBrowser::progress);
                crate::activity::Activity::new(config, style, quiet)
                    .with_scan(scan)
                    .during("Shared settings", inspect)?
            }
        };
        if !cancel.stopped() && project_destinations::agent(&profile.agents, "claude") {
            session_start(&mut inspection.audit, archive, &config.get("session_start"))?;
        }
        run.settings_adopted = inspection.adopted;
        if let Some(preview) = &mut view.preview {
            preview.shared(&inspection.audit);
        } else if !quiet {
            let width = crate::report::width(config);
            let verbose = crate::report::verbose(config, args.verbose);
            crate::report::section("SHARED SETTINGS", style, width);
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

fn session_start(audit: &mut Audit, archive: &std::path::Path, setting: &str) -> Result<()> {
    let start = audit.items.len();
    session::inspect(audit, archive, setting)?;
    let directory = config::directory("ENGRAMMA_CLAUDE_HOME", ".claude");
    if audit.mode == Mode::Apply && setting != "manual" && directory.is_dir() {
        match session::change(setting) {
            Ok(true) => audit.notice(
                None,
                Status::Done,
                format!("session-start hook updated (session_start = {setting})"),
            ),
            Ok(false) => {}
            Err(error) => audit.notice(
                None,
                Status::Problem,
                format!("session-start hook not changed: {}", error.message),
            ),
        }
    }
    audit.mark_area(start, "claude code");
    for item in &mut audit.items[start..] {
        item.section = Some("session start");
    }
    Ok(())
}
