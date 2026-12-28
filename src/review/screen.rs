//! The same effects appear in the action preview and the final confirmation.
use super::{Action, Overview, saving, sending};
use crate::{
    Result,
    picker::{Button, Finding, Line, Pane},
    report::plural,
    style::Style,
};

pub(super) fn row(
    action: Action,
    label: String,
    panes: Vec<Pane>,
    style: &Style,
) -> Finding<Action> {
    let key = match action {
        Action::WholeArchive => "Open",
        Action::Refresh => "Refresh",
        _ => "Open confirmation",
    };
    Finding {
        group: "Archive actions".into(),
        mark: (Style::dim, style.preview().into()),
        label,
        attention: false,
        panes,
        buttons: vec![Button::new("Enter", key, action)],
        choices: Vec::new(),
    }
}

pub(super) fn save(
    overview: &Overview,
    area: Option<&str>,
    send: bool,
    style: &Style,
) -> Finding<Action> {
    let groups = overview
        .savable()
        .filter(|(name, _)| area.is_none_or(|selected| selected == *name))
        .collect::<Vec<_>>();
    let files = groups
        .iter()
        .flat_map(|(_, files)| files.iter())
        .collect::<Vec<_>>();
    let mut panes = vec![saving(&files)];
    panes[0].lines.insert(
        0,
        (
            Style::text,
            format!(
                "Create {} in the private archive.",
                plural(groups.len(), "commit")
            ),
        ),
    );
    let name = area.unwrap_or("everything");
    let label = if send {
        panes[0].title.insert_str(0, "1. ");
        let ahead = overview.branch.as_ref().map_or(0, |b| b.ahead);
        panes.push(sending("2. ", overview, ahead + groups.len()));
        format!("Save {name} and send")
    } else {
        panes[0]
            .lines
            .insert(1, (Style::text, "Nothing will be sent.".into()));
        format!("Save {name} locally")
    };
    let action = match (area, send) {
        (None, _) => Action::SaveEverything,
        (Some(_), true) => Action::SaveAndSend,
        (Some(_), false) => Action::Save,
    };
    row(action, label, panes, style)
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
