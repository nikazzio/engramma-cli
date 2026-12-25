//! Archive review: files on the left, the selected difference on the right.
use super::{
    Button, Header, Key, Line, Terminal, button, draw, fit,
    frame::{Areas, Body, Focus, bar, scroll, window},
    layout::{beside, list_row, painted, pane_widths},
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

fn render(diff: &[Diff], width: usize, (before, now): (&str, &str), style: &Style) -> Vec<String> {
    let mut rows = Vec::new();
    // New and deleted files have one side only, so they use the whole width.
    let compared = diff.iter().any(|line| matches!(line, Diff::Same(..)))
        || (diff.iter().any(|line| matches!(line, Diff::Removed(..)))
            && diff.iter().any(|line| matches!(line, Diff::Added(..))));
    let columns = (compared && width >= SIDE_BY_SIDE).then(|| (width - 3) / 2);
    let mut index = 0;
    if let Some(column) = columns {
        rows.push(beside(
            &style.title(&format!("     {before}")),
            column,
            &style.title(&format!("     {now}")),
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

pub(crate) struct Review<'a, A> {
    pub(crate) title: &'a str,
    pub(crate) hint: &'a str,
    /// Shown when there is nothing to compare.
    pub(crate) empty: &'a str,
    /// Names of the left and right versions.
    pub(crate) sides: (&'a str, &'a str),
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
    let header = Header::new(view.title, " ", " ");
    let mut loaded: Option<(usize, Vec<Diff>)> = None;
    let mut offset = 0usize;
    let mut focus = Focus::List;
    let mut notice = notice;
    *cursor = (*cursor).min(view.items.len().saturating_sub(1));
    loop {
        let size @ (height, width) = terminal.size();
        let columns = width.saturating_sub(1);
        let buttons = (view.buttons)(*cursor);
        let mut rows = header.title_rows(height, columns, style);
        if height >= 9 && !header.tall(height, columns) {
            rows.extend(
                (view.flow)(columns)
                    .iter()
                    .map(|line| painted(line, columns, style)),
            );
        }
        let (tone, text) = notice.clone().unwrap_or((Style::dim, view.hint.into()));
        rows.push(tone(style, &fit(&text, columns)));
        if height >= 7 {
            rows.push(style.brand_rule(columns));
        }
        let commands = bar(&buttons, focus, height, columns, style);
        let page = height
            .saturating_sub(rows.len() + commands.len() + 1)
            .max(1);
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
        let left = split.map_or(columns, |(left, _)| left);
        let right = split.map_or(columns, |(_, right)| right);
        let mut body = Vec::new();
        if let Some((tone, text)) = item.and_then(|item| item.note.as_ref()) {
            body.push(tone(style, &fit(text, right)));
        }
        if item.is_some() {
            body.extend(render(diff, right, view.sides, style));
        }
        let title = item.map_or_else(
            || format!("{} {}", style.ok_icon(), view.empty),
            |item| item.title.clone(),
        );

        let mut list: Vec<String> = Vec::new();
        let mut selected = 0;
        let mut group = "";
        for (index, item) in view.items.iter().enumerate() {
            if item.group != group {
                group = &item.group;
                list.push(style.title(&fit(group, left)));
            }
            if index == *cursor {
                selected = list.len();
            }
            list.push(list_row(
                &item.mark,
                &item.label,
                left,
                index == *cursor,
                focus == Focus::List,
                style,
            ));
        }
        if list.is_empty() {
            list.push(style.dim("No changes"));
        }
        let start = (selected + 1).saturating_sub(page);
        let list = list.into_iter().skip(start).take(page).collect();

        let areas = Areas {
            detail: item.is_some() && (split.is_none() || body.len() >= page),
            actions: buttons.len(),
            first_action: button::first(&buttons),
        };
        if focus == Focus::Detail && !areas.detail {
            focus = Focus::List;
        }
        let detail = window(Some(title), &body, &mut offset, page, right, focus, style);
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
        let footer = if focus == Focus::List {
            format!(
                "↑↓ Files · {} · PgUp/PgDn Scroll · ← Back",
                areas.hint(focus)
            )
        } else {
            areas.hint(focus).into()
        };
        rows.push(style.dim(&fit(&footer, columns)));
        rows.truncate(height);
        draw(&mut terminal.file, &mut previous, rows)?;
        let key = wait_for_key(&mut terminal, size)?;
        if matches!(key, Key::Idle) {
            continue;
        }
        notice = None;
        if let Some(action) = button::pressed(&buttons, &key) {
            return Ok(Some((action, *cursor)));
        }
        if let (Focus::Actions(index), Key::Enter) = (focus, &key) {
            return Ok(Some((buttons[index].action, *cursor)));
        }
        if areas.travel(&mut focus, &key) {
            continue;
        }
        if focus == Focus::Detail {
            scroll(&mut offset, page, &key);
            continue;
        }
        let last = view.items.len().saturating_sub(1);
        match key {
            Key::Left | Key::Cancel => return Ok(None),
            Key::Up => *cursor = cursor.saturating_sub(1),
            Key::Down => *cursor = (*cursor + 1).min(last),
            Key::Home => *cursor = 0,
            Key::End => *cursor = last,
            Key::PageUp | Key::PageDown => scroll(&mut offset, page, &key),
            Key::Enter => {
                notice = Some((
                    Style::text,
                    "Enter runs a command from the bar. Press Tab to reach it.".into(),
                ));
            }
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
