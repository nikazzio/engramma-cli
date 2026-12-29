//! Everything after the work: the plan to approve, the results and the summary.
//! The coordinator has already released the archive lock.
use super::{
    Plan, SelectionOutcome, Session, SyncRun,
    arguments::{Arguments, Output, Phase},
    preview::{self, Preview},
};
use crate::{
    Error, Result,
    archive_overview::Overview,
    checkout::Blocked,
    config::{self, Config},
    log::RunLog,
    memory_report::MemoryReport,
    picker::ScanBrowser,
    style::Style,
    workspace_checks::{Audit, AuditScope, Status},
};
use std::{collections::BTreeMap, path::Path, time::Duration};

pub(super) const EVERYTHING: &str = "everything on this computer";
pub(super) const SHARED: &str = "the shared files";

/// Names the target of the run on the screen and in the plan.
pub(super) struct Heading {
    title: &'static str,
    target: Option<String>,
    scope: String,
}

impl Heading {
    pub(super) fn new(args: &Arguments<'_>, workspaces: usize, repositories: usize) -> Self {
        let target = match (args.names.as_slice(), args.repo) {
            ([workspace], Some(repo)) => Some(format!("{workspace}/{repo}")),
            ([workspace], None) => Some((*workspace).into()),
            _ => args.only_shared.then(|| SHARED.into()),
        };
        let details = if args.repo.is_some() {
            "checkout and local context".into()
        } else if args.only_shared {
            "files, agents, plugins and programs".into()
        } else {
            preview::scope(workspaces, repositories)
        };
        let confirming = matches!(args.phase, Phase::Confirm { .. });
        let scope = match target.as_deref().or(confirming.then_some(EVERYTHING)) {
            Some(target) => format!("{target} · {details}"),
            None => details,
        };
        Self {
            title: preview::title(args.dry()),
            target,
            scope,
        }
    }

    fn target(&self) -> &str {
        self.target.as_deref().unwrap_or(EVERYTHING)
    }
}

/// The screen of the run and the rows collected for it.
pub(super) struct View<'a> {
    heading: &'a Heading,
    style: &'a Style,
    animate: bool,
    tree: Option<crate::picker::board::Tree>,
    pub(super) browser: Option<ScanBrowser>,
    pub(super) preview: Option<Preview>,
}

impl<'a> View<'a> {
    pub(super) fn open(
        heading: &'a Heading,
        args: &Arguments<'_>,
        style: &'a Style,
        animate: bool,
        verbose: bool,
    ) -> Result<Self> {
        let collects = args.screen() || planning(args) || args.brief;
        let mut view = Self {
            heading,
            style,
            animate,
            tree: args.tree.cloned(),
            browser: None,
            preview: None,
        };
        if args.screen() {
            view.reopen()?;
        }
        view.preview = collects.then(|| Preview::new(args, verbose));
        Ok(view)
    }

    /// A question in the shell closes the screen for a while.
    pub(super) fn reopen(&mut self) -> Result<()> {
        let Heading { title, scope, .. } = self.heading;
        self.browser = Some(ScanBrowser::with_tree(
            title,
            scope.clone(),
            self.style,
            self.animate,
            self.tree.clone(),
        )?);
        Ok(())
    }
}

/// A plan in the shell has its own output: the same steps that the app shows.
pub(super) fn planning(args: &Arguments<'_>) -> bool {
    args.dry() && args.output == Output::Text
}

pub(super) struct Completion<'a> {
    pub(super) session: &'a Session<'a>,
    pub(super) view: View<'a>,
    pub(super) plan: Plan,
    pub(super) blocked: &'a BTreeMap<String, Blocked>,
    pub(super) claude_memory: bool,
    pub(super) summaries: Vec<Audit>,
    pub(super) failures: bool,
    pub(super) retry_stamp: Option<String>,
    pub(super) slow_after: i64,
    pub(super) elapsed: Duration,
}

impl Completion<'_> {
    pub(super) fn finish(
        mut self,
        log: &mut RunLog,
        memory: &mut MemoryReport,
        run: &mut SyncRun,
    ) -> Result<()> {
        if self.session.args.json() {
            return self.json(log, run);
        }
        let (screen, mut results) = self.present(log, memory, run);
        self.summary(log, memory, run);
        screen?;
        if let Some(results) = &mut results {
            self.details(results, log)?;
        }
        self.result()
    }

    fn result(&self) -> Result<()> {
        if self.failures {
            Err(Error::fail(""))
        } else {
            Ok(())
        }
    }

    fn json(&mut self, log: &mut RunLog, run: &SyncRun) -> Result<()> {
        let args = self.session.args;
        log.line(&format!(
            " Sync elapsed · {:.3}s",
            self.elapsed.as_secs_f64()
        ));
        log.line(&format!(
            "Engramma · sync · result {}",
            u8::from(self.failures)
        ));
        if args.dry() {
            let waiting = args.phase == Phase::Plan;
            self.failures |= waiting;
            run.write_preview(log, self.session.directory, waiting, self.failures);
        }
        self.result()
    }

    /// Shows the plan or the results. An error of the screen waits for the summary.
    fn present(
        &mut self,
        log: &mut RunLog,
        memory: &mut MemoryReport,
        run: &mut SyncRun,
    ) -> (Result<()>, Option<Preview>) {
        let Session {
            archive,
            args,
            config,
            style,
            ..
        } = *self.session;
        let mut screen = Ok(());
        if !args.dry() && (args.screen() || args.brief) {
            if args.syncs_archive() {
                self.add_archive_row(run);
            }
            if args.screen() && self.view.browser.is_none() {
                screen = self.view.reopen();
            }
        }
        let Some(mut preview) = self.view.preview.take() else {
            return (screen, None);
        };
        let brief = args.brief && !args.dry();
        let overview = preview.overview();
        if planning(args) || matches!(args.phase, Phase::Confirm { .. }) {
            screen = self.decide(&preview, run);
        } else if let Some(browser) = self.view.browser.take() {
            screen = show_results(
                Some(browser),
                args.tree,
                &mut preview,
                &self.view.heading.scope,
                (!args.dry()).then_some(&*log),
                self.retry_stamp.as_deref(),
                (archive, config, style),
            )
            .map(|line| run.selection = SelectionOutcome::Applied(line));
        }
        if brief {
            let width = crate::report::width(config);
            println!("\n {}", style.title(self.view.heading.title));
            print_brief(&preview.results(style), style, width);
        } else if !crate::picker::in_app() && !planning(args) {
            println!(" {}  {overview}", style.title(self.view.heading.title));
            for message in &run.delivery.messages {
                println!("{message}");
            }
        }
        let verbose = crate::report::verbose(config, args.verbose);
        let width = crate::report::width(config);
        for audit in &self.summaries {
            // The coordinator has already reported the shared files, the programs and the branches.
            if matches!(
                audit.scope,
                AuditScope::Computer | AuditScope::Programs | AuditScope::Branches
            ) {
                continue;
            }
            if args.dry() && !self.claude_memory {
                memory.excluded_worktree(log, archive, &audit.name, args.repo);
            }
            self.failures |=
                crate::report::sync_audit(audit, style, log, width, verbose, args.repo, false);
        }
        (screen, brief.then_some(preview))
    }

    /// The same screen that the app opens after a sync, for who asks for it.
    fn details(&self, preview: &mut Preview, log: &RunLog) -> Result<()> {
        let Session {
            archive,
            args,
            config,
            style,
            ..
        } = *self.session;
        if !preview.results(style).notable && !self.failures {
            return Ok(());
        }
        // Without a question before, nobody may be there to answer one now.
        if args.approved.is_none() {
            println!("   {}", style.dim("Every detail: eng log, or eng sync -v"));
            return Ok(());
        }
        let prompt = format!(
            "{} details · {} close",
            style.command("[d]"),
            style.command("[Enter]")
        );
        // The sync is over: Ctrl+C only closes the question.
        if !crate::terminal_prompt::read(&prompt).is_ok_and(|answer| answer == "d") {
            return Ok(());
        }
        if args.only_shared && self.retry_stamp.is_none() {
            let report = preview.report(&self.view.heading.scope, false, None, style);
            Preview::print_details(&report, style, crate::report::width(config), true);
            return Ok(());
        }
        show_results(
            None,
            None,
            preview,
            &self.view.heading.scope,
            Some(log),
            self.retry_stamp.as_deref(),
            (archive, config, style),
        )
        .map(|_| ())
    }

    fn add_archive_row(&mut self, run: &SyncRun) {
        if let Some(preview) = &mut self.view.preview {
            preview.archive(
                run.delivery.push_started,
                run.delivery.push_confirmed,
                &run.delivery.messages,
                self.summaries
                    .iter()
                    .find(|audit| audit.scope == AuditScope::Archive),
            );
            let delivered = preview::Delivered {
                received: run.archive_updated,
                saved: run.archive_committed,
                sent: run.delivery.push_confirmed,
                failed: run.delivery.push_started && !run.delivery.push_confirmed,
                shared_waiting: run.shared_waiting,
            };
            preview.outcome(
                delivered,
                &run.archive_findings,
                run.delivery.unsent.as_ref(),
            );
        }
    }

    /// Shows the plan and records the answer.
    fn decide(&mut self, preview: &Preview, run: &mut SyncRun) -> Result<()> {
        let Session {
            archive,
            args,
            config,
            style,
            directory,
            ..
        } = *self.session;
        let repo_only = !args.syncs_archive();
        let state = if repo_only {
            Overview::default()
        } else {
            Overview::load(archive, self.claude_memory)?
        };
        let jobs = &self.plan.jobs;
        let mut files = args
            .shared
            .then_some("shared")
            .into_iter()
            .chain(jobs.iter().map(|job| job.name.as_str()))
            .flat_map(|area| state.area_files(area))
            .map(|file| {
                (
                    file.change.tone(),
                    file.change.mark(),
                    crate::log::sanitize(&file.path),
                )
            })
            .collect::<Vec<_>>();
        if run.settings_adopted {
            files.push((
                Style::cyan,
                style.preview(),
                "settings changed on this computer".into(),
            ));
        }
        let absent = if args.shared && !args.only_shared {
            crate::archive::workspaces(archive)?
                .into_iter()
                .filter(|name| !jobs.iter().any(|job| job.name == *name))
                .collect()
        } else {
            Vec::new()
        };
        let git = crate::git::Repository::new(archive);
        let target = preview::Target {
            archive,
            absent,
            name: self.view.heading.target(),
            files,
            overview: &state,
            notes: run
                .archive_findings
                .iter()
                .cloned()
                .chain(directory.map(|directory| {
                    format!(
                        "remember {} for this workspace in {}",
                        config::short(directory),
                        config::short(&config::root().join("paths"))
                    )
                }))
                .collect(),
            local: args.local,
            refreshed: run.references_refreshed,
            blocked: (jobs.is_empty() && !args.shared)
                || (args.repo.is_some() && !self.blocked.is_empty()),
            repair: self
                .blocked
                .iter()
                .find(|(_, checkout)| checkout.repairable())
                .map(|(name, _)| name.as_str()),
            changed: matches!(args.phase, Phase::Confirm { updated: true }),
            merging: !repo_only && git.root()?.is_some() && crate::archive_sync::merging(&git)?,
        };
        let scope = &self.view.heading.scope;
        let mut screen = None;
        let decision = if let Some(browser) = self.view.browser.take() {
            preview.confirm(browser, scope, &target, style)?
        } else {
            let width = crate::report::width(config);
            if args.brief {
                println!("\n {}", style.title("Sync plan"));
                println!(" {}\n", style.dim(scope));
                print_brief(&preview.plan(&target, style), style, width);
                if args.phase == Phase::Preview {
                    println!("   {}", style.dim("Every step: add -v, or --browse\n"));
                }
                screen = Some(Box::new(super::PlanScreen {
                    report: preview.steps(scope, &target, style, true),
                    repair: target.repair.map(str::to_owned),
                    blocked: target.blocked,
                }));
            } else {
                preview.print(scope, &target, style, width);
            }
            if args.phase == Phase::Plan && (!target.blocked || screen.is_some()) {
                preview::Decision::Apply
            } else {
                preview::Decision::Cancel
            }
        };
        match (decision, target.repair) {
            (preview::Decision::Apply, _) => {
                run.selection = SelectionOutcome::Confirmed(std::mem::take(&mut self.plan), screen);
            }
            (preview::Decision::Repair, Some(name)) => {
                run.selection = SelectionOutcome::Repair(name.to_owned());
            }
            _ => {}
        }
        Ok(())
    }

    fn terminal_outcome(&self, run: &SyncRun) -> Option<String> {
        let args = self.session.args;
        if args.phase == Phase::Plan && !self.failures && args.brief {
            return Some("Awaiting confirmation".into());
        }
        if !args.only_shared || args.dry() || !args.brief {
            return None;
        }
        let items = || self.summaries.iter().flat_map(|audit| &audit.items);
        let changes = self
            .summaries
            .iter()
            .filter(|audit| matches!(audit.scope, AuditScope::Computer | AuditScope::Programs))
            .flat_map(|audit| &audit.items)
            .filter(|item| item.status == Status::Done)
            .count();
        let mut outcome = if changes > 0 {
            format!("Applied {}", crate::report::plural(changes, "change"))
        } else if run.archive_updated || run.archive_committed || run.delivery.push_confirmed {
            "Archive updated".into()
        } else if self.failures
            || items().any(|i| {
                matches!(
                    i.status,
                    Status::Warning | Status::Local | Status::Planned | Status::Skipped
                )
            })
        {
            return None;
        } else {
            "Already up to date".into()
        };
        if self.failures {
            let problems = items()
                .filter(|item| item.status == Status::Problem)
                .count()
                .max(1);
            outcome.push_str(&format!(
                " · {} to solve",
                crate::report::plural(problems, "problem")
            ));
        } else if items().any(|item| matches!(item.status, Status::Warning | Status::Local)) {
            outcome.push_str(" · with warnings");
        }
        Some(outcome)
    }

    fn summary(&self, log: &mut RunLog, memory: &mut MemoryReport, run: &SyncRun) {
        let Session {
            args,
            config,
            style,
            ..
        } = *self.session;
        let verbose = crate::report::verbose(config, args.verbose);
        let width = crate::report::width(config);
        log.line(&format!(
            " Sync elapsed · {:.3}s",
            self.elapsed.as_secs_f64()
        ));
        if !args.screen() && !planning(args) {
            // The log keeps the complete summary.
            let _silence = args
                .brief
                .then(crate::output::Silence::everything)
                .and_then(std::result::Result::ok);
            crate::report::summary_details(&self.summaries, style, verbose, width, log);
        }
        if verbose && !args.screen() && !run.failed_repos.is_empty() {
            println!(
                " {}  {}",
                style.title("failed repos"),
                run.failed_repos.join(", ")
            );
        }
        if !crate::picker::in_app() && !run.slow.is_empty() {
            println!(
                " {}  over {}s  {}",
                style.title("slow repos"),
                self.slow_after,
                run.slow.join(" · ")
            );
        }
        std::mem::take(memory).finish(log);
        crate::report::display_outcome(
            &self.summaries,
            style,
            log,
            args.dry(),
            self.failures,
            Some(self.elapsed),
            verbose && !args.screen(),
            width,
            self.terminal_outcome(run),
        );
    }
}

fn print_brief(brief: &preview::Brief, style: &Style, width: usize) {
    for (tone, line) in brief.lines(width.saturating_sub(3)) {
        println!("   {}", tone(style, &line));
    }
    println!();
}

/// Keeps the results open after a retry.
fn show_results(
    mut browser: Option<crate::picker::ScanBrowser>,
    tree: Option<&crate::picker::board::Tree>,
    preview: &mut preview::Preview,
    scope: &str,
    log: Option<&RunLog>,
    mut retry: Option<&str>,
    (archive, config, style): (&Path, &Config, &Style),
) -> Result<crate::picker::Line> {
    let mut notice = None;
    let mut cursor = 0;
    let mut updated = tree.cloned();
    loop {
        if let Some(tree) = updated.as_mut()
            && !preview.is_preview()
        {
            crate::app::refresh_tree(tree, archive, config, style, &preview.affected());
            if let Some(browser) = browser.as_mut() {
                browser.set_tree(tree);
            }
        }
        let tree = updated.as_ref();
        let mut report = preview.report(scope, retry.is_some(), notice.take(), style);
        report.findings.extend(
            log.and_then(RunLog::path)
                .and_then(|path| crate::log::finding(path, style)),
        );
        let choice = match (browser.take(), tree) {
            (Some(browser), _) => browser.findings(&report, &mut cursor, style)?,
            (None, Some(tree)) => {
                crate::picker::findings::reopen(&report, &mut cursor, style, tree)?
            }
            (None, None) => crate::picker::findings::open(&report, &mut cursor, style)?,
        };
        let (Some(preview::Choice::Retry), Some(log), Some(stamp)) = (choice, log, retry) else {
            return Ok(report.summary);
        };
        if !crate::log::confirm_retry(log.id().unwrap_or("this run"), style)? {
            continue;
        }
        let screen = crate::picker::ScanBrowser::with_tree(
            "Send commits",
            "Archive".into(),
            style,
            true,
            tree.cloned(),
        )?;
        let result = crate::save::retry_recorded_push(archive, config, style, stamp);
        drop(screen);
        if result.is_ok() {
            log.clear_retry();
            preview.sent();
            retry = None;
        }
        notice = Some(crate::log::retry_result(result, style)?);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_names_the_target_that_was_chosen() {
        let heading = |words: &[&str], phase| {
            let mut args =
                Arguments::parse(words).unwrap_or_else(|error| panic!("{}", error.message));
            args.phase = phase;
            let heading = Heading::new(&args, 1, 2);
            (heading.target().to_owned(), heading.scope)
        };
        let all = heading(&[], Phase::Apply);
        assert_eq!(all.0, EVERYTHING);
        assert!(!all.1.contains(EVERYTHING));
        // The question says how much it covers, also without a name.
        let confirming = heading(&[], Phase::Confirm { updated: false });
        assert!(confirming.1.starts_with(EVERYTHING));
        assert_eq!(heading(&["shared"], Phase::Apply).0, SHARED);
        assert_eq!(heading(&["demo"], Phase::Apply).0, "demo");
        let repo = heading(&["demo", "--repo", "alpha"], Phase::Apply);
        assert_eq!(repo.0, "demo/alpha");
        assert!(repo.1.starts_with("demo/alpha · "));
    }
}
