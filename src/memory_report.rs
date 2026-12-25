use crate::{config::Workspace, git::Repository, log::RunLog, style::shell_quote};
use std::{io::Write, path::Path};

const MEMORY: &str = ":(glob)workspaces/*/memory/**";

#[derive(Default)]
pub(crate) struct MemoryReport {
    saved: usize,
    excluded_save: usize,
    excluded_push: usize,
    pushed: usize,
    retry: usize,
    already_sent: usize,
    diagnostics: Vec<String>,
    details: Vec<String>,
    received: usize,
    blocked_receive: usize,
    computer: std::collections::BTreeMap<&'static str, usize>,
    verbose: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Transfer {
    Saved,
    Received,
    BlockedReceive,
    ExcludedSave,
    ExcludedPush,
    Pushed,
    Retry,
    AlreadySent,
}

impl Transfer {
    fn labels(self) -> (&'static str, &'static str) {
        match self {
            Self::Saved => ("save", "saved"),
            Self::Received => ("receive", "received"),
            Self::BlockedReceive => ("receive", "blocked"),
            Self::ExcludedSave => ("save", "excluded"),
            Self::ExcludedPush => ("push", "excluded"),
            Self::Pushed => ("push", "pushed"),
            Self::Retry => ("push", "push to retry"),
            Self::AlreadySent => ("push", "already on the remote"),
        }
    }

    fn accounts_for_scope(self) -> bool {
        !matches!(self, Self::ExcludedSave | Self::ExcludedPush)
    }
}

impl MemoryReport {
    pub(crate) fn verbose(&mut self, verbose: bool) {
        self.verbose = verbose;
    }

    pub(crate) fn observe(
        &mut self,
        report: &crate::memory_inventory::Observation,
        log: &mut RunLog,
    ) {
        let file = shell_quote(&report.file.to_string_lossy());
        let mut entry = format!(
            "   memory · computer · {} · scope {} · file {file}",
            report.status,
            shell_quote(&report.scope)
        );
        if report.file.as_os_str().is_empty() {
            entry = format!(
                "   memory · computer · {} · scope {}",
                report.status,
                shell_quote(&report.scope)
            );
        }
        if !report.reason.is_empty() {
            entry.push_str(" · ");
            entry.push_str(report.reason);
        }
        log.line(&entry);
        if self.verbose {
            self.details.push(entry);
        }
        if report.file.as_os_str().is_empty() {
            return;
        }
        *self.computer.entry(report.status).or_default() += 1;
    }

    pub(crate) fn diagnostic(&mut self, log: &mut RunLog, action: &str, scope: &str, reason: &str) {
        let line = format!(
            "   memory · {action} · blocked · scope {} · {reason}",
            shell_quote(scope)
        );
        log.line(&line);
        self.diagnostics.push(line);
    }

    pub(crate) fn between(
        &mut self,
        log: &mut RunLog,
        dir: &Path,
        transfer: Transfer,
        refs: &[&str],
        reason: &str,
    ) {
        let git = Repository::new(dir);
        let mut args = vec!["diff", "--name-status", "--no-renames", "-z"];
        args.extend_from_slice(refs);
        args.extend(["--", MEMORY]);
        let Ok(Some(output)) = git.probe(&args) else {
            self.diagnostic(
                log,
                transfer.labels().0,
                "archive",
                "cannot rebuild the files from the Git references",
            );
            return;
        };
        let mut entries = output.split(|&byte| byte == 0);
        while let (Some(change), Some(file)) = (entries.next(), entries.next()) {
            self.record(log, dir, transfer, change.first().copied(), file, reason);
        }
    }

    pub(crate) fn excluded_worktree(
        &mut self,
        log: &mut RunLog,
        dir: &Path,
        workspace: &str,
        repo: Option<&str>,
    ) -> bool {
        let suffix = repo.map_or_else(String::new, |repo| format!("/{repo}"));
        let spec = format!(":(top,literal)workspaces/{workspace}/memory{suffix}");
        let git = Repository::new(dir);
        let Ok(Some(output)) = git.probe(&[
            "status",
            "--porcelain=v1",
            "-z",
            "--no-renames",
            "--untracked-files=all",
            "--",
            &spec,
        ]) else {
            self.diagnostic(
                log,
                "save",
                workspace,
                "cannot read the changed files in the archive",
            );
            return false;
        };
        let mut any = false;
        for entry in output.split(|&byte| byte == 0) {
            let (Some(change), Some(file)) = (entry.get(..2), entry.get(3..)) else {
                continue;
            };
            let code = if change == b"??" || change.contains(&b'A') {
                b'A'
            } else if change.contains(&b'D') {
                b'D'
            } else if change.contains(&b'T') {
                b'T'
            } else {
                b'M'
            };
            any = true;
            self.record(
                log,
                dir,
                Transfer::ExcludedSave,
                Some(code),
                file,
                "memory sync is off",
            );
        }
        any
    }

    fn record(
        &mut self,
        log: &mut RunLog,
        dir: &Path,
        transfer: Transfer,
        code: Option<u8>,
        file: &[u8],
        reason: &str,
    ) {
        let file = String::from_utf8_lossy(file);
        let Some((workspace, remaining)) = file
            .strip_prefix("workspaces/")
            .and_then(|path| path.split_once("/memory/"))
        else {
            return;
        };
        let (scope, file, scope_note) = match remaining.split_once('/') {
            Some((scope, file)) => {
                let note = if transfer.accounts_for_scope() {
                    scope_note(dir, workspace, scope)
                } else {
                    ""
                };
                (format!("{workspace}/{scope}"), file, note)
            }
            None => (workspace.to_owned(), remaining, ""),
        };
        let change = match code {
            Some(b'A') => "added",
            Some(b'D') => "deleted",
            Some(b'T') => "type change",
            _ => "modified",
        };
        let (action, state) = transfer.labels();
        let mut line = format!(
            "   memory · {action} · {state} · scope {} · file {} · {change}",
            shell_quote(&scope),
            shell_quote(file)
        );
        for detail in [reason, scope_note]
            .into_iter()
            .filter(|detail| !detail.is_empty())
        {
            line.push_str(" · ");
            line.push_str(detail);
        }
        log.line(&line);
        if self.verbose {
            println!("{line}");
        }
        *match transfer {
            Transfer::Saved => &mut self.saved,
            Transfer::Received => &mut self.received,
            Transfer::BlockedReceive => &mut self.blocked_receive,
            Transfer::ExcludedSave => &mut self.excluded_save,
            Transfer::ExcludedPush => &mut self.excluded_push,
            Transfer::Pushed => &mut self.pushed,
            Transfer::Retry => &mut self.retry,
            Transfer::AlreadySent => &mut self.already_sent,
        } += 1;
    }

    pub(crate) fn finish(self, log: &mut RunLog) {
        let width = crate::report::terminal_width().unwrap_or(usize::MAX);
        let mut lines = Vec::new();
        let computer = [
            "already linked",
            "copied",
            "to copy",
            "to link",
            "available",
            "conflict",
            "blocked",
            "excluded",
        ]
        .into_iter()
        .filter_map(|status| {
            self.computer
                .get(status)
                .map(|count| format!("{count} {status}"))
        })
        .collect::<Vec<_>>();
        if !computer.is_empty() {
            lines.push(format!("   computer · {}", computer.join(" · ")));
        }
        for (action, counters) in [
            (
                "receive",
                [
                    (self.received, "received"),
                    (self.blocked_receive, "blocked"),
                    (0, ""),
                    (0, ""),
                ],
            ),
            (
                "save",
                [
                    (self.excluded_save, "excluded"),
                    (self.saved, "saved"),
                    (0, ""),
                    (0, ""),
                ],
            ),
            (
                "push",
                [
                    (self.excluded_push, "excluded"),
                    (self.pushed, "pushed"),
                    (self.retry, "push to retry"),
                    (self.already_sent, "already on the remote"),
                ],
            ),
        ] {
            let totals = counters
                .into_iter()
                .filter(|(count, _)| *count != 0)
                .map(|(count, label)| format!("{count} {label}"))
                .collect::<Vec<_>>();
            if !totals.is_empty() {
                lines.push(format!("   {action} · {}", totals.join(" · ")));
            }
        }
        if crate::picker::in_app() {
            if !lines.is_empty() {
                log.line(" Claude memory · inventory");
            }
            for line in lines.iter().chain(&self.diagnostics) {
                log.line(line);
            }
            return;
        }
        let shown = !lines.is_empty();
        if shown {
            let mut out = std::io::stdout().lock();
            let title = " Claude memory · inventory";
            let _ = writeln!(out, "{title}");
            log.line("");
            log.line(title);
            for line in lines {
                for part in crate::report::wrap_words(line.trim_start(), width.saturating_sub(3)) {
                    let _ = writeln!(out, "   {part}");
                }
                log.line(&line);
            }
        }
        for entry in &self.details {
            for line in crate::report::wrap_words(entry.trim_start(), width.saturating_sub(3)) {
                println!("   {line}");
            }
        }
        for diagnostic in &self.diagnostics {
            println!("{diagnostic}");
        }
        if shown || !self.diagnostics.is_empty() {
            if log.enabled() {
                println!("   per-file detail: eng log");
                log.line("   per-file detail: eng log");
            }
            println!();
        }
    }
}

fn scope_note(dir: &Path, workspace: &str, scope: &str) -> &'static str {
    let workspace = dir.join("workspaces").join(workspace);
    if scope == "_workspace" {
        let choice =
            std::fs::read_to_string(workspace.join("workspace-memory.txt")).unwrap_or_default();
        let entries = choice
            .lines()
            .map(|line| line.split('#').next().unwrap_or_default().trim())
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>();
        return if entries == ["off"] {
            "directory memory excluded from local links"
        } else {
            ""
        };
    }
    if Workspace::repositories(&workspace)
        .is_ok_and(|repos| repos.iter().any(|repo| repo.folder == scope))
    {
        ""
    } else {
        "undeclared scope: excluded from local links"
    }
}
