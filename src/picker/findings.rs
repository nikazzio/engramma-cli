//! Report shared by Check, Sync and Run history: grouped rows on the left, the
//! explanation and buttons of the selected row on the right.
use super::{
    Button, Header, Key, Line, Pane, Terminal, button, draw, fit,
    layout::{beside, pane_rows, pane_widths},
    wait_for_key,
};
use crate::{Result, style::Style};
use unicode_width::UnicodeWidthStr;

pub(crate) struct Finding<A> {
    pub(crate) group: String,
    pub(crate) mark: Line,
    pub(crate) label: String,
    /// Kept when Tab hides the rows that are fine.
    pub(crate) attention: bool,
    pub(crate) panes: Vec<Pane>,
    pub(crate) buttons: Vec<Button<A>>,
}

pub(crate) struct Report<'a, A> {
    pub(crate) title: &'a str,
    pub(crate) summary: Line,
    pub(crate) findings: Vec<Finding<A>>,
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
    let Report {
        title,
        summary,
        findings,
    } = report;
    let header = Header::new(title, " ", " ");
    let mut previous = Vec::new();
    let mut cursor = *position;
    let mut offset = 0usize;
    let mut focus: Option<usize> = None;
    let mut filter: Option<String> = None;
    let mut zoom = false;
    let mut attention_only = false;
    let can_filter = findings.iter().any(|finding| finding.attention);
    loop {
        let size @ (height, width) = terminal.size();
        let columns = width.saturating_sub(1);
        let mut rows = header.title_rows(height, columns, style);
        rows.push((summary.0)(style, &fit(&summary.1, columns)));
        if height >= 9 {
            rows.push(style.brand_rule(columns));
        }
        let page = height.saturating_sub(rows.len() + 1).max(1);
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
        let buttons = selected.map_or(&[][..], |finding| finding.buttons.as_slice());
        let split = pane_widths(columns).filter(|_| !zoom);

        let left = split.map_or(columns, |(left, _)| left);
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
            list.push(style.title(&fit("Attention only · Tab shows all", left)));
        }
        for (position, &index) in matches.iter().enumerate() {
            let finding = &findings[index];
            if finding.group != group {
                group = &finding.group;
                list.push(style.title(&fit(group, left)));
            }
            let (tone, mark) = &finding.mark;
            if position == cursor {
                line_of_cursor = list.len();
                let text = fit(&format!("> {mark} {}", finding.label), left);
                let gap = " ".repeat(left.saturating_sub(text.width()));
                list.push(if focus.is_none() {
                    style.focus(&format!("{text}{gap}"))
                } else {
                    style.text(&text)
                });
            } else {
                let label = fit(&finding.label, left.saturating_sub(4));
                list.push(format!("  {} {}", tone(style, mark), style.text(&label)));
            }
        }
        let first = (line_of_cursor + 1).saturating_sub(page);
        let list = list.into_iter().skip(first).take(page).collect::<Vec<_>>();

        let pane_width = split.map_or(columns, |(_, right)| right);
        let mut full = 0;
        let mut pane = |room: usize, actions: Vec<String>| {
            let Some(finding) = selected else {
                return Vec::new();
            };
            let reserved = if actions.is_empty() {
                0
            } else {
                actions.len() + 2
            };
            let body = pane_rows(&finding.panes, Vec::new(), pane_width, usize::MAX, style);
            let room = room.saturating_sub(reserved);
            full = body.len();
            offset = offset.min(full.saturating_sub(room));
            let mut shown = body.into_iter().skip(offset).take(room).collect::<Vec<_>>();
            if !actions.is_empty() {
                shown.extend([String::new(), style.title("Actions")]);
                shown.extend(actions);
            }
            shown
        };
        if zoom {
            rows.extend(pane(page, Vec::new()));
        } else if split.is_some() {
            let pane = pane(page, button::rows(buttons, focus, pane_width, style));
            for index in 0..page {
                rows.push(beside(
                    list.get(index).map_or("", String::as_str),
                    left,
                    pane.get(index).map_or("", String::as_str),
                    style,
                ));
            }
        } else if let Some(index) = focus {
            rows.push(style.title("Actions"));
            let skip = (index + 2).saturating_sub(page);
            rows.extend(
                button::rows(buttons, focus, columns, style)
                    .into_iter()
                    .skip(skip),
            );
        } else {
            rows.extend(list);
        }
        rows.truncate(height.saturating_sub(1).max(1));
        rows.resize(height.saturating_sub(1), String::new());
        let keys = buttons
            .iter()
            .map(|button| button.key)
            .collect::<Vec<_>>()
            .join("/");
        rows.push(style.dim(&fit(
            &if zoom {
                "↑↓ Scroll · ← Back".to_owned()
            } else if focus.is_some() {
                "↑↓ Choose · Enter Run · ← Back".into()
            } else if filter.is_some() {
                "Enter Actions · Esc Clear filter".into()
            } else if buttons.is_empty() {
                "↑↓ Results · Enter Full text · Tab Attention only · / Find · ← Back".into()
            } else {
                format!(
                    "↑↓ Results · Enter Actions · {keys} Shortcuts · → Full text · Tab Attention only · / Find · ← Back"
                )
            },
            columns,
        )));
        rows.truncate(height);
        draw(&mut terminal.file, &mut previous, rows)?;
        let key = wait_for_key(terminal, size)?;
        if matches!(key, Key::Idle) {
            continue;
        }
        if zoom {
            match key {
                Key::Left | Key::Cancel => zoom = false,
                Key::Up => offset = offset.saturating_sub(1),
                Key::Down => offset = (offset + 1).min(full),
                Key::PageUp | Key::Home => offset = 0,
                Key::PageDown | Key::End => offset = full,
                _ => {}
            }
            continue;
        }
        if let Some(index) = focus {
            match key {
                Key::Left | Key::Cancel => focus = None,
                Key::Enter | Key::Right => return Ok(Some(buttons[index].action)),
                _ => {
                    if let Some(action) = button::pressed(buttons, &key) {
                        return Ok(Some(action));
                    }
                    focus = Some(button::moved(index, buttons.len(), &key));
                }
            }
            continue;
        }
        if let Some(text) = &mut filter {
            match key {
                Key::Text(letter) => {
                    text.push(letter);
                    cursor = 0;
                    continue;
                }
                Key::Backspace => {
                    text.pop();
                    cursor = 0;
                    continue;
                }
                Key::Left | Key::Cancel | Key::Clear => {
                    filter = None;
                    cursor = 0;
                    continue;
                }
                _ => {}
            }
        } else if let Some(action) = button::pressed(buttons, &key) {
            return Ok(Some(action));
        }
        offset = 0;
        match key {
            Key::Left | Key::Cancel => return Ok(None),
            Key::Up => cursor = cursor.saturating_sub(1),
            Key::Down => cursor += 1,
            Key::PageUp => cursor = cursor.saturating_sub(page),
            Key::PageDown => cursor += page,
            Key::Home => cursor = 0,
            Key::End => cursor = matches.len().saturating_sub(1),
            Key::Enter if !buttons.is_empty() => focus = Some(button::first(buttons)),
            Key::Right | Key::Enter if selected.is_some() => zoom = true,
            Key::Tab if can_filter => {
                attention_only = !attention_only;
                cursor = 0;
            }
            Key::Text('/') => filter = Some(String::new()),
            _ => {}
        }
    }
}
