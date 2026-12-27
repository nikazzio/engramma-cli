//! Presentation of the archive review. Save and send use the snapshots held by the caller.
use super::{Action, Entry, Side};
use crate::{
    Result,
    archive_overview::{Change, File, OTHER, Overview},
    picker::{Button, Line, changes::Item},
    style::Style,
};

pub(super) fn rows(
    overview: &Overview,
    last: Option<&(Line, String)>,
    style: &Style,
) -> (Vec<Item>, Vec<Entry>) {
    let both = overview.both_sides();
    let mut entries = Vec::new();
    let mut items = Vec::new();
    if overview.diverged() {
        items.push(Item {
            group: format!("{} Needs your decision", style.warning_icon()),
            mark: (Style::warn, style.suggestion().into()),
            label: "How to align the archive".into(),
            title: format!("New commits here and on {}", overview.host()),
            note: Some((Style::ok, "Sending is paused. Nothing is lost.".into())),
        });
        entries.push(Entry {
            side: Side::Steps,
            area: String::new(),
            path: String::new(),
        });
    }
    let mut add = |file: &File, side: Side, area: &str, group: String| {
        let inside = file
            .path
            .strip_prefix("workspaces/")
            .and_then(|path| path.strip_prefix(area))
            .and_then(|path| path.strip_prefix('/'));
        items.push(Item {
            group,
            mark: (file.change.tone(), file.change.mark().into()),
            label: match side {
                Side::Local { .. } => inside.unwrap_or(&file.path).into(),
                _ => file
                    .path
                    .strip_prefix("workspaces/")
                    .unwrap_or(&file.path)
                    .into(),
            },
            title: file.path.clone(),
            note: if file.change == Change::Unmerged {
                Some((
                    Style::error,
                    "Unfinished merge. Complete it with Git before saving.".into(),
                ))
            } else if both.contains(file.path.as_str()) {
                Some((
                    Style::warn,
                    format!(
                        "{} Changed here and on {}",
                        style.warning_icon(),
                        overview.host()
                    ),
                ))
            } else {
                None
            },
        });
        entries.push(Entry {
            side,
            area: area.into(),
            path: file.path.clone(),
        });
    };
    for (area, files) in &overview.local {
        let name = if area == OTHER {
            "other files, commit with Git"
        } else {
            area
        };
        for file in files {
            let side = Side::Local {
                untracked: file.untracked,
            };
            add(
                file,
                side,
                area,
                format!("{} To save · {name}", style.present()),
            );
        }
    }
    if let Some(branch) = &overview.branch {
        for file in &branch.outgoing {
            let group = format!("{} To send · {}", style.ahead(), branch.ahead);
            add(file, Side::Outgoing, "", group);
        }
        for file in &branch.incoming {
            let group = format!("{} To receive · {}", style.behind(), branch.behind);
            add(file, Side::Incoming, "", group);
        }
    }
    if let Some(((tone, text), _)) = last {
        items.push(Item {
            group: "Last operation".into(),
            mark: (*tone, style.preview().into()),
            label: "Read the log".into(),
            title: text.clone(),
            note: None,
        });
        entries.push(Entry {
            side: Side::Log,
            area: String::new(),
            path: String::new(),
        });
    }

    (items, entries)
}

pub(super) fn buttons(
    overview: &Overview,
    entry: Option<&Entry>,
    can_save: bool,
    // More than one part can be saved, and all of them were read.
    everything: bool,
    has_destination: bool,
) -> Vec<Button<Action>> {
    // A diverged branch cannot be sent. Saving still protects the files.
    let host = overview.host();
    let sends = overview.branch.is_some() && !overview.diverged();
    let can_send = overview
        .branch
        .as_ref()
        .filter(|branch| branch.ahead > 0 && branch.behind == 0)
        .filter(|_| has_destination);

    let mut buttons = Vec::new();
    if let Some(entry) = entry
        && can_save
    {
        let area = &entry.area;
        if sends {
            buttons.push(
                Button::new("w", format!("Save {area} and send"), Action::SaveAndSend)
                    .suggested("only here for now"),
            );
        }
        let local = Button::new("l", format!("Save {area} here only"), Action::Save);
        buttons.push(if sends {
            local
        } else {
            local.suggested("not saved yet")
        });
    }
    if everything {
        let label = if sends {
            "Save everything and send"
        } else {
            "Save everything here only"
        };
        buttons.push(Button::new("e", label, Action::SaveEverything));
    }
    if let Some(branch) = &overview.branch
        && branch.behind > 0
        && !overview.diverged()
    {
        buttons.push(
            Button::new("g", format!("Receive from {host}"), Action::Receive).suggested(format!(
                "{} waiting",
                crate::report::plural(branch.behind, "commit")
            )),
        );
    }
    if let Some(branch) = can_send {
        let label = format!(
            "Send {}",
            crate::report::plural(branch.ahead, "saved commit")
        );
        let send = Button::new("p", label, Action::Send);
        buttons.push(if buttons.is_empty() {
            send.suggested(format!("not on {host} yet"))
        } else {
            send
        });
    }
    if overview.branch.is_some() {
        buttons.push(Button::new("f", "Refresh state", Action::Refresh));
    }
    buttons
}

pub(super) fn result(
    action: Action,
    outcome: Result<()>,
    committed: bool,
    sent: bool,
    host: &str,
    style: &Style,
) -> Line {
    match outcome {
        Err(error) if error.code == 130 => (
            Style::warn,
            if committed {
                format!(
                    "{} Interrupted. Saved on this computer. Refresh the state to see whether {host} received it.",
                    style.warning_icon()
                )
            } else {
                format!("{} Interrupted", style.warning_icon())
            },
        ),
        Err(error) => {
            let reason = crate::log::sanitize(&error.message);
            let reason = reason.trim().trim_start_matches("✗ ");
            (
                Style::warn,
                // The complete save says by itself what is saved, sent and refused.
                if committed && !matches!(action, Action::SaveEverything) {
                    format!(
                        "{} Saved on this computer, not sent to {host}. {reason}",
                        style.warning_icon()
                    )
                } else {
                    format!("{} {reason}", style.warning_icon())
                },
            )
        }
        Ok(()) => (
            Style::ok,
            match action {
                Action::SaveAndSend | Action::SaveEverything if sent => format!(
                    "{} Saved on this computer and sent to {host}.",
                    style.ok_icon()
                ),
                Action::Save | Action::SaveEverything => format!(
                    "{} Saved on this computer. Not sent to {host}.",
                    style.ok_icon()
                ),
                _ => format!("{} Sent to {host}.", style.ok_icon()),
            },
        ),
    }
}
