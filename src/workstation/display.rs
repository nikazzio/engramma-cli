use super::Inspection;
use crate::workspace_checks::{Area, Status};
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
        let display =
            |area: Option<Area>, detail: &str, notices: &[crate::workspace_checks::Notice]| {
                let title = area.map_or("configuration", Area::label);
                crate::report::block_heading(title, detail, notices, style, width, verbose, false);
                let mut section = None;
                for item in notices {
                    let session = item.section == Some(crate::session::SECTION)
                        && item.status == Status::Info;
                    let visible = expanded
                        && matches!(
                            item.status,
                            Status::Done | Status::Planned | Status::Warning
                        );
                    if !verbose && !session && !visible && !item.missing_upstream() {
                        continue;
                    }
                    let group = item.section.or(area.is_none().then_some("shared files"));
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
        archive_items.extend(by_area(Some(Area::Program)));
        display(
            Some(Area::Program),
            &config::short(&archive.directory),
            &archive_items,
        );
        let tools = by_area(Some(Area::Tools));
        let configuration = by_area(None);
        display(
            Some(Area::Tools),
            "mise · [requires] in engramma.toml",
            &tools,
        );
        display(None, "shared/ · skills/", &configuration);
        crate::report::section("AGENTS", style, width);
        let mut found = false;
        for (area, enabled, detail) in [
            (
                Area::Claude,
                self.claude,
                if self.claude_memory {
                    "memory: on"
                } else {
                    "memory: off"
                },
            ),
            (Area::Codex, self.codex, "~/.codex · ~/.agents"),
            (Area::Copilot, self.copilot, "~/.copilot · memory on GitHub"),
        ] {
            let notices = by_area(Some(area));
            if enabled || !notices.is_empty() {
                found = true;
                display(Some(area), detail, &notices);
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
