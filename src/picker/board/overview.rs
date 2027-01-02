//! Local findings in the dashboard. Only leaf observations contribute rows.
//! The tree remains the authority for the owner and the operation scope.
use super::{Action, Kind, Row};
use crate::inspect::Direction;
use crate::{
    picker::{
        Key, fit,
        frame::{Areas, Focus},
        layout::beside_with,
    },
    report::{plural, wrap_words},
    style::Style,
};
use std::time::{Duration, SystemTime};

// Fast scans publish once. Keep useful results visible if a later check stalls.
pub(super) const FIRST_BATCH: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Cause {
    Address,
    Blocked,
    RemoteFailure,
    ArchiveFailure,
    MemoryIndex,
    Context,
    Diverged,
    Missing,
    Incoming,
    Programs,
    ArchiveEdits,
    Outgoing,
    Code,
    Unpublished,
}

pub(crate) struct Issue {
    cause: Cause,
    label: String,
    observed: SystemTime,
    archive_freshness: Option<String>,
    remote: Option<crate::check_state::History>,
}

impl Issue {
    pub fn new(cause: Cause, label: impl Into<String>) -> Self {
        Self {
            cause,
            label: label.into(),
            observed: SystemTime::now(),
            archive_freshness: None,
            remote: None,
        }
    }

    pub fn context(context: crate::check_state::Context) -> Self {
        let cause = if context.memory_index {
            Cause::MemoryIndex
        } else {
            Cause::Context
        };
        let mut issue = Self::new(cause, context.label());
        issue.observed = context.checked;
        issue
    }

    pub fn with_remote(mut self, history: Option<crate::check_state::History>) -> Self {
        self.remote = history;
        self
    }

    pub fn with_archive_freshness(mut self, freshness: String) -> Self {
        self.archive_freshness = Some(freshness);
        self
    }

    fn description(&self, width: usize, style: &Style) -> String {
        let (mark, tone): (_, crate::picker::TextStyle) = match self.cause {
            Cause::Address | Cause::Blocked => (style.error_icon(), Style::error),
            Cause::Diverged
            | Cause::ArchiveFailure
            | Cause::RemoteFailure
            | Cause::Context
            | Cause::MemoryIndex => (style.warning_icon(), Style::warn),
            Cause::Missing | Cause::Programs => (style.absent(), Style::cyan),
            Cause::Incoming => (style.behind(), Style::cyan),
            Cause::Outgoing | Cause::Unpublished => (style.ahead(), Style::changed),
            Cause::ArchiveEdits | Cause::Code => (style.present(), Style::changed),
        };
        tone(style, &fit(&format!("    {mark} {}", self.label), width))
    }

    fn impact(&self, kind: Kind) -> &'static str {
        match self.cause {
            Cause::Address => {
                "Sync will skip this checkout. Compare the addresses before changing it."
            }
            Cause::MemoryIndex => "Claude may miss notes. Check again to see the affected files.",
            Cause::Context => "Project instructions may be incomplete. Check again for details.",
            Cause::ArchiveFailure => {
                "Archive counts may be outdated. Refresh to check the remote without receiving files."
            }
            Cause::RemoteFailure => "Remote state unverified. Local references may be outdated.",
            Cause::Blocked => "Check this target before syncing.",
            Cause::Diverged => "Sending is blocked. Review both archive histories.",
            Cause::Missing => "Sync can create the checkout here.",
            Cause::Incoming if kind == Kind::Archive => "Receiving updates the whole archive.",
            Cause::Incoming => "Preview the checkout update. The archive stays local.",
            Cause::Programs => "Required programs are missing on this computer.",
            Cause::ArchiveEdits => "These edits are only here. Review them before saving.",
            Cause::Outgoing => "Sending includes all saved commits on the archive branch.",
            Cause::Code | Cause::Unpublished => {
                "Project edits and commits stay here. Engramma never pushes code."
            }
        }
    }

    fn command(&self, kind: Kind) -> Option<(char, &'static str, Action)> {
        Some(match self.cause {
            Cause::ArchiveFailure => ('f', "Refresh archive", Action::Refresh),
            Cause::MemoryIndex | Cause::Context | Cause::RemoteFailure => {
                ('c', "Check again", Action::Check)
            }
            Cause::Address => ('o', "Review address", Action::Repair),
            Cause::Blocked | Cause::Programs
                if matches!(kind, Kind::Shared | Kind::Repository | Kind::Workspace) =>
            {
                ('c', "Check target", Action::Check)
            }
            Cause::Missing | Cause::Incoming if kind == Kind::Repository => {
                ('s', "Preview sync", Action::Sync)
            }
            Cause::ArchiveEdits | Cause::Diverged | Cause::Outgoing | Cause::Incoming => {
                ('a', "Archive actions", Action::Review)
            }
            _ => return None,
        })
    }
}

struct Entry<'a> {
    index: usize,
    owner: String,
    kind: Kind,
    issue: &'a Issue,
}

impl Entry<'_> {
    fn files(&self) -> Option<Response> {
        let direction = match self.issue.cause {
            Cause::Incoming => Direction::Incoming,
            Cause::Outgoing | Cause::Unpublished => Direction::Outgoing,
            Cause::Code | Cause::ArchiveEdits => Direction::Local,
            _ => return None,
        };
        let archive = self.kind == Kind::Archive || self.issue.cause == Cause::ArchiveEdits;
        Some(Response::Open(self.index, Some((direction, archive))))
    }

    fn secondary(&self) -> Option<(Response, String)> {
        if let Some((key, label, action)) = self.issue.command(self.kind) {
            Some((
                Response::Run(action, self.index),
                format!("[{key}] {label}"),
            ))
        } else {
            self.files()
                .map(|response| (response, "[→] Inspect files".into()))
        }
    }

    fn key(&self) -> (Kind, String, Cause) {
        (self.kind, self.owner.clone(), self.issue.cause)
    }
}

#[derive(Default)]
pub(super) struct Overview {
    pub active: bool,
    pub returning: bool,
    pub files: Option<(Direction, bool)>,
    pub direct_files: bool,
    query: String,
    editing: bool,
    command: Option<usize>,
    pinned: Option<(Kind, String, Cause)>,
    cursor: usize,
    top: usize,
}

pub(super) enum Response {
    Stay,
    Open(usize, Option<(Direction, bool)>),
    Run(Action, usize),
    Pass,
}

pub(super) struct View<'a> {
    entries: Vec<Entry<'a>>,
    state: &'a mut Overview,
    scanning: Option<Duration>,
    capacity: usize,
}

impl Overview {
    pub fn view<'a, T>(&'a mut self, rows: &'a [Row<T>], scanning: Option<Duration>) -> View<'a> {
        let query = self.query.to_lowercase();
        let mut entries = Vec::new();
        let visible = if scanning.is_some_and(|age| age < FIRST_BATCH) {
            &[][..]
        } else {
            rows
        };
        for (index, row) in visible.iter().enumerate() {
            for issue in &row.issues {
                let owner = match &row.location {
                    Some((name, Some(repo))) => format!("{name} / {repo}"),
                    _ => row.label.clone(),
                };
                if query.is_empty()
                    || format!("{owner} {}", issue.label)
                        .to_lowercase()
                        .contains(&query)
                {
                    entries.push(Entry {
                        index,
                        owner,
                        kind: row.kind,
                        issue,
                    });
                }
            }
        }
        entries.sort_by_key(|entry| entry.issue.cause);
        if let Some(key) = &self.pinned {
            if let Some(index) = entries.iter().position(|entry| entry.key() == *key) {
                let line = self.cursor.saturating_sub(self.top);
                self.cursor = index;
                self.top = index.saturating_sub(line);
            } else if scanning.is_none() {
                // A recheck can turn a failed comparison into a known update.
                // Keep the command bar on the same owner when its priority changes.
                let line = self.cursor.saturating_sub(self.top);
                self.cursor = entries
                    .iter()
                    .position(|entry| entry.kind == key.0 && entry.owner == key.1)
                    .unwrap_or_else(|| self.cursor.min(entries.len().saturating_sub(1)));
                self.top = self.cursor.saturating_sub(line);
                self.pinned = entries.get(self.cursor).map(Entry::key);
            }
        }
        if scanning.is_none() && entries.is_empty() && self.query.is_empty() && !self.editing {
            self.active = false;
        }
        View {
            entries,
            state: self,
            scanning,
            capacity: 1,
        }
    }
}

impl View<'_> {
    fn selected(&self) -> Option<&Entry<'_>> {
        let entry = self.entries.get(self.state.cursor)?;
        if self
            .state
            .pinned
            .as_ref()
            .is_some_and(|key| *key != entry.key())
        {
            return None;
        }
        Some(entry)
    }

    pub fn in_tree(&self) -> bool {
        !self.state.active && self.state.command.is_none()
    }

    pub fn has_results(&self) -> bool {
        !self.entries.is_empty()
    }

    pub fn archive_branch(&self) -> bool {
        self.selected().is_some_and(|entry| {
            entry.kind == Kind::Archive
                && matches!(
                    entry.issue.cause,
                    Cause::Incoming | Cause::Outgoing | Cause::Diverged
                )
        })
    }

    pub fn hint(&self) -> &'static str {
        if self.state.command.is_some() {
            "←→ Choose · Enter Run · Tab Tree · Esc Back"
        } else if self.state.editing {
            "Type to filter by owner or cause"
        } else if !self.state.active && !self.has_results() {
            "↑↓ Move · Tab Commands · / Find · Esc Quit · : All commands"
        } else if !self.state.active {
            "↑↓ Move · Tab Overview · / Find · Esc Quit · : All commands"
        } else if !self.state.query.is_empty() {
            "↑↓ Move · / Edit filter · Esc Clear filter"
        } else {
            "↑↓ Move · Tab Commands · / Find · Esc Tree · : All commands"
        }
    }

    pub fn bar(&self, columns: usize, style: &Style) -> String {
        let plain = |text: &str| style.command(&fit(text, columns));
        if self.state.editing {
            return plain("Enter Keep filter · Esc Clear filter");
        }
        if !self.state.active {
            if self.state.command.is_some() {
                return style.focus(&fit("> [r] Scan locally", columns));
            }
            return plain(if self.has_results() {
                "→ Overview   / Find in tree   r Scan locally"
            } else {
                "/ Find in tree   r Scan locally"
            });
        }
        let Some(entry) = self.selected() else {
            return if self.scanning.is_some() {
                String::new()
            } else {
                plain("Esc Back")
            };
        };
        let open = match entry.kind {
            Kind::Repository => "Open repository",
            Kind::Workspace => "Open workspace",
            Kind::Archive => "Open archive",
            _ => "Open",
        };
        let first = format!("[Enter] {open}");
        let second = entry.secondary().map(|(_, label)| label);
        let focused = self.state.command;
        let button = |i, text: &str| {
            if focused == Some(i) {
                style.focus(&fit(&format!("> {text}"), columns))
            } else {
                plain(text)
            }
        };
        if let Some(second) = second {
            use unicode_width::UnicodeWidthStr;
            if first.width() + second.width() + 6 <= columns {
                return format!("{}    {}", button(0, &first), button(1, &second));
            }
            if focused == Some(1) {
                return button(1, &second);
            }
            if focused.is_none() {
                return plain(&format!("{first}    {second}"));
            }
        }
        button(0, &first)
    }

    pub fn render(
        &mut self,
        tree: &[String],
        panes: Option<&super::Columns>,
        size: (usize, usize),
        triple: bool,
        style: &Style,
    ) -> Vec<String> {
        let (columns, page) = size;
        if panes.is_none() && !self.state.active {
            let mut rows = tree.to_vec();
            rows.resize(page, String::new());
            return rows;
        }
        let (left, middle) = panes.map_or((0, columns), |p| p.widths);
        let count = self.entries.len();
        let title = if self.state.editing || !self.state.query.is_empty() {
            format!(
                "/ {} · {count} {}",
                self.state.query,
                if count == 1 { "match" } else { "matches" }
            )
        } else if let Some(elapsed) = self.scanning {
            super::loading_indicator(elapsed, style)
                .map(|c| c.to_string())
                .unwrap_or_default()
        } else if count == 0 {
            "No local issues found".into()
        } else {
            format!("{} to review", plural(count, "item"))
        };
        let mut list = vec![style.title(&fit(&title, middle))];
        let mut details = Vec::new();
        if let Some(entry) = self.selected() {
            let width = if triple {
                columns - left - middle - 6
            } else {
                middle.saturating_sub(2)
            };
            if triple {
                details.push(style.title(&fit(&entry.owner, width)));
            }
            for line in wrap_words(entry.issue.impact(entry.kind), width.max(1)) {
                details.push(style.text(&fit(&line, width)));
            }
            if let Some(remote) = entry.issue.remote {
                if let Some(failure) = remote.failure() {
                    for line in wrap_words(&failure, width.max(1)) {
                        details.push(style.warn(&fit(&line, width)));
                    }
                }
                for line in wrap_words(&remote.summary(), width.max(1)) {
                    details.push(style.dim(&fit(&line, width)));
                }
            } else {
                let source = if matches!(entry.issue.cause, Cause::MemoryIndex | Cause::Context) {
                    "Last context check"
                } else if matches!(
                    entry.issue.cause,
                    Cause::Incoming | Cause::Diverged | Cause::Outgoing
                ) {
                    "Local scan of Git refs"
                } else {
                    "Local scan"
                };
                let freshness = match &entry.issue.archive_freshness {
                    Some(age) => format!("Archive state · {age}"),
                    None => format!("{source} · {}", crate::status::age(entry.issue.observed)),
                };
                details.push(style.dim(&fit(&freshness, width)));
            }
        } else if self.scanning.is_none() && count == 0 {
            list.push(style.dim(&fit(
                if self.state.query.is_empty() {
                    "Remotes were not contacted."
                } else {
                    "No matches. Esc clears the filter."
                },
                middle,
            )));
        }
        let extra = if triple { 0 } else { details.len() };
        // The last item needs no trailing space. Keep both lines together.
        let spaced = page >= 12;
        self.capacity = if spaced {
            page.saturating_sub(extra) / 3
        } else {
            page.saturating_sub(extra + 1) / 2
        }
        .max(1);
        let cursor = self.state.cursor;
        self.state.top = self
            .state
            .top
            .min(cursor)
            .max((cursor + 1).saturating_sub(self.capacity));
        for (i, entry) in self
            .entries
            .iter()
            .enumerate()
            .skip(self.state.top)
            .take(self.capacity)
        {
            if spaced && i > self.state.top {
                list.push(String::new());
            }
            let selected = i == cursor && self.selected().is_some();
            let owner = fit(
                &format!("{} {}", if selected { ">" } else { " " }, entry.owner),
                middle,
            );
            list.push(
                if selected && self.state.active && self.state.command.is_none() {
                    style.focus(&owner)
                } else {
                    style.title(&owner)
                },
            );
            list.push(entry.issue.description(middle, style));
            if selected && !triple {
                list.extend(details.iter().map(|line| format!("  {line}")));
            }
        }
        (0..page)
            .map(|i| {
                let mut line = list.get(i).cloned().unwrap_or_default();
                if let Some(panes) = panes {
                    if triple {
                        line = beside_with(
                            &line,
                            middle,
                            details.get(i).map_or("", String::as_str),
                            &panes.second,
                        );
                    }
                    line = beside_with(
                        tree.get(i).map_or("", String::as_str),
                        left,
                        &line,
                        &panes.first,
                    );
                }
                line
            })
            .collect()
    }

    pub fn key(&mut self, key: &Key) -> Response {
        use Response::*;
        if matches!(key, Key::Tab | Key::BackTab) {
            self.state.editing = false;
            // The finding list is the second focus stop. Its explanation is read-only.
            let selected = self.selected().map(Entry::key);
            let areas = Areas {
                detail: selected.is_some(),
                actions: usize::from(
                    selected.is_some() || !self.state.active || self.state.query.is_empty(),
                ),
                first_action: 0,
            };
            let mut focus = match self.state.command {
                Some(index) => Focus::Actions(index),
                None if self.state.active => Focus::Detail,
                None => Focus::List,
            };
            areas.travel(&mut focus, key);
            self.state.active = focus != Focus::List && selected.is_some();
            self.state.command = if let Focus::Actions(index) = focus {
                if selected.is_some() {
                    self.state.pinned = selected;
                }
                Some(index)
            } else {
                None
            };
            return Stay;
        }
        if let Some(index) = self.state.command {
            let secondary = self.selected().and_then(Entry::secondary);
            match key {
                Key::Right if self.state.active && secondary.is_some() => {
                    self.state.command = Some(1)
                }
                Key::Left if index == 1 => self.state.command = Some(0),
                Key::Left | Key::Cancel | Key::Up => self.state.command = None,
                Key::Enter if !self.state.active => {
                    self.state.command = None;
                    return Run(Action::Rescan, 0);
                }
                Key::Enter if index == 1 => {
                    self.state.command = None;
                    return secondary.map_or(Stay, |(response, _)| response);
                }
                Key::Enter | Key::Text(_) | Key::Help => {
                    self.state.command = None;
                    return self.key(key);
                }
                _ => {}
            }
            return Stay;
        }
        if !self.state.active {
            if matches!(key, Key::Right | Key::Enter) {
                self.state.active = !self.entries.is_empty();
                return Stay;
            }
            return Pass;
        }
        if self.state.editing {
            match key {
                Key::Text(c) => self.state.query.push(*c),
                Key::Backspace => {
                    self.state.query.pop();
                }
                Key::Cancel | Key::Clear => {
                    self.state.query.clear();
                    self.state.editing = false;
                }
                Key::Enter => {
                    self.state.editing = false;
                    return Stay;
                }
                _ => return Stay,
            }
            self.state.cursor = 0;
            self.state.pinned = None;
            return Stay;
        }
        let last = self.entries.len().saturating_sub(1);
        let pos = self.state.cursor;
        match key {
            Key::Left | Key::Cancel if !self.state.query.is_empty() => self.state.query.clear(),
            Key::Left | Key::Cancel => self.state.active = false,
            Key::Text('/') => self.state.editing = true,
            Key::Text(':' | 'r' | 'n' | 'f' | '[' | ']') | Key::Help => return Pass,
            Key::Up => self.state.cursor = pos.saturating_sub(1),
            Key::Down => self.state.cursor = (pos + 1).min(last),
            Key::PageUp => self.state.cursor = pos.saturating_sub(self.capacity),
            Key::PageDown => self.state.cursor = (pos + self.capacity).min(last),
            Key::Home => self.state.cursor = 0,
            Key::End => self.state.cursor = last,
            _ => {
                let Some(entry) = self.selected() else {
                    return Stay;
                };
                let response = match key {
                    Key::Enter => Open(entry.index, None),
                    Key::Right => entry.files().unwrap_or(Stay),
                    Key::Text(c)
                        if let Some((shortcut, _, action)) = entry.issue.command(entry.kind)
                            && *c == shortcut =>
                    {
                        Run(action, entry.index)
                    }
                    _ => return Stay,
                };
                self.state.pinned = Some(entry.key());
                return response;
            }
        }
        self.state.pinned = self.entries.get(self.state.cursor).map(Entry::key);
        Stay
    }
}
