//! Report shared by Check, Sync, Logs, Settings and Help: grouped rows on the left,
//! the full explanation on the right and the commands of the row in the bar.
use super::{
    Button, Header, Key, Line, Pane, Terminal, button, draw, fit,
    frame::{Areas, Body, Focus, bar, scroll, window},
    layout::{list_row, pane_rows, pane_widths},
    wait_for_key,
};
use crate::{Result, style::Style};

pub(crate) struct Finding<A> {
    pub(crate) group: String,
    pub(crate) mark: Line,
    pub(crate) label: String,
    /// Kept when the list shows only the rows that need attention.
    pub(crate) attention: bool,
    pub(crate) panes: Vec<Pane>,
    pub(crate) buttons: Vec<Button<A>>,
}

pub(crate) struct Report<'a, A> {
    pub(crate) title: &'a str,
    pub(crate) summary: Line,
    pub(crate) findings: Vec<Finding<A>>,
    /// Commands for the whole report, such as Cancel and Apply. They replace the
    /// commands of the rows, and the focus starts on the first one.
    pub(crate) decision: Vec<Button<A>>,
}

/// Returns the pressed button. The cursor stays valid for the next visit.
pub(crate) fn open<A: Copy>(
    report: &Report<'_, A>,
    cursor: &mut usize,
    style: &Style,
) -> Result<Option<A>> {
    show(&mut Terminal::open(true)?, report, cursor, style)
}

pub(super) fn show<A: Copy>(
    terminal: &mut Terminal,
    report: &Report<'_, A>,
    position: &mut usize,
    style: &Style,
) -> Result<Option<A>> {
    let findings = &report.findings;
    let deciding = !report.decision.is_empty();
    let header = Header::new(report.title, " ", " ");
    let mut previous = Vec::new();
    let mut cursor = *position;
    let mut offset = 0usize;
    let mut focus = if deciding {
        Focus::Actions(0)
    } else {
        Focus::List
    };
    let mut filter: Option<String> = None;
    let mut attention_only = false;
    let mut hint = false;
    let can_filter = findings.iter().any(|finding| finding.attention);
    loop {
        let size @ (height, width) = terminal.size();
        let columns = width.saturating_sub(1);
        let mut rows = header.title_rows(height, columns, style);
        rows.push((report.summary.0)(style, &fit(&report.summary.1, columns)));
        if height >= 9 {
            rows.push(style.brand_rule(columns));
        }
        let query = filter.as_deref().unwrap_or("").to_lowercase();
        let matches = findings
            .iter()
            .enumerate()
            .filter(|(_, finding)| {
                (!attention_only || finding.attention)
                    && format!("{} {}", finding.group, finding.label)
                        .to_lowercase()
                        .contains(&query)
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        cursor = cursor.min(matches.len().saturating_sub(1));
        let selected = matches.get(cursor).map(|&index| &findings[index]);
        *position = matches.get(cursor).copied().unwrap_or_default();
        let buttons = if deciding {
            report.decision.as_slice()
        } else {
            selected.map_or(&[][..], |finding| finding.buttons.as_slice())
        };
        let commands = bar(buttons, focus, height, columns, style);
        let page = height
            .saturating_sub(rows.len() + commands.len() + 1)
            .max(1);
        // Never accept a decision when its effects have no room on the screen.
        let enough = !deciding || (page >= 3 && columns >= 24);

        let split = pane_widths(columns);
        let left = split.map_or(columns, |(left, _)| left);
        let right = split.map_or(columns, |(_, right)| right);
        let mut list = Vec::new();
        let mut line_of_cursor = 0;
        let mut group = "";
        if let Some(filter) = &filter {
            list.push(style.title(&fit(
                &format!("/ {filter} · {} matches", matches.len()),
                left,
            )));
        }
        if attention_only {
            list.push(style.title(&fit("Attention only · ! shows all", left)));
        }
        for (index, &finding) in matches.iter().enumerate() {
            let finding = &findings[finding];
            if finding.group != group {
                group = &finding.group;
                list.push(style.title(&fit(group, left)));
            }
            if index == cursor {
                line_of_cursor = list.len();
            }
            list.push(list_row(
                &finding.mark,
                &finding.label,
                left,
                index == cursor,
                focus == Focus::List,
                style,
            ));
        }
        let first = (line_of_cursor + 1).saturating_sub(page);
        let list = list.into_iter().skip(first).take(page).collect();

        // The first panel title stays visible while the text scrolls.
        let mut panes = selected.map_or_else(Vec::new, |finding| finding.panes.clone());
        let title = panes
            .first_mut()
            .map(|pane| std::mem::take(&mut pane.title));
        let body = pane_rows(&panes, right, style);
        let areas = Areas {
            detail: selected.is_some() && (split.is_none() || body.len() >= page),
            actions: buttons.len(),
            first_action: if deciding { 0 } else { button::first(buttons) },
        };
        if (focus == Focus::Detail && !areas.detail)
            || matches!(focus, Focus::Actions(index) if index >= buttons.len())
        {
            focus = Focus::List;
        }
        let detail = window(title, &body, &mut offset, page, right, focus, style);
        Body {
            list,
            detail,
            split,
            focus,
            page,
            style,
        }
        .render(&mut rows);
        rows.extend(commands);
        rows.truncate(height.saturating_sub(1).max(1));
        rows.resize(height.saturating_sub(1), String::new());
        let footer = if !enough {
            "Enlarge the terminal to continue · Esc Cancel".to_owned()
        } else if hint {
            "Enter runs a command from the bar. Press Tab to reach it.".into()
        } else if filter.is_some() && focus == Focus::List {
            format!("{} · Esc Clear filter", areas.hint(focus))
        } else if focus == Focus::List {
            let attention = if can_filter {
                " · ! Attention only"
            } else {
                ""
            };
            format!(
                "↑↓ Move · {} · ← Back · / Find{attention}",
                areas.hint(focus)
            )
        } else {
            areas.hint(focus).into()
        };
        rows.push(style.dim(&fit(&footer, columns)));
        rows.truncate(height);
        draw(&mut terminal.file, &mut previous, rows)?;
        let key = wait_for_key(terminal, size)?;
        if matches!(key, Key::Idle) {
            continue;
        }
        hint = false;
        if deciding && matches!(key, Key::Cancel) {
            return Ok(None);
        }
        if focus == Focus::List
            && let Some(text) = &mut filter
        {
            let edited = match key {
                Key::Text(letter) => {
                    text.push(letter);
                    true
                }
                Key::Backspace => {
                    text.pop();
                    true
                }
                Key::Left | Key::Cancel | Key::Clear => {
                    filter = None;
                    true
                }
                _ => false,
            };
            if edited {
                cursor = 0;
                offset = 0;
                continue;
            }
        } else if let Some(action) = button::pressed(buttons, &key) {
            return Ok(Some(action));
        }
        if let (Focus::Actions(index), Key::Enter) = (focus, &key) {
            if enough {
                return Ok(Some(buttons[index].action));
            }
            continue;
        }
        if areas.travel(&mut focus, &key) {
            continue;
        }
        if focus == Focus::Detail {
            scroll(&mut offset, page, &key);
            continue;
        }
        let before = cursor;
        match key {
            Key::Left | Key::Cancel => return Ok(None),
            Key::Enter => hint = !buttons.is_empty(),
            Key::Help => crate::help::open(report.title, style)?,
            Key::Up => cursor = cursor.saturating_sub(1),
            Key::Down => cursor += 1,
            Key::PageUp => cursor = cursor.saturating_sub(page),
            Key::PageDown => cursor += page,
            Key::Home => cursor = 0,
            Key::End => cursor = matches.len().saturating_sub(1),
            Key::Text('!') if can_filter => {
                attention_only = !attention_only;
                cursor = 0;
            }
            Key::Text('/') => filter = Some(String::new()),
            _ => {}
        }
        if matches!(key, Key::Help) {
            previous.clear();
        }
        if cursor != before {
            offset = 0;
        }
    }
}
