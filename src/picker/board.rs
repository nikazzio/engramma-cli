//! Dashboard: the tree on the left, facts on the right and the commands in the bar.
mod dividers;
use super::terminal::Mouse;
pub(super) use dividers::Columns;
pub(crate) mod overview;
use super::{
    Button, Header, Key, Line, SelectionState, Terminal, button, choose, fit,
    frame::{Areas, Body, Focus, bar, scroll, window},
    layout::{Pane, pane_rows_with, pane_widths, target_line},
    wait_for_key,
};
use crate::{Result, archive_overview::counters, report, style::Style};
use overview::{Cause, Issue, Response};
use std::collections::BTreeSet;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Overview,
    Archive,
    Local,
    /// The part of the archive that every computer uses, beside the workspaces.
    Shared,
    Workspace,
    Repository,
    Tool,
}

pub(crate) struct Row<T> {
    pub label: String,
    pub issues: Vec<Issue>,
    pub location: Option<(String, Option<String>)>,
    pub badges: Vec<Line>,
    /// Target and warnings first, then the state.
    pub panes: Vec<Pane>,
    /// Sections after the others, each shown only when it fits without scrolling.
    pub optional: Vec<Pane>,
    /// The tall header already shows the first panel.
    pub in_header: bool,
    pub actions: Vec<Button<Action>>,
    pub suggestion: Option<(Action, String)>,
    pub target: T,
    pub kind: Kind,
}

impl<T> Row<T> {
    /// Target of the row in a sentence, empty for the whole computer.
    pub(crate) fn place(&self) -> String {
        match (&self.location, self.kind) {
            (Some((name, Some(repo))), _) => format!("{name}/{repo}"),
            (Some((name, None)), _) => name.clone(),
            (None, Kind::Local) => String::new(),
            (None, _) => self.label.to_lowercase(),
        }
    }

    fn observe(&mut self, update: &Update) {
        if self.kind == Kind::Local {
            return;
        }
        if let Some(context) = update.context {
            self.issues.push(Issue::context(context));
        }
        let failed = update
            .remote
            .is_some_and(crate::check_state::History::failed);
        if failed {
            let label = if update.behind == 0 {
                "Remote check failed".to_owned()
            } else {
                format!(
                    "Check failed · {} to receive",
                    report::plural(update.behind, "commit")
                )
            };
            self.issues
                .push(Issue::new(Cause::RemoteFailure, label).with_remote(update.remote));
        } else if let Some(reason) = &update.attention {
            let issue = match &update.advice {
                Some((Action::Repair, label)) => Issue::new(Cause::Address, label),
                Some((Action::Sync, _)) => Issue::new(Cause::Programs, reason),
                _ => Issue::new(Cause::Blocked, reason),
            };
            self.issues.push(issue);
        }
        if update.behind > 0 && !failed {
            self.issues.push(
                Issue::new(
                    Cause::Incoming,
                    format!("{} to receive", report::plural(update.behind, "commit")),
                )
                .with_remote(update.remote),
            );
        }
        if update.changed + update.ahead > 0 {
            let mut parts = Vec::new();
            if update.changed > 0 {
                parts.push(report::plural(update.changed, "modified file"));
            }
            if update.ahead > 0 {
                parts.push(report::plural(update.ahead, "local commit"));
            }
            self.issues.push(Issue::new(
                if update.changed > 0 {
                    Cause::Code
                } else {
                    Cause::Unpublished
                },
                parts.join(" · "),
            ));
        }
    }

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

pub(super) fn split_widths(columns: usize) -> Option<(usize, usize)> {
    pane_widths(columns)?;
    let left = (columns / 3).clamp(34, 46);
    Some((left, columns - left - 3))
}

fn section(label: &str, width: usize, style: &Style) -> String {
    let name = fit(&format!(" {label} "), width);
    format!(
        "{}{}",
        style.title(&name),
        style.horizontal_rule(width.saturating_sub(name.width()))
    )
}

#[derive(Clone)]
pub(crate) enum ArchiveSelection {
    Area(String),
    Branch,
}

/// Keep the dashboard visible during checks and syncs at the same width.
#[derive(Clone, Default)]
pub(crate) struct Tree {
    pub(crate) width: usize,
    rows: Vec<String>,
    slots: Vec<Slot>,
    cache: std::collections::BTreeMap<String, Update>,
    pub(super) facts: Vec<String>,
    pub(super) triple: bool,
    pub(super) panes: (usize, usize),
    pub archive_selection: Option<ArchiveSelection>,
    selected: usize,
}

#[derive(Clone)]
struct Slot {
    index: usize,
    kind: Kind,
    place: String,
    label: String,
}

impl Tree {
    pub fn cached<T>(&self, row: &Row<T>) -> Option<Update> {
        self.cache.get(&row.place()).cloned()
    }

    /// Replace the badges without moving the cursor or reopening collapsed workspaces.
    pub fn refresh<T>(
        &mut self,
        items: &[Row<T>],
        updates: impl Iterator<Item = Update>,
        style: &Style,
    ) {
        if self.width == 0 {
            return;
        }
        let width = self.panes.0;
        let mut diagnostics: Vec<_> = items.iter().map(|_| Diagnostic::default()).collect();
        for update in updates {
            let place = items[update.index].place();
            self.cache.insert(place.clone(), update.clone());
            Diagnostic::apply(&mut diagnostics, update, &place, style);
        }
        for slot in &self.slots {
            if let Some((index, row)) = items
                .iter()
                .enumerate()
                .find(|(_, row)| row.kind == slot.kind && row.place() == slot.place)
            {
                let badges = diagnostics[index].combined(row, style);
                self.rows[slot.index] = tree_row(
                    &slot.label,
                    &badges,
                    width,
                    slot.index == self.selected,
                    slot.kind,
                    style,
                );
            }
        }
    }

    /// Reserve a dashboard column only when the two working panes still fit.
    pub(super) fn sidebar(
        tree: Option<&Self>,
        columns: usize,
        page: usize,
    ) -> Option<(&Self, usize)> {
        let tree = tree.filter(|tree| tree.width == columns && columns >= 109 && page >= 4)?;
        Some((tree, tree.panes.0))
    }

    pub(super) fn beside(
        &self,
        width: usize,
        panel: &[String],
        page: usize,
        style: &Style,
    ) -> Vec<String> {
        let tree = self.visible(page);
        (0..page)
            .map(|i| {
                super::layout::beside(
                    tree.get(i).map_or("", String::as_str),
                    width,
                    panel.get(i).map_or("", String::as_str),
                    style,
                )
            })
            .collect()
    }

    /// A check can have fewer rows than the dashboard, especially after resizing.
    pub(super) fn visible(&self, page: usize) -> Vec<String> {
        let start = (self.selected + 1).saturating_sub(page);
        self.rows.iter().skip(start).take(page).cloned().collect()
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub cursor: usize,
    pub tree: Tree,
    pub expanded: BTreeSet<String>,
    pub notice: Option<Line>,
    filter: Option<String>,
    tree_top: usize,
    overview: overview::Overview,
}

impl State {
    pub fn open_overview(&mut self) {
        self.overview.active = true;
    }
    pub fn visible<T>(&self, row: &Row<T>) -> bool {
        row.kind == Kind::Workspace
            || row
                .location
                .as_ref()
                .is_none_or(|(n, _)| self.expanded.contains(n))
    }

    fn expand_all<T>(&mut self, rows: &[Row<T>], index: usize, expand: bool) {
        self.expanded.clear();
        if expand {
            self.expanded.extend(
                rows.iter()
                    .filter_map(|row| row.location.as_ref().map(|(name, _)| name.clone())),
            );
        }
        let selected = &rows[index];
        let index = if !expand && selected.kind == Kind::Repository {
            rows[..index]
                .iter()
                .rposition(|row| {
                    row.kind == Kind::Workspace
                        && row.location.as_ref().map(|l| &l.0)
                            == selected.location.as_ref().map(|l| &l.0)
                })
                .unwrap_or(index)
        } else {
            index
        };
        self.cursor = rows[..index].iter().filter(|row| self.visible(row)).count();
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
#[derive(Clone)]
pub(crate) struct Update {
    pub index: usize,
    /// Rows that add this checkout to their own totals.
    pub parents: Vec<usize>,
    pub lines: Vec<Line>,
    pub changed: usize,
    pub ahead: usize,
    pub behind: usize,
    pub remote: Option<crate::check_state::History>,
    pub context: Option<crate::check_state::Context>,
    /// Why the row needs attention.
    pub attention: Option<String>,
    /// Suggested command for the row, when nothing else is suggested.
    pub advice: Option<(Action, String)>,
}

#[derive(Default)]
struct Diagnostic {
    remote: Option<crate::check_state::History>,
    lines: Vec<Line>,
    scanned: bool,
    changed: usize,
    ahead: usize,
    behind: usize,
    /// What needs attention in the row and in the rows it adds up.
    warnings: Vec<String>,
    changes: Vec<Line>,
    advice: Option<(Action, String)>,
}

impl Diagnostic {
    fn apply(rows: &mut [Self], update: Update, place: &str, style: &Style) {
        let warnings = update
            .attention
            .into_iter()
            .chain(update.context.map(|context| {
                format!(
                    "{} · checked {}",
                    context.label(),
                    crate::status::age(context.checked)
                )
            }))
            .map(|reason| match place {
                "" => reason,
                _ => format!("{place} · {reason}"),
            })
            .collect::<Vec<_>>();
        for index in update.parents.into_iter().chain([update.index]) {
            let row = &mut rows[index];
            row.scanned = true;
            row.changed += update.changed;
            row.ahead += update.ahead;
            row.behind += update.behind;
            row.warnings.extend(warnings.iter().cloned());
            if index != update.index && update.changed + update.ahead + update.behind > 0 {
                let counts = count_line(update.changed, update.ahead, update.behind, style);
                row.changes
                    .push((Style::text, format!("{place} · {counts}")));
            }
        }
        let row = &mut rows[update.index];
        row.remote = update.remote;
        row.lines = update.lines;
        row.advice = update.advice;
    }

    fn combined<T>(&self, row: &Row<T>, style: &Style) -> Vec<Line> {
        let mut badges = row.badges.clone();
        let scan = self.badges(row.kind, style);
        if badges.is_empty() || !scan.iter().any(|(_, mark)| mark == style.ok_icon()) {
            badges.extend(
                scan.into_iter()
                    .filter(|(_, mark)| !row.badges.iter().any(|(_, old)| old == mark)),
            );
        }
        badges
    }

    fn badges(&self, kind: Kind, style: &Style) -> Vec<Line> {
        let mut badges = counters(self.changed, self.ahead, self.behind, style);
        if !self.warnings.is_empty() {
            let icon = style.warning_icon();
            badges.push((
                Style::warn,
                if kind == Kind::Repository {
                    format!("{icon} Check")
                } else {
                    format!("{icon}{}", self.warnings.len())
                },
            ));
        }
        if badges.is_empty() && self.scanned {
            badges.push((Style::dim, style.ok_icon().into()));
        }
        badges
    }

    fn suggestion(&self, kind: Kind) -> Option<(Action, String)> {
        if kind == Kind::Workspace && !self.warnings.is_empty() {
            Some((Action::Check, "review the affected repositories".into()))
        } else if kind != Kind::Repository {
            self.advice.clone()
        } else if !self.warnings.is_empty() {
            Some((Action::Check, "verify this checkout before syncing".into()))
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
    Repair,
    Rescan,
    Refresh,
    Review,
    Open,
    Check,
    LastCheck,
    Sync,
    NewWorkspace,
    AddRepository,
    Help,
}

/// The commands of the selected row, then those of the whole app, each with the row
/// that runs it. They come from the same buttons and rows as the screen.
fn all_commands<T>(rows: &[Row<T>], selected: Option<usize>) -> Vec<(String, Action, usize)> {
    let whole =
        (0..rows.len()).filter(|&index| Some(index) != selected && rows[index].location.is_none());
    let mut commands = Vec::new();
    for index in selected.into_iter().chain(whole) {
        let row = &rows[index];
        if row.actions.is_empty() {
            commands.push((row.label.clone(), Action::Open, index));
        }
        let place = row.place();
        commands.extend(row.actions.iter().map(|button| {
            let label = &button.label;
            let label = match button.action {
                _ if place.is_empty() => label.clone(),
                Action::Sync | Action::Check => format!("{label} {place}"),
                _ => format!("{label} · {place}"),
            };
            (label, button.action, index)
        }));
    }
    commands.push((
        "Scan local checkouts again".into(),
        Action::Rescan,
        selected.unwrap_or_default(),
    ));
    commands
}

// Short local reads finish before a progress indicator would be useful.
fn loading_indicator(elapsed: std::time::Duration, style: &Style) -> Option<char> {
    let frame = elapsed.as_millis() / 150;
    (frame > 0).then(|| crate::activity::spinner(style, frame as usize))
}

fn local_scan(warnings: &[String], scanning: bool, style: &Style) -> Pane {
    let title = if scanning {
        String::new()
    } else {
        "Local scan".into()
    };
    let lines = match (warnings, scanning) {
        ([], true) => Vec::new(),
        ([], false) => vec![(
            Style::ok as super::TextStyle,
            format!("{} No checkout or program issues", style.ok_icon()),
        )],
        _ => warnings
            .iter()
            .map(|warning| {
                (
                    Style::warn as super::TextStyle,
                    format!("{} {warning}", style.warning_icon()),
                )
            })
            .collect(),
    };
    Pane { title, lines }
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

/// Use space and short rules to separate facts, decisions and run history.
fn dashboard_rows(panes: &[Pane], width: usize, style: &Style) -> Vec<String> {
    pane_rows_with(panes, width, style, |name| {
        let room = width.saturating_sub(name.width());
        if room < 4 {
            return style.cyan(name);
        }
        format!(
            "{} {}",
            style.cyan(name),
            style.horizontal_rule((room - 1).min(12))
        )
    })
}

/// The label keeps its place and the badges line up on the right edge.
fn tree_row(
    label: &str,
    badges: &[Line],
    width: usize,
    focused: bool,
    kind: Kind,
    style: &Style,
) -> String {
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
    let label = match kind {
        Kind::Workspace => {
            if let Some((arrow, name)) = label.split_once(' ') {
                format!("{} {}", style.cyan(arrow), style.bold(name))
            } else {
                style.bold(&label)
            }
        }
        Kind::Repository | Kind::Shared => {
            if let Some((branch, name)) = label.split_once(' ') {
                format!("{} {}", style.rule(branch), style.text(name))
            } else {
                style.text(&label)
            }
        }
        Kind::Local | Kind::Archive => style.bold(&label),
        _ => style.text(&label),
    };
    format!("{label}{gap}{marks}")
}

pub(crate) fn select<'a, T>(
    inventory: &str,
    items: &'a mut [Row<T>],
    state: &mut State,
    style: &Style,
    scan: std::sync::mpsc::Receiver<Update>,
    layout: &str,
    load: impl Fn(&T) -> crate::inspect::Request,
) -> Result<Option<(Action, &'a T)>> {
    let mut terminal = Terminal::open(true)?;
    let mut dividers = dividers::Dividers::load();
    let mut previous = Vec::new();
    let mut header = Header::new("Dashboard", " ", " ");
    let title = header.title.clone();
    let mut diagnostics: Vec<_> = items.iter().map(|_| Diagnostic::default()).collect();
    let mut inspector = super::inspector::Inspector::new();
    let mut scanning = true;
    let started = std::time::Instant::now();
    let mut updates = Vec::new();
    let mut next_batch = overview::FIRST_BATCH;
    let mut tree_size = None;
    let mut tree_page = 0;
    let mut quitting = false;
    let mut focus = Focus::List;
    let mut offset = 0usize;
    let mut pending = None;
    let mut cache = std::collections::BTreeMap::new();
    let (action, index) = loop {
        let (height, width) = terminal.size();
        let columns = width.saturating_sub(1);
        while scanning {
            match scan.try_recv() {
                Ok(update) => updates.push(update),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    scanning = false;
                }
            }
        }
        let widths = if layout == "compact" {
            None
        } else {
            split_widths(columns)
        };
        let split = widths.is_some();
        let right = widths.map_or(columns, |(_, right)| right);
        let left = widths.map_or(columns, |(left, _)| left);
        let query = state.filter.as_deref().unwrap_or("").to_lowercase();
        let mut matches = items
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
        // A search for "shared" must select Shared files before the broader scope.
        if !query.is_empty() {
            matches.sort_by_key(|&index| !items[index].label.to_lowercase().starts_with(&query));
        }
        let count = matches.len();
        state.cursor = state.cursor.min(count.saturating_sub(1));
        let index = matches.get(state.cursor).copied();
        let overview = index.is_some_and(|i| items[i].kind == Kind::Overview);
        // Keep the tree and the list in sync. Flush immediately on completion or
        // when leaving Overview, and periodically for unusually long scans.
        let elapsed = started.elapsed();
        if !overview || !scanning || elapsed >= next_batch {
            for update in updates.drain(..) {
                let index = update.index;
                let place = items[index].place();
                cache.insert(place.clone(), update.clone());
                items[index].observe(&update);
                Diagnostic::apply(&mut diagnostics, update, &place, style);
                let row = &mut items[index];
                // What the archive says about a workspace comes before its programs.
                let open = row.kind == Kind::Repository || row.suggestion.is_none();
                if open && let Some(suggestion) = diagnostics[index].suggestion(row.kind) {
                    row.suggestion = Some(suggestion);
                    row.mark_suggestion();
                }
            }
            next_batch = elapsed + std::time::Duration::from_secs(1);
        }
        let selected = index.map(|i| (i, &items[i]));
        let inspectable = selected
            .filter(|(_, row)| row.kind != Kind::Tool && !row.actions.is_empty())
            .map(|(index, _)| index);
        let triple = (inspectable.is_some() || overview)
            && focus == Focus::List
            && height >= 18
            && (layout == "auto" && columns >= 139 || layout == "triple" && columns >= 109);
        inspector.update(inspectable, |index| load(&items[index].target));
        if inspector.loaded()
            && let Some((direction, archive)) = state.overview.files.take()
            && !inspector.open_files(direction, archive)
        {
            state.notice = Some((Style::dim, "No matching files to inspect.".into()));
        }
        let draggable = triple && !inspector.showing_diff() && !quitting;
        terminal.mouse(draggable)?;
        if !draggable {
            dividers.cancel();
        }
        let (left, right) = if triple {
            dividers.widths(columns, left)
        } else {
            (left, right)
        };
        let location = selected
            .and_then(|(_, row)| row.location.as_ref())
            .map(|(name, repo)| (name.as_str(), repo.as_deref()));
        let closed_workspace = location.is_some_and(|(name, repo)| {
            repo.is_none()
                && !state.expanded.contains(name)
                && selected.is_some_and(|(_, row)| row.kind == Kind::Workspace)
        });
        header.title = match location {
            Some((name, Some(repo))) => format!("{title} › {name} › {repo}"),
            Some((name, None)) => format!("{title} › {name}"),
            None if overview => format!("{title} › Overview"),
            None => title.clone(),
        };

        let pending_read = inspector.pending();
        let indicator = pending_read
            .or(scanning.then_some(elapsed))
            .and_then(|duration| loading_indicator(duration, style));
        let mut rows = header.title_rows(height, columns, style);
        if height >= 8 {
            // Without a side panel this line names the target of every shortcut.
            rows.push(match (location, &state.notice) {
                (Some((name, repo)), None) if header.title.width() + 2 > columns => {
                    target_line(name, repo, columns, style)
                }
                (_, Some((tone, text))) => tone(style, &fit(text, columns)),
                _ if !overview && let Some(spinner) = indicator => {
                    style.dim(&fit(&format!("{inventory}  {spinner}"), columns))
                }
                _ => style.dim(&fit(inventory, columns)),
            });
        }
        if height >= 7 {
            rows.push(style.brand_rule(columns));
        }
        let mut view = overview.then(|| state.overview.view(items, scanning.then_some(elapsed)));
        let tree_focused = focus == Focus::List
            && !inspector.active()
            && (state.filter.is_some() || view.as_ref().is_none_or(overview::View::in_tree));
        let commands = if let Some(view) = &view {
            vec![style.brand_rule(columns), view.bar(columns, style)]
        } else if inspector.showing_diff() {
            Vec::new()
        } else {
            bar(
                selected.map_or(&[][..], |(_, row)| row.actions.as_slice()),
                focus,
                height,
                columns,
                style,
            )
        };
        let show_legend = !overview && !inspector.showing_diff() && height >= 26 && columns >= 75;
        let page = height
            .saturating_sub(rows.len() + commands.len() + 1 + usize::from(show_legend))
            .max(1);

        // The command bar wraps differently for each target. Give the tree a
        // stable viewport while leaving the other panes all available rows.
        let size = (height, columns, rows.len());
        if tree_size != Some(size) {
            let max_bar = items
                .iter()
                .map(|row| bar(&row.actions, Focus::List, height, columns, style).len())
                .max()
                .unwrap_or(0)
                .max(2);
            let legend = usize::from(height >= 26 && columns >= 75);
            tree_page = height
                .saturating_sub(rows.len() + max_bar + legend + 1)
                .max(1);
            tree_size = Some(size);
        }
        let mut list: Vec<String> = Vec::new();
        let mut slots = Vec::new();
        let mut selected_line = 0;
        let (page_up, page_down);
        {
            let room = tree_page.min(page);
            let filtering = state.filter.is_some();
            let group = |position: usize| match items[matches[position]].kind {
                Kind::Overview => "",
                Kind::Archive => "STORAGE",
                Kind::Local | Kind::Shared => "THIS COMPUTER",
                Kind::Workspace | Kind::Repository => "WORKSPACES",
                Kind::Tool => "TOOLS",
            };
            let heading = |position: usize| {
                !filtering
                    && !group(position).is_empty()
                    && room >= 7
                    && (position == 0 || group(position) != group(position - 1))
            };
            // A heading stays with its first item. The blank line belongs
            // between sections, never at the top of the viewport.
            let gap = |position: usize| {
                heading(position)
                    || (!filtering
                        && position > 0
                        && items[matches[position]].kind == Kind::Workspace
                        && items[matches[position - 1]].kind == Kind::Repository)
            };
            let cost = |position, first: bool| {
                1 + usize::from(heading(position)) + usize::from(!first && gap(position))
            };
            let first_for = |last: usize| {
                let mut start = last;
                let mut used = 0;
                for i in (0..=last).rev() {
                    if used + cost(i, true) > room {
                        break;
                    }
                    used += cost(i, false);
                    start = i;
                }
                start
            };
            let end_for = |start: usize| {
                let mut used = 0;
                let mut end = start;
                while end < count && used + cost(end, end == start) <= room {
                    used += cost(end, end == start);
                    end += 1;
                }
                end
            };
            let mut start = state.tree_top.min(state.cursor);
            if count > 0 {
                start = start.min(first_for(count - 1)).max(first_for(state.cursor));
            }
            state.tree_top = start;
            let end = end_for(start);
            page_up = if state.cursor == 0 {
                0
            } else {
                first_for(state.cursor - 1)
            };
            page_down = end_for(state.cursor).min(count.saturating_sub(1));
            for position in start..end {
                if position != start && gap(position) {
                    list.push(String::new());
                }
                let index = matches[position];
                let row = &items[index];
                if heading(position) {
                    list.push(section(group(position), left, style));
                }
                let active = position == state.cursor;
                if active {
                    selected_line = list.len();
                }
                let prefix = match &row.location {
                    Some((name, _)) if row.kind == Kind::Workspace => {
                        match (state.expanded.contains(name), style.ascii_icons()) {
                            (true, false) => "▾ ",
                            (false, false) => "▸ ",
                            (true, true) => "- ",
                            (false, true) => "+ ",
                        }
                    }
                    Some((name, _))
                        if matches.get(position + 1).is_none_or(|&next| {
                            let next = &items[next];
                            next.kind != Kind::Repository
                                || next.location.as_ref().map(|l| &l.0) != Some(name)
                        }) =>
                    {
                        if style.ascii_icons() {
                            r"\-- "
                        } else {
                            "╰── "
                        }
                    }
                    Some(_) if style.ascii_icons() => "|-- ",
                    Some(_) => "├── ",
                    None if row.kind == Kind::Shared && !style.ascii_icons() => "╰── ",
                    None if row.kind == Kind::Shared => r"\-- ",
                    None => "",
                };
                let badges = diagnostics[index].combined(row, style);
                let label = format!("{prefix}{} {}", if active { ">" } else { " " }, row.label);
                if row.kind != Kind::Tool {
                    slots.push(Slot {
                        index: list.len(),
                        kind: row.kind,
                        place: row.place(),
                        label: label.clone(),
                    });
                }
                list.push(tree_row(
                    &label,
                    &badges,
                    left,
                    active && tree_focused,
                    row.kind,
                    style,
                ));
            }
            if height >= 7
                && (filtering || start > 0 || end < count)
                && (split || tree_focused)
                && !inspector.showing_diff()
            {
                let message = state.filter.as_ref().map_or_else(
                    || format!("{}-{end} of {count}", start + 1),
                    |filter| format!("/ {filter} · {count} matches"),
                );
                let label = fit(&format!(" {message} "), left);
                let rule = style.brand_rule(columns.saturating_sub(label.width()));
                *rows.last_mut().unwrap() = format!("{}{rule}", style.title(&label));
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
            if triple {
                // The inspector already lists the individual archive changes.
                panes.retain(|pane| !pane.title.starts_with("Archive · "));
            }
            if row.in_header && header.tall(height, columns) {
                panes.remove(0);
            }
            if row.kind == Kind::Local
                || (matches!(row.kind, Kind::Workspace | Kind::Repository)
                    && !diagnostics[index].warnings.is_empty())
            {
                let mut attention = local_scan(&diagnostics[index].warnings, scanning, style);
                if !diagnostics[index].warnings.is_empty() {
                    attention.lines.push((
                        Style::command,
                        "c  Check for causes and repair options".into(),
                    ));
                }
                panes.insert(1, attention);
            }
            if !diagnostics[index].changes.is_empty() {
                let before_history = panes.len().saturating_sub(1);
                panes.insert(
                    before_history,
                    Pane {
                        title: "Checkout changes".into(),
                        lines: diagnostics[index].changes.clone(),
                    },
                );
            }
            let required = panes.len();
            panes.extend(row.optional.iter().cloned());
            if let Some(first) = panes.first_mut() {
                if !diagnostics[index].lines.is_empty()
                    && !(triple
                        && row.kind == Kind::Repository
                        && !diagnostics[index].warnings.is_empty())
                {
                    first
                        .lines
                        .splice(1..1, diagnostics[index].lines.iter().cloned());
                }
                title = Some(std::mem::take(&mut first.title));
            }
            // Keep the existing Tab path when an extra line would force scrolling.
            // A failed check or an incoming change always needs its timestamp.
            if let Some(remote) = diagnostics[index].remote
                && let Some(first) = panes.first_mut()
            {
                first.lines.push((Style::dim, remote.summary()));
                if !remote.failed()
                    && diagnostics[index].behind == 0
                    && dashboard_rows(&panes[..required], right, style).len() >= page
                {
                    panes[0].lines.pop();
                }
            }
            body = dashboard_rows(&panes, right, style);
            while panes.len() > required && body.len() >= page {
                panes.pop();
                body = dashboard_rows(&panes, right, style);
            }
        }
        let areas = Areas {
            detail: selected.is_some()
                && (!split
                    || body.len() >= page
                    || focus == Focus::Detail
                    || triple && body.len() + inspector.rows_needed() >= page),
            actions: selected.map_or(0, |(_, row)| row.actions.len()),
            first_action: selected.map_or(0, |(_, row)| button::first(&row.actions)),
        };
        if focus == Focus::Detail && !areas.detail {
            focus = Focus::List;
        }
        let detail = window(title, &body, &mut offset, page, right, focus, style);
        state.tree = Tree {
            width: if split { columns } else { 0 },
            rows: list.clone(),
            slots,
            cache: Default::default(),
            facts: detail.clone(),
            triple,
            panes: (left, right),
            archive_selection: if view.as_ref().is_some_and(overview::View::archive_branch) {
                Some(ArchiveSelection::Branch)
            } else {
                inspector
                    .archive_selection()
                    .map(|(direction, area)| match direction {
                        crate::inspect::Direction::Local => ArchiveSelection::Area(area),
                        _ => ArchiveSelection::Branch,
                    })
            },
            selected: selected_line,
        };
        if let Some(command) = pending.take() {
            break command;
        }
        let body_start = rows.len() + 1;
        let panes = widths.map(|_| dividers.columns((left, right), style));
        if let Some(view) = &mut view {
            rows.extend(view.render(&list, panes.as_ref(), (columns, page), triple, style));
        } else if inspector.active() || triple {
            inspector.draw(
                &mut rows,
                &list,
                &detail,
                panes.as_ref(),
                (columns, page),
                style,
            );
        } else {
            let mut detail = detail;
            if inspectable.is_some() && split && focus == Focus::List && detail.len() + 3 < page {
                detail.push(String::new());
                detail.extend(inspector.list(right, page - detail.len(), style));
            }
            Body {
                list,
                detail,
                split: widths,
                focus,
                page,
                style,
            }
            .render(&mut rows);
        }
        rows.extend(commands);
        if show_legend {
            rows.push(style.dim(&fit(&legend(style), columns)));
        }

        let footer = if let Some(hint) = dividers.hint() {
            hint.to_owned()
        } else if quitting {
            "Quit Engramma?  Esc again to quit · Any other key stays".to_owned()
        } else if let Some(view) = &view
            && state.filter.is_none()
        {
            view.hint().into()
        } else if inspector.active() {
            inspector.hint().into()
        } else if focus != Focus::List {
            areas.hint(focus).into()
        } else if state.filter.is_some() {
            format!("{} · Esc Clear filter", areas.hint(focus))
        } else if areas.actions == 0 {
            "Enter Open · / Find · ? Help · Esc Quit · : All commands".into()
        } else {
            format!(
                "↑↓ Move{} · ← Back · {} · Esc Quit · : All commands · / Find · ? Help",
                if closed_workspace {
                    " · → Expand"
                } else if inspector.has_items() {
                    " · → Files"
                } else {
                    ""
                },
                areas.hint(focus),
            )
        };
        let footer =
            if !quitting && tree_focused && state.filter.is_none() && dividers.hint().is_none() {
                format!("{footer} · [ Collapse all · ] Expand all · PgUp/PgDn Page")
            } else {
                footer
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
        crate::timing::mark("First dashboard frame");
        if !scanning || view.as_ref().is_some_and(overview::View::has_results) {
            crate::timing::mark("First result");
        }
        let key = loop {
            let key = if pending_read.is_some_and(|age| age.as_millis() < 150) {
                // Poll for completed file lists without holding an empty pane for a full tick.
                terminal.key_with_timeout(16)?
            } else if scanning || pending_read.is_some() {
                terminal.key()?
            } else {
                wait_for_key(&mut terminal, (height, width))?
            };
            let Key::Mouse(Mouse::Hover, x, y) = key else {
                break key;
            };
            let x = if (body_start..body_start + page).contains(&y) {
                x
            } else {
                0
            };
            if dividers.hover(x, (left, right))
                || scanning
                || pending_read.is_some()
                || terminal.size() != (height, width)
            {
                break Key::Idle;
            }
        };
        if matches!(key, Key::Idle) {
            continue;
        }
        if let Key::Mouse(event, x, y) = key {
            if event == Mouse::Press && !(body_start..body_start + page).contains(&y) {
                dividers.cancel();
            } else if draggable && dividers.mouse(event, x, columns, (left, right)).is_err() {
                state.notice = Some((Style::warn, "Could not save dashboard widths.".into()));
            }
            continue;
        }
        dividers.cancel();
        state.notice = None;
        if quitting {
            if matches!(key, Key::Cancel) {
                return Ok(None);
            }
            quitting = false;
            continue;
        }
        if let Some(mut view) = view
            && state.filter.is_none()
        {
            match view.key(&key) {
                Response::Stay => continue,
                Response::Run(action, index) => break (action, index),
                Response::Open(index, files) => {
                    let row = &items[index];
                    if row.kind == Kind::Tool {
                        break (Action::Open, index);
                    }
                    if let Some(location) = &row.location {
                        state.reveal(items, location);
                    } else {
                        state.cursor = items[..index].iter().filter(|r| state.visible(r)).count();
                    }
                    state.overview.returning = true;
                    state.overview.direct_files = files.is_some();
                    state.overview.files = files;
                    continue;
                }
                Response::Pass => {}
            }
        }
        let typing = focus == Focus::List && state.filter.is_some() && !inspector.active();
        if focus == Focus::List
            && !inspector.active()
            && closed_workspace
            && matches!(key, Key::Right)
            && !typing
            && let Some((name, _)) = location
        {
            state.expanded.insert(name.to_owned());
            continue;
        }
        let leaving_files = inspector.active()
            && !inspector.showing_diff()
            && matches!(key, Key::Cancel | Key::Left);
        if focus == Focus::List
            && (!typing || matches!(key, Key::Right))
            && inspector.key(&key, page)
        {
            if leaving_files && state.overview.direct_files {
                state.cursor = 0;
                state.overview.direct_files = false;
                state.overview.returning = false;
            }
            continue;
        }
        if state.overview.returning && !typing && focus == Focus::List {
            if matches!(key, Key::Cancel) {
                state.cursor = 0;
                state.overview.direct_files = false;
                state.overview.returning = false;
                state.overview.files = None;
                continue;
            }
            if matches!(
                key,
                Key::Up
                    | Key::Down
                    | Key::Home
                    | Key::End
                    | Key::Left
                    | Key::PageUp
                    | Key::PageDown
                    | Key::Text('[' | ']')
            ) {
                state.overview.direct_files = false;
                state.overview.returning = false;
                state.overview.files = None;
                state.overview.active = false;
            }
        }
        if matches!(key, Key::Text(':')) && !typing {
            let commands = all_commands(items, selected.map(|(index, _)| index));
            let labels = commands
                .iter()
                .map(|(label, ..)| label.clone())
                .collect::<Vec<_>>();
            terminal.mouse(false)?;
            let chosen = choose::show(
                &mut terminal,
                ("All commands", ""),
                &labels,
                None,
                &mut SelectionState::typing(),
                style,
            )?;
            if let Some(chosen) = chosen {
                let (_, action, index) = commands[chosen];
                if action == Action::Open && items[index].kind == Kind::Overview {
                    state.cursor = 0;
                    state.filter = None;
                    state.overview.active = true;
                    previous.clear();
                    continue;
                }
                if matches!(
                    action,
                    Action::Check | Action::LastCheck | Action::Sync | Action::Review
                ) && matches.get(state.cursor) != Some(&index)
                {
                    // The palette can target another row. Capture that row for the inline check.
                    state.filter = None;
                    state.cursor = items[..index]
                        .iter()
                        .filter(|row| state.visible(row))
                        .count();
                    focus = Focus::List;
                    pending = Some((action, index));
                    continue;
                }
                break (action, index);
            }
            previous.clear();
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
        let tool = selected.is_some_and(|(_, row)| row.actions.is_empty());
        if !(matches!(key, Key::Right) && tool) && areas.travel(&mut focus, &key) {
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
            Key::PageDown => {
                state.cursor = page_down;
                state.tree_top = page_down;
            }
            Key::PageUp => {
                state.cursor = page_up;
                state.tree_top = page_up;
            }
            Key::Text(ch @ ('[' | ']')) if !typing && !inspector.active() => {
                if let Some((index, _)) = selected {
                    state.expand_all(items, index, ch == ']');
                }
            }
            Key::Backspace => {
                if let Some(filter) = &mut state.filter {
                    filter.pop();
                    state.cursor = 0;
                }
            }
            Key::Text(ch) if typing => {
                state.filter.as_mut().unwrap().push(ch);
                state.cursor = 0;
            }
            Key::Text('/') => state.filter = Some(String::new()),
            _ => {
                let Some((index, row)) = selected else {
                    continue;
                };
                match key {
                    Key::Enter if row.kind == Kind::Workspace => {
                        if let Some((name, _)) = &row.location {
                            let opened = state.expanded.insert(name.clone());
                            if state.filter.take().is_some() {
                                state.cursor =
                                    items[..index].iter().filter(|r| state.visible(r)).count();
                            } else if !opened {
                                state.expanded.remove(name);
                            }
                        }
                    }
                    Key::Enter | Key::Right if overview => {
                        state.cursor = 0;
                        state.filter = None;
                        state.overview.active = true;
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
                    Key::Text('f') if items.iter().any(|r| r.kind == Kind::Archive) => {
                        break (Action::Refresh, index);
                    }
                    Key::Text('n') if items.iter().any(|r| r.kind == Kind::Archive) => {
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
    state.tree.cache = cache;
    Ok(Some((action, &items[index].target)))
}

/// Facts share one label column in every panel.
pub(crate) fn fact(label: &str, line: Line) -> Line {
    (line.0, format!("{label:<9}{}", line.1))
}

pub(crate) fn count_line(changed: usize, ahead: usize, behind: usize, style: &Style) -> String {
    let changes = if changed == 0 {
        if ahead + behind == 0 {
            "clean".into()
        } else {
            "no local edits".into()
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shorter_check_panels_keep_the_selected_row_in_view() {
        let tree = Tree {
            triple: false,
            panes: (36, 71),
            slots: Vec::new(),
            cache: Default::default(),
            archive_selection: None,
            width: 110,
            rows: ["WORKSPACES", "demo", "alpha", "> beta", "TOOLS"]
                .map(String::from)
                .into(),
            selected: 3,
            facts: Vec::new(),
        };
        assert_eq!(tree.visible(2), ["alpha", "> beta"]);
        assert_eq!(tree.visible(8), tree.rows);
        assert!(tree.visible(0).is_empty());
    }

    fn row(kind: Kind, label: &str, actions: Vec<Button<Action>>) -> Row<()> {
        Row {
            label: label.into(),
            issues: vec![],
            location: None,
            badges: Vec::new(),
            panes: Vec::new(),
            optional: Vec::new(),
            in_header: false,
            actions,
            suggestion: None,
            target: (),
            kind,
        }
    }

    #[test]
    fn overview_waits_for_a_stable_list_and_keeps_navigation_available() {
        let style = Style::test();
        let mut rows = [row(Kind::Archive, "Archive", Vec::new())];
        rows[0]
            .issues
            .push(Issue::new(Cause::Outgoing, "1 commit to send"));
        let mut state = overview::Overview::default();
        state.active = true;
        for millis in [0, 150, 300] {
            let mut view = state.view(&rows, Some(std::time::Duration::from_millis(millis)));
            let frame = view.render(&[], None, (54, 6), false, &style);
            assert_eq!(frame.concat().chars().count(), usize::from(millis != 0));
            assert!(view.bar(54, &style).is_empty());
            assert!(matches!(view.key(&Key::Text('a')), Response::Stay));
        }
        let mut view = state.view(&rows, Some(overview::FIRST_BATCH));
        let frame = view.render(&[], None, (54, 6), false, &style);
        assert!(frame[1].contains("> Archive"));
        assert!(matches!(view.key(&Key::Left), Response::Stay));
        assert!(!state.active);
    }

    #[test]
    fn overview_command_bar_refreshes_the_selected_archive() {
        let mut rows = [
            row(Kind::Overview, "Overview", Vec::new()),
            row(Kind::Archive, "Archive", Vec::new()),
        ];
        rows[1]
            .issues
            .push(Issue::new(Cause::ArchiveFailure, "Refresh failed"));
        let mut state = overview::Overview::default();
        let mut view = state.view(&rows, None);
        for key in [Key::Tab, Key::Tab, Key::Right] {
            assert!(matches!(view.key(&key), Response::Stay));
        }
        assert!(
            view.bar(80, &Style::test())
                .contains("> [f] Refresh archive")
        );
        assert!(matches!(
            view.key(&Key::Enter),
            Response::Run(Action::Refresh, 1)
        ));
    }

    #[test]
    fn overview_keeps_owner_and_marked_description_together_without_color() {
        let style = Style::test();
        let mut rows = [
            row(Kind::Repository, "worker", Vec::new()),
            row(Kind::Repository, "gateway", Vec::new()),
        ];
        rows[0]
            .issues
            .push(Issue::new(Cause::Address, "Wrong Git address"));
        rows[1]
            .issues
            .push(Issue::new(Cause::Incoming, "1 commit to receive"));
        let mut state = overview::Overview::default();
        state.active = true;
        let mut view = state.view(&rows, None);
        let frame = view.render(&[], None, (54, 14), false, &style);
        assert_eq!(frame[1], "> worker");
        assert_eq!(frame[2], "    x Wrong Git address");
        let gateway = frame.iter().position(|line| line == "  gateway").unwrap();
        assert!(frame[gateway - 1].is_empty());
        assert_eq!(frame[gateway + 1], "    v 1 commit to receive");
        view.key(&Key::Down);
        let compact = view.render(&[], None, (54, 6), false, &style);
        assert_eq!(compact[1], "> gateway");
        assert_eq!(compact[2], "    v 1 commit to receive");
    }

    fn rows() -> Vec<Row<()>> {
        let button = |key, label, action| Button::new(key, label, action);
        let mut repo = row(
            Kind::Repository,
            "alpha",
            vec![
                button("s", "Sync", Action::Sync),
                button("a", "Review archive", Action::Review),
            ],
        );
        repo.location = Some(("demo".into(), Some("alpha".into())));
        vec![
            row(
                Kind::Archive,
                "Archive",
                vec![button("f", "Refresh state", Action::Refresh)],
            ),
            row(
                Kind::Local,
                "Everything on this computer",
                vec![button("s", "Sync all", Action::Sync)],
            ),
            repo,
            row(
                Kind::Shared,
                "Shared files",
                vec![button("c", "Check", Action::Check)],
            ),
            row(Kind::Tool, "Logs", Vec::new()),
        ]
    }

    #[test]
    fn the_command_list_starts_from_the_selected_row_and_names_every_target() {
        let labels = |selected| {
            all_commands(&rows(), selected)
                .into_iter()
                .map(|(label, _, index)| (label, index))
                .collect::<Vec<_>>()
        };
        let whole = [
            ("Refresh state · archive", 0),
            ("Sync all", 1),
            ("Check shared files", 3),
            ("Logs", 4),
        ]
        .map(|(label, index)| (label.to_owned(), index));
        let scan = |index| ("Scan local checkouts again".to_owned(), index);
        let mut expected = vec![
            ("Sync demo/alpha".to_owned(), 2),
            ("Review archive · demo/alpha".to_owned(), 2),
        ];
        expected.extend(whole.clone());
        expected.push(scan(2));
        assert_eq!(labels(Some(2)), expected);
        // Without a selected row, or on a row of the whole app, nothing is repeated.
        let mut expected = whole.to_vec();
        expected.push(scan(0));
        assert_eq!(labels(None), expected);
        assert_eq!(labels(Some(0)), expected);
    }

    #[test]
    fn other_labels_leave_the_actions_and_the_advice_as_they_are() {
        let commands = |rows: &[Row<()>]| {
            all_commands(rows, Some(2))
                .into_iter()
                .map(|(_, action, index)| (action as u8, index))
                .collect::<Vec<_>>()
        };
        let mut renamed = rows();
        for row in &mut renamed {
            row.label = "Sync".into();
            for button in &mut row.actions {
                button.label = "Another text".into();
            }
        }
        assert_eq!(commands(&renamed), commands(&rows()));

        let mut diagnostic = Diagnostic::default();
        diagnostic.warnings.push("Up to date".into());
        let advice = diagnostic.suggestion(Kind::Repository);
        assert!(matches!(advice, Some((Action::Check, _))));
    }

    #[test]
    fn warnings_add_up_with_their_place_and_an_unfinished_scan_is_not_clean() {
        let style = Style::test();
        let mut diagnostics = [Diagnostic::default(), Diagnostic::default()];
        let update = |index, parents| Update {
            index,
            parents,
            lines: Vec::new(),
            changed: 0,
            ahead: 0,
            behind: 0,
            context: None,
            remote: None,
            attention: Some("not the expected checkout".into()),
            advice: None,
        };
        Diagnostic::apply(&mut diagnostics, update(1, vec![0]), "demo/alpha", &style);
        Diagnostic::apply(&mut diagnostics, update(0, Vec::new()), "", &style);
        assert_eq!(
            diagnostics[0].warnings,
            [
                "demo/alpha · not the expected checkout",
                "not the expected checkout"
            ]
        );
        assert_eq!(diagnostics[1].warnings.len(), 1);
        assert!(local_scan(&[], true, &style).lines.is_empty());
        assert!(
            local_scan(&[], false, &style).lines[0]
                .1
                .contains("No checkout")
        );
    }
}
