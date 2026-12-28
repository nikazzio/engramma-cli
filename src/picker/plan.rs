//! Confirmation of a write: its effects above, Cancel and the command in the bar.
use super::{
    Button, Header, Key, Terminal, draw, fit,
    frame::{Areas, Focus, bar, scroll},
    layout::{Pane, pane_rows},
    wait_for_key,
};
use crate::{Result, style::Style};

/// Asks before a write. The focus starts on Cancel.
pub(crate) fn confirm(title: &str, panes: &[Pane], apply: &str, style: &Style) -> Result<bool> {
    let buttons = [
        Button::new("Esc", "Cancel", false),
        Button::new("", apply, true),
    ];
    show(title, panes, &buttons, style, None)
}

/// Shows an outcome that needs to be read before going on.
pub(crate) fn acknowledge(title: &str, lines: Vec<super::Line>, style: &Style) -> Result<()> {
    let panes = [Pane {
        title: title.into(),
        lines,
    }];
    outcome(title, &panes, "Continue", style)
}

/// An outcome with its own panels. The button names what comes next.
pub(crate) fn outcome(title: &str, panes: &[Pane], next: &str, style: &Style) -> Result<()> {
    show(
        title,
        panes,
        &[Button::new("Esc", next, false)],
        style,
        None,
    )
    .map(|_| ())
}

pub(crate) fn archive(
    tree: &super::board::Tree,
    label: &str,
    effects: &[Pane],
    style: &Style,
) -> Result<bool> {
    let mut panes = vec![Pane {
        title: "Confirm archive action".into(),
        lines: vec![(Style::text, label.into())],
    }];
    panes.extend_from_slice(effects);
    let buttons = [
        Button::new("Esc", "Cancel", false),
        Button::new("", label, true),
    ];
    show(
        "Confirm archive action",
        &panes,
        &buttons,
        style,
        Some(tree),
    )
}

/// Keep the same comparison alongside the decision and its result.
pub(crate) fn repair(
    tree: Option<&super::board::Tree>,
    panes: &[Pane],
    apply: Option<&str>,
    style: &Style,
) -> Result<bool> {
    let mut buttons = vec![Button::new(
        "Esc",
        if apply.is_some() {
            "Cancel"
        } else {
            "Continue"
        },
        false,
    )];
    if let Some(label) = apply {
        buttons.push(Button::new("", label, true));
    }
    show("Repair origin", panes, &buttons, style, tree)
}

fn show(
    title: &str,
    panes: &[Pane],
    buttons: &[Button<bool>],
    style: &Style,
    tree: Option<&super::board::Tree>,
) -> Result<bool> {
    let mut terminal = Terminal::open(true)?;
    let header = Header::new(title, " ", " ");
    let mut previous = Vec::new();
    let mut chosen = 0usize;
    let mut offset = 0usize;
    loop {
        let size @ (height, width) = terminal.size();
        let columns = width.saturating_sub(1);
        let mut rows = header.title_rows(height, columns, style);
        if height >= 9 {
            rows.push(style.brand_rule(columns));
        }
        let commands = bar(buttons, Focus::Actions(chosen), height, columns, style);
        let page = height.saturating_sub(rows.len() + commands.len() + 1);
        let sidebar = super::board::Tree::sidebar(tree, columns, page);
        let body = if let Some((_, nav)) = sidebar {
            let middle = (columns - nav - 6) / 2;
            let left = pane_rows(&panes[..1], middle, style);
            let right = pane_rows(&panes[1..], columns - nav - middle - 6, style);
            (0..left.len().max(right.len()))
                .map(|i| {
                    super::layout::beside(
                        left.get(i).map_or("", String::as_str),
                        middle,
                        right.get(i).map_or("", String::as_str),
                        style,
                    )
                })
                .collect::<Vec<_>>()
        } else {
            pane_rows(panes, columns, style)
        };
        // Never accept a write when its effects have no room on the screen.
        let enough = page >= 3 && columns >= 24;
        if enough {
            offset = offset.min(body.len().saturating_sub(page));
            let mut shown = body
                .iter()
                .skip(offset)
                .take(page)
                .cloned()
                .collect::<Vec<_>>();
            shown.resize(page, String::new());
            if let Some((tree, nav)) = sidebar {
                rows.extend(tree.beside(nav, &shown, page, style));
            } else {
                rows.extend(shown);
            }
            rows.extend(commands);
        } else {
            chosen = 0;
        }
        rows.resize(height.saturating_sub(1), String::new());
        let more = if body.len() > page {
            "↑↓ Read more · "
        } else {
            ""
        };
        rows.push(style.dim(&fit(
            &if enough && buttons.len() == 1 {
                format!("{more}Enter or Esc Continue")
            } else if enough {
                format!("{more}←→ Choose · Enter Confirm · Esc Cancel")
            } else {
                "Enlarge the terminal to continue · Esc Cancel".into()
            },
            columns,
        )));
        draw(&mut terminal.file, &mut previous, rows)?;
        let areas = Areas {
            detail: false,
            actions: buttons.len(),
            first_action: 0,
        };
        match wait_for_key(&mut terminal, size)? {
            Key::Cancel => return Ok(false),
            Key::Enter if enough => return Ok(buttons[chosen].action),
            Key::Tab => chosen = (chosen + 1) % buttons.len(),
            Key::Left if chosen == 0 => return Ok(false),
            key @ (Key::Left | Key::Right) => {
                let mut focus = Focus::Actions(chosen);
                areas.travel(&mut focus, &key);
                if let Focus::Actions(index) = focus {
                    chosen = index;
                }
            }
            key => scroll(&mut offset, page, &key),
        }
    }
}
