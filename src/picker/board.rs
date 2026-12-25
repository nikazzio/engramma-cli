//! Dashboard: the tree on the left, facts on the right and the commands in the bar.
use super::{
    Button, Header, Key, Line, Terminal, button, fit,
    frame::{Areas, Body, Focus, bar, scroll, window},
    layout::{Pane, pane_rows, pane_widths, target_line},
    wait_for_key,
};
use crate::{Result, archive_overview::counters, report, style::Style};
use std::collections::BTreeSet;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Archive,
    Local,
    Workspace,
    Repository,
    Tool,
}

pub(crate) struct Row<T> {
    pub label: String,
    pub location: Option<(String, Option<String>)>,
    pub badges: Vec<Line>,
    pub panes: Vec<Pane>,
    /// The tall header already shows the first panel.
    pub in_header: bool,
    pub actions: Vec<Button<Action>>,
    pub suggestion: Option<(Action, String)>,
    pub target: T,
    pub kind: Kind,
}

impl<T> Row<T> {
    pub fn mark_suggestion(&mut self) {
        for button in &mut self.actions {
            button.reason = self
                .suggestion
                .as_ref()
                .filter(|(action, _)| *action == button.action)
                .map(|(_, reason)| reason.clone());
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub cursor: usize,
    pub expanded: BTreeSet<String>,
    pub notice: Option<Line>,
    filter: Option<String>,
}

impl State {
    pub fn visible<T>(&self, row: &Row<T>) -> bool {
        row.kind == Kind::Workspace
            || row
                .location
                .as_ref()
                .is_none_or(|(n, _)| self.expanded.contains(n))
    }

    /// Moves to a row by its place in the tree, opening its workspace.
    pub fn reveal<T>(&mut self, rows: &[Row<T>], location: &(String, Option<String>)) {
        self.filter = None;
        if location.1.is_some() {
            self.expanded.insert(location.0.clone());
        }
        self.cursor = rows
            .iter()
            .filter(|row| self.visible(row))
            .position(|row| row.location.as_ref() == Some(location))
            .unwrap_or_default();
    }
}

/// Local Git facts for one checkout, sent by the background scan.
pub(crate) struct Update {
    pub index: usize,
    /// Rows that add this checkout to their own totals.
    pub parents: Vec<usize>,
    pub lines: Vec<Line>,
    pub changed: usize,
    pub ahead: usize,
    pub behind: usize,
    pub attention: bool,
    /// Suggested command for the row, when nothing else is suggested.
    pub advice: Option<(Action, String)>,
}

#[derive(Default)]
struct Diagnostic {
    lines: Vec<Line>,
    scanned: bool,
    changed: usize,
    ahead: usize,
    behind: usize,
    warnings: usize,
    advice: Option<(Action, String)>,
}

impl Diagnostic {
    fn apply(rows: &mut [Self], update: Update) {
        for index in update.parents.into_iter().chain([update.index]) {
            let row = &mut rows[index];
            row.scanned = true;
            row.changed += update.changed;
            row.ahead += update.ahead;
            row.behind += update.behind;
            row.warnings += usize::from(update.attention);
        }
        let row = &mut rows[update.index];
        row.lines = update.lines;
        row.advice = update.advice;
    }

    fn badges(&self, kind: Kind, style: &Style) -> Vec<Line> {
        let mut badges = counters(self.changed, self.ahead, self.behind, style);
        if self.warnings > 0 {
            let icon = style.warning_icon();
            badges.push((
                Style::warn,
                if kind == Kind::Repository {
                    format!("{icon} Check")
                } else {
                    format!("{icon}{}", self.warnings)
                },
            ));
        }
        if badges.is_empty() && self.scanned {
            badges.push((Style::ok, style.ok_icon().into()));
        }
        badges
    }

    fn suggestion(&self, kind: Kind) -> Option<(Action, String)> {
        if kind != Kind::Repository {
            self.advice.clone()
        } else if self.warnings > 0 {
            Some((Action::Check, "needs attention".into()))
        } else {
            (self.behind > 0).then(|| {
                (
                    Action::Sync,
                    format!("{} to receive", report::plural(self.behind, "commit")),
                )
            })
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Action {
    Rescan,
    Refresh,
    Review,
    Open,
    Check,
    Sync,
    NewWorkspace,
    AddRepository,
    Help,
}

fn legend(style: &Style) -> String {
    format!(
        "{} changed   {} to send   {} to receive   {} attention   {} not here   {} clean",
        style.present(),
        style.ahead(),
        style.behind(),
        style.warning_icon(),
        style.absent(),
        style.ok_icon()
    )
}

/// The label keeps its place and the badges line up on the right edge.
fn tree_row(label: &str, badges: &[Line], width: usize, focused: bool, style: &Style) -> String {
    let marks = badges
        .iter()
        .map(|(_, text)| text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let marks = fit(&marks, width.saturating_sub(8));
    let room = width.saturating_sub(marks.width() + usize::from(!marks.is_empty()));
    let label = fit(label, room);
    let gap = " ".repeat(width.saturating_sub(label.width() + marks.width()));
    if focused {
        return style.focus(&format!("{label}{gap}{marks}"));
    }
    let complete = badges
        .iter()
        .map(|(_, text)| text.width() + 1)
        .sum::<usize>()
        == marks.width() + 1;
    let marks = if complete {
        badges
            .iter()
            .map(|(tone, text)| tone(style, text))
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        style.text(&marks)
    };
    format!("{}{gap}{marks}", style.text(&label))
}

pub(crate) fn select<'a, T>(
    inventory: &str,
    items: &'a mut [Row<T>],
    state: &mut State,
    style: &Style,
    scan: std::sync::mpsc::Receiver<Update>,
) -> Result<Option<(Action, &'a T)>> {
    let mut terminal = Terminal::open(true)?;
    let mut previous = Vec::new();
    let mut header = Header::new("Dashboard", " ", " ");
    let title = header.title.clone();
    let mut diagnostics: Vec<_> = items.iter().map(|_| Diagnostic::default()).collect();
    let mut scanning = true;
    let mut quitting = false;
    let mut focus = Focus::List;
    let mut offset = 0usize;
    let (action, index) = loop {
        let (height, width) = terminal.size();
        let columns = width.saturating_sub(1);
        while scanning {
            match scan.try_recv() {
                Ok(update) => {
                    let index = update.index;
                    Diagnostic::apply(&mut diagnostics, update);
                    let row = &mut items[index];
                    // What the archive says about a workspace comes before its programs.
                    let open = row.kind == Kind::Repository || row.suggestion.is_none();
                    if open && let Some(suggestion) = diagnostics[index].suggestion(row.kind) {
                        row.suggestion = Some(suggestion);
                        row.mark_suggestion();
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => scanning = false,
            }
        }
        let widths = pane_widths(columns);
        let split = widths.is_some();
        let right = widths.map_or(columns, |(_, right)| right);
        let left = widths.map_or(columns, |(left, _)| left);
        let query = state.filter.as_deref().unwrap_or("").to_lowercase();
        let matches = items
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                if query.is_empty() {
                    state.visible(row)
                } else {
                    row.label.to_lowercase().contains(&query)
                }
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        let count = matches.len();
        state.cursor = state.cursor.min(count.saturating_sub(1));
        let selected = matches
            .get(state.cursor)
            .map(|&index| (index, &items[index]));
        let location = selected
            .and_then(|(_, row)| row.location.as_ref())
            .map(|(name, repo)| (name.as_str(), repo.as_deref()));
        header.title = match location {
            Some((name, Some(repo))) => format!("{title} › {name} › {repo}"),
            Some((name, None)) => format!("{title} › {name}"),
            None => title.clone(),
        };

        let mut rows = header.title_rows(height, columns, style);
        if height >= 8 {
            // Without a side panel this line names the target of every shortcut.
            rows.push(match (location, &state.notice) {
                (Some((name, repo)), None) if header.title.width() + 2 > columns => {
                    target_line(name, repo, columns, style)
                }
                (_, Some((tone, text))) => tone(style, &fit(text, columns)),
                _ if scanning => {
                    style.dim(&fit(&format!("{inventory} · Scanning local Git…"), columns))
                }
                _ => style.dim(&fit(inventory, columns)),
            });
        }
        if height >= 7 {
            rows.push(style.brand_rule(columns));
        }
        let commands = bar(
            selected.map_or(&[][..], |(_, row)| row.actions.as_slice()),
            focus,
            height,
            columns,
            style,
        );
        let show_legend = height >= 26 && columns >= 75;
        let page = height
            .saturating_sub(rows.len() + commands.len() + 1 + usize::from(show_legend))
            .max(1);

        let mut list: Vec<String> = Vec::new();
        {
            let filtering = state.filter.is_some();
            let status = match &state.filter {
                Some(filter) => Some(format!("/ {filter} · {count} matches")),
                None if count > page => {
                    let room = page.saturating_sub(1).max(1);
                    let start = (state.cursor + 1).saturating_sub(room);
                    Some(format!(
                        "{}-{} of {count}",
                        start + 1,
                        (start + room).min(count)
                    ))
                }
                None => None,
            };
            if let Some(status) = &status
                && page > 1
            {
                list.push(style.title(&fit(status, left)));
            }
            let room = page - list.len();
            let start = (state.cursor + 1).saturating_sub(room);
            // Blank lines separate the archive, the tree and the tools when they fit.
            let groups = |position: usize| {
                let row = &items[matches[position]];
                position > 0
                    && ((row.kind == Kind::Tool && items[matches[position - 1]].kind != Kind::Tool)
                        || row.kind == Kind::Local)
            };
            let spaced = !filtering
                && count + (0..count).filter(|&position| groups(position)).count() <= room;
            for (position, &index) in matches.iter().enumerate().skip(start).take(room) {
                let row = &items[index];
                if spaced && groups(position) {
                    list.push(String::new());
                }
                let active = position == state.cursor;
                let prefix = match &row.location {
                    Some((name, _)) if row.kind == Kind::Workspace => {
                        match (state.expanded.contains(name), style.ascii_icons()) {
                            (true, false) => "▾ ",
                            (false, false) => "▸ ",
                            (true, true) => "- ",
                            (false, true) => "+ ",
                        }
                    }
                    Some(_) if style.ascii_icons() => "  | ",
                    Some((name, _))
                        if matches.get(position + 1).is_none_or(|&next| {
                            let next = &items[next];
                            next.kind != Kind::Repository
                                || next.location.as_ref().map(|l| &l.0) != Some(name)
                        }) =>
                    {
                        "  └ "
                    }
                    Some(_) => "  ├ ",
                    None => "",
                };
                let mut badges = row.badges.clone();
                badges.extend(diagnostics[index].badges(row.kind, style));
                list.push(tree_row(
                    &format!("{prefix}{} {}", if active { ">" } else { " " }, row.label),
                    &badges,
                    left,
                    active && focus == Focus::List,
                    style,
                ));
            }
            if count == 0 {
                list.push(style.text(&fit("No matches", left)));
            }
        }

        let mut title = None;
        let mut body = Vec::new();
        if let Some((index, row)) = selected {
            // Local Git facts follow the path, before notes and past runs.
            let mut panes = row.panes.clone();
            if row.in_header && header.tall(height, columns) {
                panes.remove(0);
            }
            if let Some(first) = panes.first_mut() {
                if !diagnostics[index].lines.is_empty() {
                    first
                        .lines
                        .splice(1..1, diagnostics[index].lines.iter().cloned());
                }
                title = Some(std::mem::take(&mut first.title));
            }
            body = pane_rows(&panes, right, style);
        }
        let areas = Areas {
            detail: selected.is_some() && (!split || body.len() >= page),
            actions: selected.map_or(0, |(_, row)| row.actions.len()),
            first_action: selected.map_or(0, |(_, row)| button::first(&row.actions)),
        };
        if focus == Focus::Detail && !areas.detail {
            focus = Focus::List;
        }
        let detail = window(title, &body, &mut offset, page, right, focus, style);
        Body {
            list,
            detail,
            split: widths,
            focus,
            page,
            style,
        }
        .render(&mut rows);
        rows.extend(commands);
        if show_legend {
            rows.push(style.dim(&fit(&legend(style), columns)));
        }

        let footer = if quitting {
            "Quit Engramma?  Esc again to quit · Any other key stays".to_owned()
        } else if focus != Focus::List {
            areas.hint(focus).into()
        } else if state.filter.is_some() {
            format!("{} · Esc Clear filter", areas.hint(focus))
        } else if areas.actions == 0 {
            "Enter Open · / Find · ? Help · Esc Quit".into()
        } else {
            format!(
                "↑↓ Move · {} · Esc Quit · ←→ Tree · / Find · f Refresh · r Rescan · ? Help · n New workspace",
                areas.hint(focus)
            )
        };
        let footer = fit(&footer, columns);
        terminal.draw_frame(
            &mut previous,
            rows,
            height,
            if quitting {
                style.warn(&footer)
            } else {
                style.dim(&footer)
            },
        )?;
        let key = if scanning {
            terminal.key()?
        } else {
            wait_for_key(&mut terminal, (height, width))?
        };
        if matches!(key, Key::Idle) {
            continue;
        }
        state.notice = None;
        if quitting {
            if matches!(key, Key::Cancel) {
                return Ok(None);
            }
            quitting = false;
            continue;
        }
        if let (Focus::Actions(action), Key::Enter, Some((index, row))) = (focus, &key, selected) {
            break (row.actions[action].action, index);
        }
        if focus != Focus::List {
            if let Some((index, row)) = selected
                && let Some(action) = button::pressed(&row.actions, &key)
            {
                break (action, index);
            }
            if !areas.travel(&mut focus, &key) && focus == Focus::Detail {
                scroll(&mut offset, page, &key);
            }
            continue;
        }
        offset = 0;
        let workspace = selected.is_some_and(|(_, row)| row.kind == Kind::Workspace);
        let tool = selected.is_some_and(|(_, row)| row.actions.is_empty());
        // Right opens a branch first and moves to the next area otherwise.
        if !(matches!(key, Key::Right) && (workspace || tool)) && areas.travel(&mut focus, &key) {
            continue;
        }
        match key {
            Key::Cancel | Key::Left | Key::Clear if state.filter.is_some() => {
                if let Some((index, row)) = selected {
                    if row.kind != Kind::Workspace
                        && let Some((n, _)) = &row.location
                    {
                        state.expanded.insert(n.clone());
                    }
                    state.cursor = items[..index].iter().filter(|r| state.visible(r)).count();
                }
                state.filter = None;
            }
            Key::Left => {
                if let Some((name, _)) = location {
                    if selected.is_some_and(|(_, row)| row.kind == Kind::Workspace) {
                        state.expanded.remove(name);
                    } else if let Some(position) = matches.iter().position(|&index| {
                        items[index].kind == Kind::Workspace
                            && items[index]
                                .location
                                .as_ref()
                                .is_some_and(|(n, _)| n == name)
                    }) {
                        state.cursor = position;
                    }
                }
            }
            Key::Cancel => quitting = true,
            Key::Up => state.cursor = state.cursor.saturating_sub(1),
            Key::Down => state.cursor += 1,
            Key::Home => state.cursor = 0,
            Key::End => state.cursor = count.saturating_sub(1),
            Key::PageDown => state.cursor += page,
            Key::PageUp => state.cursor = state.cursor.saturating_sub(page),
            Key::Backspace => {
                if let Some(filter) = &mut state.filter {
                    filter.pop();
                    state.cursor = 0;
                }
            }
            Key::Text(ch) if state.filter.is_some() => {
                state.filter.as_mut().unwrap().push(ch);
                state.cursor = 0;
            }
            Key::Text('/') => state.filter = Some(String::new()),
            _ => {
                let Some((index, row)) = selected else {
                    continue;
                };
                match key {
                    Key::Right | Key::Enter if row.kind == Kind::Workspace => {
                        if let Some((name, _)) = &row.location {
                            let opened = state.expanded.insert(name.clone());
                            if state.filter.take().is_some() {
                                state.cursor =
                                    items[..index].iter().filter(|r| state.visible(r)).count();
                            } else if !opened && matches!(key, Key::Enter) {
                                state.expanded.remove(name);
                            } else if !opened {
                                state.cursor += 1;
                            }
                        }
                    }
                    Key::Enter | Key::Right if row.actions.is_empty() => {
                        break (Action::Open, index);
                    }
                    Key::Enter => {
                        state.notice = Some((
                            Style::text,
                            "Enter runs a command from the bar. Press Tab to reach it.".into(),
                        ));
                    }
                    Key::Text('r') => break (Action::Rescan, index),
                    Key::Text('f') if items[0].kind == Kind::Archive => {
                        break (Action::Refresh, index);
                    }
                    Key::Text('n') if items[0].kind == Kind::Archive => {
                        break (Action::NewWorkspace, index);
                    }
                    Key::Help => break (Action::Help, index),
                    _ => {
                        if let Some(action) = button::pressed(&row.actions, &key) {
                            break (action, index);
                        }
                    }
                }
            }
        }
    };
    Ok(Some((action, &items[index].target)))
}

/// Facts share one label column in every panel.
pub(crate) fn fact(label: &str, line: Line) -> Line {
    (line.0, format!("{label:<9}{}", line.1))
}

pub(crate) fn count_line(changed: usize, ahead: usize, behind: usize, style: &Style) -> String {
    let changes = if changed == 0 {
        "clean".into()
    } else {
        format!(
            "{} {}",
            style.present(),
            report::plural(changed, "local change")
        )
    };
    let mut line = changes;
    if ahead > 0 {
        line.push_str(&format!(" · {} {ahead} to send", style.ahead()));
    }
    if behind > 0 {
        line.push_str(&format!(" · {} {behind} to receive", style.behind()));
    }
    line
}
