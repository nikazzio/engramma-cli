use super::SyncRun;
use crate::{
    Result,
    log::RunLog,
    workspace_checks::{Audit, Status},
};
use std::path::Path;
impl SyncRun {
    pub(super) fn record_changes(&mut self, audit: &Audit) {
        for notice in &audit.items {
            if notice.status == Status::Done && !notice.message.starts_with("cloned ·") {
                let scope = notice.repo.as_ref().map_or_else(
                    || audit.name.clone(),
                    |repo| format!("{}/{repo}", audit.name),
                );
                let change = format!("{scope}: {}", notice.message);
                // Two lists can name the same program.
                if !self.changed.contains(&change) {
                    self.changed.push(change);
                }
            }
        }
    }

    pub(super) fn write_preview(
        &self,
        log: &RunLog,
        directory: Option<&Path>,
        waiting: bool,
        failures: bool,
    ) {
        println!(
            "{:#}",
            serde_json::json!({
                "format": "engramma.sync-preview",
                "version": 1,
                "ok": !failures,
                "exit_status": u8::from(failures),
                "applied": false,
                "next_step": waiting.then_some("Nothing changed. Repeat with --yes to apply this plan."),
                "reference_state": if self.references_refreshed { "refreshed" } else { "local" },
                "archive_has_upstream": self.archive_has_upstream,
                "workspace_path_override": directory,
                "log_id": log.id(),
                "shared": self.shared,
                "workspaces": self.json_workspaces,
                "programs": self.programs,
            })
        );
    }
    /// Identifies the commits of a failed push, to send the same ones later.
    pub(super) fn retry_stamp(&self) -> Option<&str> {
        let delivery = &self.delivery;
        delivery
            .retry_stamp
            .as_deref()
            .filter(|_| delivery.push_failed && !delivery.push_verified)
    }

    pub(super) fn record_outcome(&self, log: &mut RunLog, failed: bool, retry_stamp: Option<&str>) {
        log.line(&format!(
            "Run outcome · {}",
            if !failed {
                "Completed"
            } else if self.changed.is_empty() {
                "Failed"
            } else {
                "Partially completed"
            }
        ));
        if self.archive_committed {
            log.line("Run summary · Archive commit saved on this computer.");
        }
        if self.delivery.push_failed {
            log.line("Run summary · Archive push failed.");
        } else if self.delivery.push_verified {
            log.line("Run summary · Archive push confirmed.");
        }
        if let Some(stamp) = retry_stamp {
            log.record_retry(stamp);
        }
    }

    pub(super) fn write_json(&self, outcome: &Result<()>, log: &RunLog) {
        let push = if self.delivery.push_verified {
            "confirmed"
        } else if self.delivery.push_failed {
            "failed"
        } else if self.delivery.push_started {
            "unconfirmed"
        } else {
            "not_started"
        };
        let error = outcome.as_ref().err();
        let remaining = self
            .repositories
            .iter()
            .filter(|repo| !self.completed.contains(*repo))
            .collect::<Vec<_>>();
        let processed = self
            .repositories
            .iter()
            .filter(|repo| self.completed.contains(*repo))
            .collect::<Vec<_>>();
        println!(
            "{:#}",
            serde_json::json!({
                "format": "engramma.sync",
                "version": 1,
                "ok": outcome.is_ok(),
                "exit_status": error.map_or(0, |error| error.code),
                "interrupted": error.is_some_and(crate::Error::interrupted),
                "error": error.filter(|error| !error.message.is_empty())
                    .map(|error| crate::log::sanitize(&error.message)),
                "log": log.path(),
                "log_id": log.id(),
                "shared": self.shared,
                "workspaces": self.json_workspaces,
                "programs": self.programs,
                "processed_repositories": processed,
                "remaining_repositories": remaining,
                "changes": self.changed.iter().map(|line| crate::log::sanitize(line)).collect::<Vec<_>>(),
                "archive": {
                    "references_refreshed": self.references_refreshed,
                    "updated": self.archive_updated,
                    "commit_created": self.archive_committed,
                    "changes_staged": self.delivery.staged,
                    "has_upstream": self.archive_has_upstream,
                    "push": push,
                    "findings": self.archive_findings,
                },
            })
        );
    }

    /// What an interrupted sync did and what is left.
    pub(super) fn interrupted(&self, log: &mut RunLog) -> Vec<String> {
        let mut lines = vec![crate::cancellation::SYNC_INTERRUPTED.to_owned()];
        for (label, items) in [
            (
                "Changed",
                self.changed.iter().map(String::as_str).collect::<Vec<_>>(),
            ),
            (
                "Verify before retrying",
                self.verify.iter().map(String::as_str).collect(),
            ),
            (
                "Repository work remaining",
                self.repositories
                    .iter()
                    .filter(|repo| !self.completed.contains(*repo))
                    .map(String::as_str)
                    .collect(),
            ),
        ] {
            if !items.is_empty() {
                lines.push(format!(" {label}"));
                lines.extend(items.iter().map(|item| format!("   {item}")));
            }
        }
        let delivery = if self.delivery.push_confirmed {
            "Archive push confirmed."
        } else if self.delivery.push_failed {
            "Archive push failed. Send the saved commits with: eng save --push-only"
        } else if self.delivery.push_started {
            "Archive push outcome unknown. Check the remote before retrying."
        } else {
            "Archive push was not started."
        };
        lines.push(format!(" {delivery}"));
        for line in &lines {
            log.line(line);
        }
        if let Some(stamp) = self.retry_stamp() {
            log.record_retry(stamp);
        }
        lines
    }
}
