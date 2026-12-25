use super::Inspection;
use crate::workspace_checks::Status;
use crate::{config, style::Style, workspace_checks::Audit};

impl Inspection {
    pub(crate) fn display(
        &self,
        archive: &Audit,
        style: &Style,
        width: usize,
        verbose: bool,
        expanded: bool,
    ) {
        let by_area = |area| {
            self.audit
                .items
                .iter()
                .filter(|item| {
                    item.area == area
                        && item.section != Some(crate::workstation_tools::OTHER_COMMANDS)
                })
                .cloned()
                .collect::<Vec<_>>()
        };
        let display = |area: &str, detail: &str, notices: &[crate::workspace_checks::Notice]| {
            crate::report::block_heading(area, detail, notices, style, width, verbose, false);
            let mut section = None;
            for item in notices {
                let session = area == "claude code"
                    && item.status == Status::Info
                    && item.message.contains("session");
                let visible = expanded
                    && matches!(
                        item.status,
                        Status::Done | Status::Planned | Status::Warning
                    );
                if !verbose && !session && !visible && !item.missing_upstream() {
                    continue;
                }
                let group = item.section.or(if session {
                    Some("session start")
                } else if area == "configuration" {
                    Some("shared files")
                } else {
                    None
                });
                if group != section {
                    if let Some(title) = group {
                        println!("   {}", style.dim(title));
                    }
                    section = group;
                }
                crate::report::status_line(
                    "     ",
                    &item.message,
                    item.status,
                    style,
                    width,
                    verbose,
                );
            }
        };
        let mut archive_items = archive.items.clone();
        archive_items.extend(by_area(Some("engramma")));
        display(
            "engramma",
            &config::short(&archive.directory),
            &archive_items,
        );
        let tools = by_area(Some("tools"));
        let configuration = by_area(None);
        display("tools", "mise · [requires] in engramma.toml", &tools);
        display("configuration", "shared/ · skills/", &configuration);
        crate::report::section("AGENTS", style, width);
        let mut found = false;
        for (area, enabled, detail) in [
            (
                "claude code",
                self.claude,
                if self.claude_memory {
                    "memory: on"
                } else {
                    "memory: off"
                },
            ),
            ("codex", self.codex, "~/.codex · ~/.agents"),
            ("copilot", self.copilot, "~/.copilot · memory on GitHub"),
        ] {
            let notices = by_area(Some(area));
            if enabled || !notices.is_empty() {
                found = true;
                display(area, detail, &notices);
            }
        }
        if !found {
            let choice = crate::workspace_checks::Notice::new(
                None,
                Status::Info,
                "Choose with eng setup --agents claude,codex,copilot",
            );
            crate::report::block(
                "agents",
                "none selected",
                &[choice],
                style,
                width,
                verbose,
                true,
            );
        }
    }
}
