//! Archive review: files on the left, the selected difference and its buttons on the right.
use super::{
    Button, Header, Key, Line, Terminal, button, draw, fit,
    layout::{beside, pane_widths},
    wait_for_key,
};
use crate::{Result, style::Style};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub(crate) struct Item {
    pub(crate) group: String,
    pub(crate) mark: Line,
    pub(crate) label: String,
    pub(crate) title: String,
    pub(crate) note: Option<Line>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Diff {
    Same(usize, usize, String),
    Removed(usize, String),
    Added(usize, String),
    Gap,
    Note(String),
}

/// Reads the hunks of one file from a unified diff.
pub(crate) fn parse(text: &str) -> Vec<Diff> {
    let (mut old, mut new, mut inside) = (0, 0, false);
    let mut lines = Vec::new();
    for line in text.lines() {
        if let Some(range) = line.strip_prefix("@@ -") {
            let mut starts = range.split(" +").map(|part| {
                part.split([',', ' '])
                    .next()
                    .and_then(|number| number.parse().ok())
                    .unwrap_or(0)
            });
            old = starts.next().unwrap_or(0);
            new = starts.next().unwrap_or(0);
            if inside {
                lines.push(Diff::Gap);
            }
            inside = true;
        } else if !inside {
            if line.starts_with("Binary files ") {
                lines.push(Diff::Note(
                    "Binary file changed. No text to compare.".into(),
                ));
            }
        } else if let Some(text) = line.strip_prefix('-') {
            lines.push(Diff::Removed(old, text.replace('\t', "    ")));
            old += 1;
        } else if let Some(text) = line.strip_prefix('+') {
            lines.push(Diff::Added(new, text.replace('\t', "    ")));
            new += 1;
        } else if let Some(text) = line.strip_prefix(' ') {
            lines.push(Diff::Same(old, new, text.replace('\t', "    ")));
            old += 1;
            new += 1;
        }
    }
    if lines.is_empty() {
        lines.push(Diff::Note("No text changes to display.".into()));
    }
    lines
}

/// Wraps after a space when it can and keeps every character, indentation included.
fn chunks(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut parts = Vec::new();
    let mut rest = text;
    while rest.width() > width {
        let mut used = 0;
        let mut end = 0;
        let mut space = None;
        for (index, letter) in rest.char_indices() {
            used += letter.width().unwrap_or(1);
            if used > width && end > 0 {
                break;
            }
            end = index + letter.len_utf8();
            if letter == ' ' && used > width / 2 {
                space = Some(end);
            }
        }
        let (part, tail) = rest.split_at(space.unwrap_or(end));
        parts.push(part.to_owned());
        rest = tail;
    }
    parts.push(rest.to_owned());
    parts
}

fn cell(number: usize, sign: &str, text: &str, width: usize) -> Vec<String> {
    chunks(text, width.saturating_sub(7))
        .into_iter()
        .enumerate()
        .map(|(index, part)| {
            let line = if index == 0 {
                format!("{number:>4} {sign} {part}")
            } else {
                format!("       {part}")
            };
            fit(&line, width)
        })
        .collect()
}

const SIDE_BY_SIDE: usize = 64;

fn render(diff: &[Diff], width: usize, style: &Style) -> Vec<String> {
    let mut rows = Vec::new();
    // New and deleted files have one side only, so they use the whole width.
    let compared = diff.iter().any(|line| matches!(line, Diff::Same(..)))
        || (diff.iter().any(|line| matches!(line, Diff::Removed(..)))
            && diff.iter().any(|line| matches!(line, Diff::Added(..))));
    let columns = (compared && width >= SIDE_BY_SIDE).then(|| (width - 3) / 2);
    let mut index = 0;
    if let Some(column) = columns {
        rows.push(beside(
            &style.title("     Before"),
            column,
            &style.title("     Now"),
            style,
        ));
    }
    while index < diff.len() {
        match &diff[index] {
            Diff::Note(text) if text.is_empty() => rows.push(String::new()),
            Diff::Note(text) => rows.extend(
                chunks(text, width)
                    .iter()
                    .map(|line| style.text(&fit(line, width))),
            ),
            Diff::Gap => rows.push(style.rule(&fit("     ···", width))),
            Diff::Same(old, new, text) => {
                if let Some(column) = columns {
                    let before = cell(*old, " ", text, column);
                    let after = cell(*new, " ", text, column);
                    for (before, after) in before.iter().zip(&after) {
                        rows.push(beside(
                            &style.text(before),
                            column,
                            &style.text(after),
                            style,
                        ));
                    }
                } else {
                    rows.extend(
                        cell(*new, " ", text, width)
                            .iter()
                            .map(|line| style.text(line)),
                    );
                }
            }
            Diff::Removed(..) | Diff::Added(..) => {
                let end = diff[index..]
                    .iter()
                    .position(|line| !matches!(line, Diff::Removed(..) | Diff::Added(..)))
                    .map_or(diff.len(), |length| index + length);
                let column = columns.unwrap_or(width);
                let mut before = Vec::new();
                let mut after = Vec::new();
                for line in &diff[index..end] {
                    match line {
                        Diff::Removed(number, text) => {
                            before.push(cell(*number, "-", text, column));
                        }
                        Diff::Added(number, text) => after.push(cell(*number, "+", text, column)),
                        _ => {}
                    }
                }
                if columns.is_some() {
                    for index in 0..before.len().max(after.len()) {
                        let empty = Vec::new();
                        let left = before.get(index).unwrap_or(&empty);
                        let right = after.get(index).unwrap_or(&empty);
                        for row in 0..left.len().max(right.len()) {
                            let left = left.get(row).map_or("", String::as_str);
                            let right = right.get(row).map_or("", String::as_str);
                            rows.push(beside(&style.error(left), column, &style.ok(right), style));
                        }
                    }
                } else {
                    rows.extend(before.iter().flatten().map(|line| style.error(line)));
                    rows.extend(after.iter().flatten().map(|line| style.ok(line)));
                }
                index = end;
                continue;
            }
        }
        index += 1;
    }
    rows
}

fn painted(line: &[Line], columns: usize, style: &Style) -> String {
    let mut room = columns;
    let mut row = String::new();
    for (tone, text) in line {
        let text = fit(text, room);
        room -= text.width();
        row.push_str(&tone(style, &text));
        if room == 0 {
            break;
        }
    }
    row
}

pub(crate) struct Review<'a, A> {
    pub(crate) flow: &'a dyn Fn(usize) -> Vec<Vec<Line>>,
    pub(crate) items: &'a [Item],
    pub(crate) buttons: &'a dyn Fn(usize) -> Vec<Button<A>>,
    pub(crate) load: &'a dyn Fn(usize) -> Vec<Diff>,
}

/// Returns the pressed button and the file that was selected.
pub(crate) fn review<A: Copy>(
    view: &Review<'_, A>,
    cursor: &mut usize,
    notice: Option<Line>,
    style: &Style,
) -> Result<Option<(A, usize)>> {
    let mut terminal = Terminal::open(true)?;
    let mut previous = Vec::new();
    let header = Header::new("Archive", " ", " ");
    let mut loaded: Option<(usize, Vec<Diff>)> = None;
    let mut offset = 0usize;
    let mut focus: Option<usize> = None;
    // The difference fills the window, also on terminals without room for two panels.
    let mut zoom = false;
    let mut notice = notice;
    *cursor = (*cursor).min(view.items.len().saturating_sub(1));
    loop {
        let (height, width) = terminal.size();
        let columns = width.saturating_sub(1);
        let buttons = (view.buttons)(*cursor);
        let mut rows = header.title_rows(height, columns, style);
        rows.truncate(1);
        if height >= 9 {
            rows.extend(
                (view.flow)(columns)
                    .iter()
                    .map(|line| painted(line, columns, style)),
            );
        }
        if let Some((tone, text)) = &notice {
            rows.truncate(rows.len().max(2) - 1);
            rows.push(tone(style, &fit(text, columns)));
        }
        if height >= 7 {
            rows.push(style.brand_rule(columns));
        }
        let page = height.saturating_sub(rows.len() + 1).max(1);
        if loaded.as_ref().is_none_or(|(index, _)| index != cursor) {
            loaded = Some((
                *cursor,
                if view.items.is_empty() {
                    Vec::new()
                } else {
                    (view.load)(*cursor)
                },
            ));
            offset = 0;
        }
        let diff = loaded.as_ref().map_or(&[][..], |(_, diff)| diff.as_slice());
        let item = view.items.get(*cursor);
        let split = pane_widths(columns).map(|_| {
            let left = (columns / 3).clamp(26, 40);
            (left, columns - left - 3)
        });
        let body_width = if zoom {
            columns
        } else {
            split.map_or(columns, |(_, right)| right)
        };
        let body = render(diff, body_width, style);
        let action_rows = if zoom {
            Vec::new()
        } else {
            button::rows(&buttons, focus, body_width, style)
        };
        let reserved = if action_rows.is_empty() {
            0
        } else {
            action_rows.len() + 2
        };
        let heading = 1 + usize::from(item.is_some_and(|item| item.note.is_some()));
        let space =
            page.saturating_sub(heading + if split.is_some() || zoom { reserved } else { 0 });
        offset = offset.min(body.len().saturating_sub(space));
        let mut pane = Vec::new();
        if let Some(item) = item {
            let position = if body.len() > space {
                format!(
                    " · {}-{} of {}",
                    offset + 1,
                    (offset + space).min(body.len()),
                    body.len()
                )
            } else {
                String::new()
            };
            let name = fit(&item.title, body_width.saturating_sub(position.width()));
            pane.push(format!("{}{}", style.title(&name), style.dim(&position)));
            if let Some((tone, text)) = &item.note {
                pane.push(tone(style, &fit(text, body_width)));
            }
            pane.extend(body.iter().skip(offset).take(space).cloned());
        } else {
            pane.push(style.ok(&fit(
                &format!("{} Everything is saved and sent.", style.ok_icon()),
                body_width,
            )));
        }

        let list = |list_width: usize, room: usize| {
            let mut lines: Vec<String> = Vec::new();
            let mut selected = 0;
            let mut group = "";
            for (index, item) in view.items.iter().enumerate() {
                if item.group != group {
                    group = &item.group;
                    lines.push(style.title(&fit(group, list_width)));
                }
                let active = index == *cursor;
                let (tone, mark) = &item.mark;
                if active {
                    selected = lines.len();
                    let text = fit(&format!("> {mark} {}", item.label), list_width);
                    let gap = " ".repeat(list_width.saturating_sub(text.width()));
                    lines.push(if focus.is_none() {
                        style.focus(&format!("{text}{gap}"))
                    } else {
                        style.text(&text)
                    });
                } else {
                    let label = fit(&item.label, list_width.saturating_sub(4));
                    lines.push(format!("  {} {}", tone(style, mark), style.text(&label)));
                }
            }
            if lines.is_empty() {
                lines.push(style.dim("No changes"));
            }
            let start = (selected + 1).saturating_sub(room);
            lines.into_iter().skip(start).take(room).collect::<Vec<_>>()
        };
        if zoom {
            rows.extend(pane.into_iter().take(page));
        } else if let Some((left, _)) = split {
            pane.resize(page.saturating_sub(reserved), String::new());
            if !action_rows.is_empty() {
                pane.extend([String::new(), style.title("Actions")]);
                pane.extend(action_rows);
            }
            let list = list(left, page);
            for index in 0..page {
                rows.push(beside(
                    list.get(index).map_or("", String::as_str),
                    left,
                    pane.get(index).map_or("", String::as_str),
                    style,
                ));
            }
        } else if focus.is_some() {
            if page > action_rows.len() {
                rows.push(style.title("Actions"));
            }
            let skip = (focus.unwrap_or_default() + 1).saturating_sub(page);
            rows.extend(action_rows.into_iter().skip(skip).take(page));
        } else {
            let room = if page >= 11 { page / 2 } else { page };
            rows.extend(list(columns, room));
            if room < page {
                rows.push(style.horizontal_rule(columns));
                rows.extend(pane.into_iter().take(page - room - 1));
            }
        }
        rows.truncate(height.saturating_sub(1).max(1));
        rows.resize(height.saturating_sub(1), String::new());
        let footer = if zoom {
            "↑↓ Scroll · ← Back".to_owned()
        } else if focus.is_some() {
            "↑↓ Choose · Enter Run · ← Back".into()
        } else {
            let keys = buttons
                .iter()
                .map(|button| button.key)
                .collect::<Vec<_>>()
                .join("/");
            format!(
                "↑↓ Files · → Full difference · Enter Actions · {keys} Shortcuts · PgUp/PgDn Scroll · ← Back"
            )
        };
        rows.push(style.dim(&fit(&footer, columns)));
        rows.truncate(height);
        draw(&mut terminal.file, &mut previous, rows)?;
        let key = wait_for_key(&mut terminal, (height, width))?;
        if matches!(key, Key::Idle) {
            continue;
        }
        notice = None;
        if zoom {
            match key {
                Key::Left | Key::Cancel => zoom = false,
                Key::Up => offset = offset.saturating_sub(1),
                Key::Down => offset += 1,
                Key::PageUp => offset = offset.saturating_sub(space),
                Key::PageDown => offset += space,
                Key::Home => offset = 0,
                Key::End => offset = body.len(),
                _ => {}
            }
            continue;
        }
        if let Some(action) = button::pressed(&buttons, &key) {
            return Ok(Some((action, *cursor)));
        }
        if let Some(index) = focus {
            match key {
                Key::Left | Key::Cancel => focus = None,
                Key::Enter | Key::Right => return Ok(Some((buttons[index].action, *cursor))),
                _ => focus = Some(button::moved(index, buttons.len(), &key)),
            }
            continue;
        }
        match key {
            Key::Left | Key::Cancel => return Ok(None),
            Key::Up => *cursor = cursor.saturating_sub(1),
            Key::Down => *cursor = (*cursor + 1).min(view.items.len().saturating_sub(1)),
            Key::Home => *cursor = 0,
            Key::End => *cursor = view.items.len().saturating_sub(1),
            Key::PageUp => offset = offset.saturating_sub(space),
            Key::PageDown => offset += space,
            Key::Right if item.is_some() => {
                zoom = true;
                offset = 0;
            }
            Key::Enter if !buttons.is_empty() => focus = Some(button::first(&buttons)),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_diff_keeps_both_line_numbers() {
        let diff = parse(
            "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -12,3 +12,3 @@ x\n one\n-old\n+new\n+more\n@@ -40 +41 @@\n-a\n+b\n",
        );
        assert_eq!(
            diff,
            [
                Diff::Same(12, 12, "one".into()),
                Diff::Removed(13, "old".into()),
                Diff::Added(13, "new".into()),
                Diff::Added(14, "more".into()),
                Diff::Gap,
                Diff::Removed(40, "a".into()),
                Diff::Added(41, "b".into()),
            ]
        );
        assert!(matches!(
            parse("Binary files a/x and b/x differ\n")[..],
            [Diff::Note(_)]
        ));
    }

    #[test]
    fn long_lines_wrap_without_losing_indentation() {
        assert_eq!(chunks("  abcdef", 4), ["  ab", "cdef"]);
        assert_eq!(chunks("one two three", 8), ["one two ", "three"]);
        assert_eq!(chunks("", 4), [""]);
    }
}
