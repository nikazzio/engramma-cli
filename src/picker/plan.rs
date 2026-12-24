//! One screen with the effects of a write and the buttons to cancel or apply it.
use super::{
    Button, Header, Key, Terminal, button, draw, fit,
    layout::{Pane, pane_rows},
    wait_for_key,
};
use crate::{Result, style::Style};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Choice {
    Cancel,
    Apply,
    Details,
}

pub(crate) struct Plan<'a> {
    pub(crate) title: &'a str,
    pub(crate) panes: &'a [Pane],
    pub(crate) apply: Option<&'a str>,
    pub(crate) details: bool,
}

/// Asks before a write. The focus starts on Cancel.
pub(crate) fn confirm(title: &str, panes: &[Pane], apply: &str, style: &Style) -> Result<bool> {
    let plan = Plan {
        title,
        panes,
        apply: Some(apply),
        details: false,
    };
    Ok(show(&mut Terminal::open(true)?, &plan, style)? == Choice::Apply)
}

/// Shows an outcome that needs to be read before going on.
pub(crate) fn acknowledge(title: &str, line: super::Line, style: &Style) -> Result<()> {
    let panes = [Pane {
        title: title.into(),
        lines: vec![line],
    }];
    let plan = Plan {
        title,
        panes: &panes,
        apply: None,
        details: false,
    };
    show(&mut Terminal::open(true)?, &plan, style).map(|_| ())
}

pub(super) fn show(terminal: &mut Terminal, plan: &Plan<'_>, style: &Style) -> Result<Choice> {
    let header = Header::new(plan.title, " ", " ");
    let mut previous = Vec::new();
    let mut focus = 0usize;
    let close = if plan.apply.is_some() || plan.details {
        "Cancel"
    } else {
        "Continue"
    };
    let mut buttons = vec![Button::new("Esc", close, Choice::Cancel)];
    if let Some(label) = plan.apply {
        buttons.push(Button::new("", label, Choice::Apply));
    }
    if plan.details {
        buttons.push(Button::new("Tab", "Show details", Choice::Details));
    }
    loop {
        let size @ (height, width) = terminal.size();
        let columns = width.saturating_sub(1);
        let mut rows = header.title_rows(height, columns, style);
        if height >= 9 {
            rows.push(style.brand_rule(columns));
        }
        let page = height.saturating_sub(rows.len() + 1);
        // Never accept a write whose effects do not fit on the screen.
        let enough = page >= buttons.len() + 4 && columns >= 24;
        if enough {
            let actions = button::rows(&buttons, Some(focus), columns, style);
            rows.extend(pane_rows(plan.panes, actions, columns, page, style));
        } else {
            focus = 0;
        }
        rows.resize(height.saturating_sub(1), String::new());
        rows.push(style.dim(&fit(
            if enough {
                "↑↓ Choose · Enter Confirm · Esc Cancel"
            } else {
                "Enlarge the terminal to continue · Esc Cancel"
            },
            columns,
        )));
        draw(&mut terminal.file, &mut previous, rows)?;
        match wait_for_key(terminal, size)? {
            Key::Left | Key::Cancel => return Ok(Choice::Cancel),
            Key::Enter if enough => return Ok(buttons[focus].action),
            Key::Tab if plan.details => return Ok(Choice::Details),
            key if enough => focus = button::moved(focus, buttons.len(), &key),
            _ => {}
        }
    }
}
