//! Selection-driven file list and preview. A single worker discards obsolete requests.
use super::{
    Key,
    changes::{self, Diff},
    fit,
    frame::{Focus, scroll, window},
    layout::beside_with,
};
use crate::{
    inspect::{Direction, Item, Request},
    style::Style,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

enum Work {
    List(Request),
    Patch(Item),
}
enum Reply {
    List(Vec<Item>),
    Patch(Vec<Diff>),
}
#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Level {
    #[default]
    Tree,
    Files,
}
pub(super) struct Inspector {
    send: mpsc::Sender<(usize, Work)>,
    receive: mpsc::Receiver<(usize, Reply)>,
    generation: Arc<AtomicUsize>,
    selected: Option<usize>,
    files: Vec<Item>,
    patch: Vec<Diff>,
    started: Option<Instant>,
    index: usize,
    offset: usize,
    level: Level,
    full: bool,
}
impl Drop for Inspector {
    fn drop(&mut self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }
}
impl Inspector {
    pub fn new() -> Self {
        let (send, jobs) = mpsc::channel::<(usize, Work)>();
        let (results, receive) = mpsc::channel();
        let generation = Arc::new(AtomicUsize::new(0));
        let current = generation.clone();
        std::thread::spawn(move || {
            for (id, job) in jobs {
                let stale = || current.load(Ordering::Relaxed) != id;
                if stale() {
                    continue;
                }
                let response = match job {
                    Work::List(request) => Reply::List(request.load(stale)),
                    Work::Patch(item) => Reply::Patch(item.patch()),
                };
                if !stale() && results.send((id, response)).is_err() {
                    break;
                }
            }
        });
        Self {
            send,
            receive,
            generation,
            selected: None,
            files: Vec::new(),
            patch: Vec::new(),
            started: None,
            index: 0,
            offset: 0,
            level: Level::Tree,
            full: false,
        }
    }
    fn start(&mut self, job: Option<Work>) {
        let id = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        self.started = job
            .and_then(|job| self.send.send((id, job)).ok())
            .map(|_| Instant::now());
    }
    fn reset_preview(&mut self) {
        self.offset = 0;
        self.patch.clear();
        self.start(None);
    }
    pub fn update(&mut self, selected: Option<usize>, load: impl FnOnce(usize) -> Request) {
        if self.selected != selected {
            self.selected = selected;
            self.files.clear();
            self.patch.clear();
            self.level = Level::Tree;
            self.full = false;
            self.index = 0;
            self.offset = 0;
            self.start(selected.map(|index| Work::List(load(index))));
        }
        while let Ok((id, reply)) = self.receive.try_recv() {
            if id != self.generation.load(Ordering::Relaxed) {
                continue;
            }
            self.started = None;
            match reply {
                Reply::List(items) => {
                    self.files = items;
                    self.index = self.index.min(self.files.len().saturating_sub(1));
                    self.reset_preview();
                }
                Reply::Patch(diff) => self.patch = diff,
            }
        }
        // File names are safe to browse. Opening private text requires an explicit key.
        if self.started.is_none()
            && self.patch.is_empty()
            && let Some(item) = self.files.get(self.index)
            && item.has_patch()
            && self.full
        {
            self.start(Some(Work::Patch(item.clone())));
        }
    }
    pub fn rows_needed(&self) -> usize {
        // A direction heading per file at most, plus the two separators.
        self.files.len().max(1) * 2 + 2
    }
    /// An Overview shortcut selects a direction without loading private text.
    pub fn open_files(&mut self, direction: Direction, archive: bool) -> bool {
        let Some(index) = self.files.iter().position(|item| {
            item.direction == direction && item.archive_selection().is_some() == archive
        }) else {
            return false;
        };
        self.index = index;
        self.level = Level::Files;
        self.reset_preview();
        true
    }

    pub fn has_items(&self) -> bool {
        !self.files.is_empty()
    }
    pub fn loaded(&self) -> bool {
        self.has_items() || self.started.is_none()
    }
    pub fn pending(&self) -> Option<Duration> {
        self.started.map(|start| start.elapsed())
    }
    pub fn showing_diff(&self) -> bool {
        self.full
    }
    pub fn active(&self) -> bool {
        self.level != Level::Tree || self.full
    }
    pub fn archive_selection(&self) -> Option<(Direction, String)> {
        self.files.get(self.index)?.archive_selection()
    }
    fn can_expand(&self) -> bool {
        self.files
            .get(self.index)
            .is_some_and(|item| item.has_patch())
    }
    pub fn hint(&self) -> &'static str {
        if self.full {
            "↑↓ Scroll · ←→ File · Space or Esc Back"
        } else if !self.can_expand() {
            "↑↓ File · Esc Tree"
        } else {
            "↑↓ File · Space Open diff · Esc Tree"
        }
    }
    pub fn key(&mut self, key: &Key, page: usize) -> bool {
        if self.selected.is_none() {
            return false;
        }
        if matches!(key, Key::Text(' ')) {
            if self.level == Level::Files && self.can_expand() {
                self.full = !self.full;
            }
            return true;
        }
        if self.full {
            match key {
                Key::Cancel => self.full = false,
                Key::Left | Key::Right => {
                    let next = if matches!(key, Key::Left) {
                        (0..self.index).rev().find(|&i| self.files[i].has_patch())
                    } else {
                        (self.index + 1..self.files.len()).find(|&i| self.files[i].has_patch())
                    };
                    if let Some(next) = next {
                        self.index = next;
                        self.reset_preview();
                    }
                }
                _ => scroll(&mut self.offset, page, key),
            }
            return true;
        }
        match (self.level, key) {
            (Level::Tree, Key::Right) => {
                // Consume Right even on an empty list so the command bar cannot take focus.
                if self.has_items() {
                    self.level = Level::Files;
                }
            }
            (Level::Tree, _) => return false,
            (Level::Files, Key::Left | Key::Cancel) => self.level = Level::Tree,
            (Level::Files, Key::Right | Key::Enter) => {}
            (_, Key::Tab | Key::BackTab) => self.level = Level::Tree,
            (_, Key::Text(_) | Key::Help) => return false,
            (Level::Files, _) => {
                let old = self.index;
                scroll(&mut self.index, page, key);
                self.index = self.index.min(self.files.len().saturating_sub(1));
                if old != self.index {
                    self.reset_preview()
                }
            }
        }
        true
    }
    pub fn list(&self, width: usize, page: usize, style: &Style) -> Vec<String> {
        if !self.loaded() {
            return Vec::new();
        }
        if self.files.is_empty() {
            return vec![style.dim(&fit("No file changes found", width))];
        }
        let mut lines = Vec::new();
        let mut previous = String::new();
        let mut selected = 0;
        for (index, item) in self.files.iter().enumerate() {
            let heading = item.section(style);
            if previous != heading {
                let tone = match item.direction {
                    Direction::Blocked => Style::error,
                    Direction::Incoming => Style::cyan,
                    Direction::Outgoing => Style::repo,
                    Direction::Local => Style::warn,
                    Direction::Unknown => Style::dim,
                };
                lines.push(tone(style, &fit(&heading, width)));
                previous = heading;
            }
            let active = index == self.index;
            let prefix = if active && self.active() { ">" } else { " " };
            let mut label = fit(&format!("{prefix} {}", item.title), width);
            if label.ends_with('…')
                && let Some((_, name)) = item.title.rsplit_once('/')
            {
                label = fit(&format!("{prefix} …/{name}"), width);
            }
            if active {
                selected = lines.len()
            }
            lines.push(if active && self.level == Level::Files {
                style.focus(&label)
            } else {
                style.text(&label)
            });
        }
        let first = (selected + 1).saturating_sub(page);
        lines.into_iter().skip(first).take(page).collect()
    }
    fn detail(&mut self, width: usize, page: usize, style: &Style) -> Vec<String> {
        if !self.loaded() {
            return Vec::new();
        }
        let Some(item) = self.files.get(self.index) else {
            return vec![
                style.title("File details"),
                style.dim("No differences to show"),
            ];
        };
        let name = item.detail_title();
        let mut lines = Vec::new();
        if self.full {
            lines.push(style.title(&fit(&item.section(style), width)));
        } else {
            for part in crate::report::wrap_words(&item.owner(), width) {
                lines.push(style.repo(&fit(&part, width)));
            }
            lines.push(style.horizontal_rule(width));
        }
        if !self.full || fit(name, width) != name {
            for part in crate::report::wrap_words(name, width) {
                lines.push(style.file(&fit(&part, width)));
            }
        }
        if !self.full && item.has_patch() {
            let category = match item.direction {
                Direction::Incoming => "Incoming",
                Direction::Outgoing => "Outgoing",
                _ => "Local edits",
            };
            lines.push(style.dim(&fit(
                &if item.source == "Archive" {
                    item.section(style)
                } else {
                    format!("Project code · {category}")
                },
                width,
            )));
        }
        for line in item.description.lines() {
            for text in crate::report::wrap_words(line, width) {
                lines.push(style.text(&fit(&text, width)))
            }
        }
        if self.full {
            lines.push(style.horizontal_rule(width));
        }
        let labels = match item.direction {
            Direction::Incoming => ("Base", "Remote"),
            Direction::Outgoing => ("Base", "Committed"),
            _ => ("HEAD", "Local"),
        };
        if self.full {
            lines.extend(changes::render(&self.patch, width, labels, style));
        }
        if !self.full {
            return lines;
        }
        let count = |files: &[Item]| files.iter().filter(|file| file.has_patch()).count();
        let title = format!(
            "Diff {}/{} · {}",
            count(&self.files[..=self.index]),
            count(&self.files),
            name
        );
        window(
            Some(title),
            &lines,
            &mut self.offset,
            page,
            width,
            Focus::Detail,
            style,
        )
    }
    pub fn draw(
        &mut self,
        rows: &mut Vec<String>,
        tree: &[String],
        facts: &[String],
        panes: Option<&super::board::Columns>,
        size: (usize, usize),
        style: &Style,
    ) {
        let (width, page) = size;

        if self.full {
            let mut shown = self.detail(width, page, style);
            shown.resize(page, String::new());
            rows.extend(shown);
            return;
        }
        if let Some(panes) = panes {
            let (left, right) = panes.widths;
            // Reserve the same rows for the selected target as focus moves into its files.
            let keep = facts
                .iter()
                .take_while(|line| !line.is_empty())
                .count()
                .min(page.saturating_sub(4))
                .min(5);
            let mut middle = facts[..keep].to_vec();
            middle.push(String::new());
            middle.extend(self.list(right, page.saturating_sub(middle.len()), style));
            middle.push(String::new());
            middle.extend_from_slice(&facts[keep..]);
            let preview_width = width.saturating_sub(left + right + 6);
            let preview = if preview_width > 0 {
                self.detail(preview_width, page, style)
            } else {
                Vec::new()
            };
            for i in 0..page {
                let line = |v: &[String]| v.get(i).cloned().unwrap_or_default();
                let content = if preview_width > 0 {
                    beside_with(&line(&middle), right, &line(&preview), &panes.second)
                } else {
                    line(&middle)
                };
                rows.push(beside_with(&line(tree), left, &content, &panes.first));
            }
        } else {
            let mut files = self.list(width, page, style);
            files.resize(page, String::new());
            rows.extend(files);
        }
    }
}
