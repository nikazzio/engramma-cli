//! Report shared by Check, Sync, Logs, Settings and Help: grouped rows on the left,
//! the full explanation on the right and the commands of the row in the bar.
use super::{
    Button, Header, Key, Line, Pane, Terminal, button, fit,
    frame::{Areas, Body, Focus, bar, scroll, window},
    layout::{list_row, pane_rows, pane_widths},
    wait_for_key,
};
use crate::{Result, style::Style};

/// A value to pick directly in the details of a row.
pub(crate) struct Choice<A> {
    pub(crate) label: String,
    pub(crate) current: bool,
    pub(crate) action: A,
}

pub(crate) struct Finding<A> {
    pub(crate) group: String,
    pub(crate) mark: Line,
    pub(crate) label: String,
    /// Kept when the list shows only the rows that need attention.
    pub(crate) attention: bool,
    pub(crate) panes: Vec<Pane>,
    pub(crate) buttons: Vec<Button<A>>,
    /// Values of a setting. The details become a list to choose from.
    pub(crate) choices: Vec<Choice<A>>,
}

pub(crate) struct Report<'a, A> {
    pub(crate) title: &'a str,
    pub(crate) summary: Line,
    pub(crate) findings: Vec<Finding<A>>,
    /// Commands for the whole report, such as Cancel and Apply. They replace the
    /// commands of the rows, and the focus starts on the first one.
    pub(crate) decision: Vec<Button<A>>,
    /// Opens on the values of the selected row, after one was applied.
    pub(crate) choosing: bool,
}

/// Returns the pressed button. The cursor stays valid for the next visit.
pub(crate) fn open<A: Copy>(
    report: &Report<'_, A>,
    cursor: &mut usize,
    style: &Style,
) -> Result<Option<A>> {
    show(&mut Terminal::open(true)?, report, cursor, style, None)
}

pub(crate) fn reopen<A: Copy>(
    report: &Report<'_, A>,
    cursor: &mut usize,
    style: &Style,
    tree: &super::board::Tree,
) -> Result<Option<A>> {
    show(
        &mut Terminal::open(true)?,
        report,
        cursor,
        style,
        Some(tree),
    )
}

/// Opens the topic of a screen above it, in the same terminal.
pub(super) fn help(terminal: &mut Terminal, title: &str, style: &Style) -> Result<()> {
    if title != "Help" {
        let (report, mut cursor) = crate::help::topic_report(title, style);
        show(terminal, &report, &mut cursor, style, None)?;
    }
    Ok(())
}

pub(super) fn show<A: Copy>(
    terminal: &mut Terminal,
    report: &Report<'_, A>,
    position: &mut usize,
    style: &Style,
    tree: Option<&super::board::Tree>,
) -> Result<Option<A>> {
    let findings = &report.findings;
    let deciding = !report.decision.is_empty();
    let header = Header::new(report.title, " ", " ");
    let mut previous = Vec::new();
    let mut cursor = *position;
    let mut offset = 0usize;
    let mut focus = if deciding {
        Focus::Actions(0)
    } else if report.choosing {
        Focus::Detail
    } else {
        Focus::List
    };
    let mut filter: Option<String> = None;
    let mut attention_only = false;
    let mut hint = false;
    // Position among the values. None starts from the one in use.
    let mut option: Option<usize> = None;
    let sync = matches!(report.title, "Sync preview" | "Sync results");
    let log = findings
        .iter()
        .find(|finding| sync && finding.group == "Log");
    let mut return_from_log = None;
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
                (!sync || finding.group != "Log" || !query.is_empty())
                    && (!attention_only || finding.attention)
                    && format!("{} {}", finding.group, finding.label)
                        .to_lowercase()
                        .contains(&query)
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        cursor = cursor.min(matches.len().saturating_sub(1));
        let reading_log = return_from_log.is_some();
        let selected = if reading_log {
            log
        } else {
            matches.get(cursor).map(|&index| &findings[index])
        };
        *position = matches.get(cursor).copied().unwrap_or_default();
        let buttons = if deciding && !reading_log {
            report.decision.as_slice()
        } else {
            selected.map_or(&[][..], |finding| finding.buttons.as_slice())
        };
        let choices = selected.map_or(&[][..], |finding| finding.choices.as_slice());
        let current = choices.iter().position(|choice| choice.current);
        let picked = option
            .or(current)
            .unwrap_or_default()
            .min(choices.len().saturating_sub(1));
        let enter = buttons.first().filter(|button| button.key == "Enter");
        let commands = if enter.is_some() || buttons.is_empty() && choices.is_empty() {
            Vec::new()
        } else if choices.is_empty() {
            bar(buttons, focus, height, columns, style)
        } else {
            let mut rows = bar::<A>(&[], focus, height, columns, style);
            if let Some(row) = rows
                .iter_mut()
                .find(|row| row.contains(super::frame::NO_COMMANDS))
            {
                *row = style.command(&fit(
                    "  Tab moves to the values. Enter applies the selected one.",
                    columns,
                ));
            }
            rows
        };
        let page = height
            .saturating_sub(rows.len() + commands.len() + 1)
            .max(1);
        // Never accept a decision when its effects have no room on the screen.
        let enough = !deciding || (page >= 3 && columns >= 24);

        let side = super::board::Tree::sidebar(tree, columns, page);
        let split = pane_widths(columns);
        let nav = side.map_or(0, |(_, width)| width);
        let split = if nav > 0 {
            let width = nav + 3 + (columns - nav - 6) * 2 / 5;
            Some((width, columns - width - 3))
        } else {
            split
        };
        let left = split.map_or(columns, |(left, _)| left) - if nav > 0 { nav + 3 } else { 0 };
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
        let mut list: Vec<_> = list.into_iter().skip(first).take(page).collect();

        if let Some((tree, width)) = side {
            list = tree.beside(width, &list, page, style);
        }

        // The first panel title stays visible while the text scrolls.
        let mut panes = selected.map_or_else(Vec::new, |finding| finding.panes.clone());
        let mut title = panes
            .first_mut()
            .map(|pane| std::mem::take(&mut pane.title));
        if reading_log {
            title = Some("Sync log".into());
        } else if tree.is_some()
            && matches!(report.title, "Check results" | "Last check")
            && let Some(place) = title
        {
            title = Some(format!("{}/{} · {place}", cursor + 1, matches.len()));
        }
        let mut body = pane_rows(&panes, right, style);
        if !choices.is_empty() {
            let mut rows = choices
                .iter()
                .enumerate()
                .map(|(index, choice)| {
                    let mark = if choice.current {
                        style.present()
                    } else {
                        style.absent()
                    };
                    list_row(
                        &(
                            if choice.current {
                                Style::ok
                            } else {
                                Style::dim
                            },
                            mark.into(),
                        ),
                        &choice.label,
                        right,
                        focus == Focus::Detail && index == picked,
                        true,
                        style,
                    )
                })
                .collect::<Vec<_>>();
            rows.push(String::new());
            rows.append(&mut body);
            body = rows;
        }
        let areas = Areas {
            detail: selected.is_some()
                && (reading_log || split.is_none() || body.len() >= page || !choices.is_empty()),
            actions: if enter.is_some() { 0 } else { buttons.len() },
            first_action: if deciding { 0 } else { button::first(buttons) },
        };
        if (focus == Focus::Detail && !areas.detail)
            || matches!(focus, Focus::Actions(index) if index >= buttons.len())
        {
            focus = Focus::List;
        }
        // Keep the value that Enter will apply visible even in a short terminal.
        let choosing = focus == Focus::Detail && !choices.is_empty();
        let enough = enough && (!choosing || (page >= 2 && columns >= 24));
        if choosing {
            let room = page.saturating_sub(usize::from(title.is_some())).max(1);
            offset = offset.min(picked).max((picked + 1).saturating_sub(room));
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
        let footer = if reading_log {
            "↑↓ Scroll · Esc Back to results".into()
        } else if !enough {
            "Enlarge the terminal to continue · Esc Cancel".to_owned()
        } else if focus == Focus::Detail && !choices.is_empty() {
            "↑↓ Choose · Enter Apply · ← Back".into()
        } else if let Some(button) = enter {
            if focus == Focus::Detail {
                format!("↑↓ Scroll · Enter {} · Esc Back", button.label)
            } else if split.is_none() {
                "↑↓ Action · Enter Preview · Esc Back".into()
            } else {
                let more = if areas.detail { " · Tab Details" } else { "" };
                format!("↑↓ Action · Enter {} · Esc Back{more}", button.label)
            }
        } else if log.is_some() && matches.len() == 1 && filter.is_none() && focus == Focus::List {
            if areas.detail {
                "Esc Back · Tab Details"
            } else {
                "Esc Back"
            }
            .into()
        } else if hint {
            "Enter runs a command from the bar. Press Tab to reach it.".into()
        } else if filter.is_some() && focus == Focus::List {
            match areas.hint(focus) {
                "" => "Esc Clear filter".into(),
                hint => format!("{hint} · Esc Clear filter"),
            }
        } else if focus == Focus::List {
            let attention = if can_filter {
                " · ! Attention only"
            } else {
                ""
            };
            let movement = if tree.is_some() && !sync {
                "Finding"
            } else {
                "Move"
            };
            format!(
                "Esc Back · ↑↓ {movement}{} · / Find{attention}",
                match areas.hint(focus) {
                    "" => String::new(),
                    hint => format!(" · {hint}"),
                }
            )
        } else {
            areas.hint(focus).into()
        };
        let footer = if log.is_some() && !reading_log && filter.is_none() {
            format!("l Read the log · {footer}")
        } else {
            footer
        };
        terminal.draw_frame(
            &mut previous,
            rows,
            height,
            style.dim(&fit(&footer, columns)),
        )?;
        let key = wait_for_key(terminal, size)?;
        if matches!(key, Key::Idle) {
            continue;
        }
        hint = false;
        if let Some((previous_focus, previous_offset)) = return_from_log {
            if matches!(key, Key::Left | Key::Cancel) {
                focus = previous_focus;
                offset = previous_offset;
                return_from_log = None;
            } else {
                scroll(&mut offset, page, &key);
            }
            continue;
        }
        if log.is_some() && filter.is_none() && matches!(key, Key::Text('l')) {
            return_from_log = Some((focus, offset));
            focus = Focus::Detail;
            offset = 0;
            continue;
        }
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
        if let Some(button) = enter
            && matches!(key, Key::Enter)
            && filter.is_none()
        {
            if split.is_none() && focus == Focus::List {
                focus = Focus::Detail;
                continue;
            }
            return Ok(Some(button.action));
        }
        if let (Focus::Actions(index), Key::Enter) = (focus, &key) {
            if enough {
                return Ok(Some(buttons[index].action));
            }
            continue;
        }
        if focus == Focus::Detail && !choices.is_empty() {
            let last = choices.len() - 1;
            let next = match key {
                Key::Enter if enough => return Ok(Some(choices[picked].action)),
                Key::Up => picked.saturating_sub(1),
                Key::Down => (picked + 1).min(last),
                Key::Home => 0,
                Key::End => last,
                _ => {
                    if areas.travel(&mut focus, &key) {
                        option = None;
                    }
                    continue;
                }
            };
            option = Some(next);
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
            Key::Help => help(terminal, report.title, style)?,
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
