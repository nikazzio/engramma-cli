//! A completed check. All presentations count the same findings.
use crate::{
    log::RunLog,
    memory_report::MemoryReport,
    report::{self, plural},
    style::Style,
    workspace_checks::{Audit, AuditScope, Status},
};
use serde_json::json;
use std::time::Duration;

pub(super) struct Outcome<'a> {
    pub audits: Vec<Audit>,
    pub elapsed: Duration,
    pub style: &'a Style,
    pub verbose: bool,
    pub width: usize,
}

impl Outcome<'_> {
    fn problems(&self) -> usize {
        self.audits
            .iter()
            .flat_map(|audit| &audit.items)
            .filter(|notice| notice.status == Status::Problem)
            .count()
    }

    pub fn failed(&self) -> bool {
        self.problems() > 0
    }

    pub fn scope(&self, computer: bool, target: Option<(&str, &str)>) -> String {
        let repositories: usize = self.audits.iter().map(|audit| audit.repos.len()).sum();
        let workspaces = self
            .audits
            .iter()
            .filter(|audit| audit.scope == AuditScope::Workspace)
            .count();
        let computer = if computer { "this computer · " } else { "" };
        let repository_label = if repositories == 1 {
            "repository"
        } else {
            "repositories"
        };
        if let Some((workspace, repo)) = target {
            format!("{workspace}/{repo}")
        } else {
            format!(
                "{computer}{} · {repositories} {repository_label}",
                plural(workspaces, "workspace")
            )
        }
    }

    pub fn record(&self, log: &mut RunLog, json: bool) {
        if json {
            log.line("Engramma · check");
        }
        for audit in &self.audits {
            if audit.scope == AuditScope::Destinations {
                log.line(&audit.name);
                for item in &audit.items {
                    log.line(&format!("   problem · {}", item.message));
                }
            } else {
                report::log_audit(audit, log);
            }
        }
    }

    pub fn json(&self) {
        let mut results = Vec::new();
        let mut repos = Vec::new();
        for audit in &self.audits {
            // Destination conflicts precede any workspace inspection and have no checkout path.
            if audit.scope == AuditScope::Destinations {
                results.extend(audit.items.iter().map(|item| {
                    json!({
                        "section": audit.name, "detail": null, "repo": null,
                        "status": item.status.as_str(), "message": item.message, "suggestion": null
                    })
                }));
            } else {
                results.extend(report::results(std::slice::from_ref(audit), self.style));
            }
            repos.extend(audit.repos.iter().map(|notice| {
                json!({
                    "section": audit.name, "repo": notice.repo, "status": notice.status.as_str(),
                    "message": self.style.message(&notice.message)
                })
            }));
        }
        let problems = self.problems();
        println!(
            "{:#}",
            json!({
                "format": "engramma.check", "version": 1, "ok": problems == 0,
                "exit_status": u8::from(problems > 0), "problems": problems,
                "results": results, "repos": repos,
            })
        );
        report::json_problems(&self.audits, self.style, self.verbose, self.width);
    }

    pub fn summary(&self, log: &mut RunLog, verbose: bool) {
        report::summary_outcome(
            &self.audits,
            self.style,
            log,
            false,
            self.failed(),
            Some(self.elapsed),
            verbose,
            self.width,
        );
    }

    pub fn memory(&self, log: &mut RunLog, verbose: bool) {
        let mut memory = MemoryReport::default();
        memory.verbose(verbose);
        for observation in self.audits.iter().flat_map(|audit| &audit.memory) {
            memory.observe(observation, log);
        }
        if verbose {
            memory.finish(log);
        }
    }

    pub fn print(&self, scope: &str, missing: &[&str], log: &mut RunLog) {
        let style = self.style;
        if !self.verbose {
            println!(" Checked {scope}");
            self.summary(log, false);
        }
        if !missing.is_empty() {
            println!(
                "\n {} {}",
                style.info(),
                style.title("not yet on this computer")
            );
            for name in missing {
                println!(
                    "     {}  {} {}",
                    style.repo(name),
                    style.arrow(),
                    style.command(&format!("eng sync {name}"))
                );
            }
        }
        report::summary_details(&self.audits, style, self.verbose, self.width, log);
        self.memory(log, self.verbose);
        if self.verbose {
            self.summary(log, true);
        } else if let Some(notice) = self
            .audits
            .iter()
            .flat_map(|audit| &audit.items)
            .find(|notice| notice.missing_upstream())
        {
            println!(" {}", notice.message);
        }
    }
}
