//! Selection-driven file list and preview. A single worker discards obsolete requests.
use super::{
    Key,
    changes::{self, Diff},
    fit,
    frame::{Focus, scroll, window},
    layout::beside,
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
    Preview,
}
pub(super) struct Inspector {
    send: mpsc::Sender<(usize, Work)>,
    receive: mpsc::Receiver<(usize, Reply)>,
    generation: Arc<AtomicUsize>,
    selected: Option<usize>,
    files: Vec<Item>,
    patch: Vec<Diff>,
    busy: bool,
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
            busy: false,
            index: 0,
            offset: 0,
            level: Level::Tree,
            full: false,
        }
    }
    fn start(&mut self, job: Option<Work>) {
        let id = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        self.busy = job.is_some_and(|job| self.send.send((id, job)).is_ok());
    }
    fn reset_preview(&mut self) {
        self.offset = 0;
        self.patch.clear();
        self.start(None);
    }
    pub fn update(
        &mut self,
        selected: Option<usize>,
        automatic: bool,
        load: impl FnOnce(usize) -> Request,
    ) {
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
            self.busy = false;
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
        if !self.busy
            && self.patch.is_empty()
            && let Some(item) = self.files.get(self.index)
            && item.has_patch()
            && (self.active() || automatic && item.automatic())
        {
            self.start(Some(Work::Patch(item.clone())));
        }
    }
    pub fn rows_needed(&self) -> usize {
        // A direction heading per file at most, plus the two separators.
        self.files.len().max(1) * 2 + 2
    }
    pub fn loaded(&self) -> bool {
        !self.files.is_empty() || !self.busy
    }
    pub fn busy(&self) -> bool {
        self.busy
    }
    pub fn active(&self) -> bool {
        self.level != Level::Tree || self.full
    }
    pub fn hint(&self) -> &'static str {
        if self.full {
            "↑↓ Scroll · Space Restore · Esc Back"
        } else if self.level == Level::Preview {
            "↑↓ Scroll · Space Expand · ← Files · Esc Back"
        } else {
            "↑↓ File · → Diff · Space Expand · ← Tree · Esc Back"
        }
    }
    pub fn key(&mut self, key: &Key, page: usize) -> bool {
        if self.selected.is_none() {
            return false;
        }
        if matches!(key, Key::Text(' ')) {
            self.full = !self.full;
            return true;
        }
        if self.full {
            if matches!(key, Key::Cancel | Key::Left) {
                self.full = false
            } else {
                scroll(&mut self.offset, page, key)
            }
            return true;
        }
        match (self.level, key) {
            (Level::Tree, Key::Right) => self.level = Level::Files,
            (Level::Tree, _) => return false,
            (Level::Files, Key::Left | Key::Cancel) => self.level = Level::Tree,
            (Level::Files, Key::Right | Key::Enter | Key::Tab) => self.level = Level::Preview,
            (Level::Preview, Key::Left | Key::Cancel | Key::BackTab) => self.level = Level::Files,
            (_, Key::Tab | Key::BackTab) => self.level = Level::Tree,
            (_, Key::Text(_) | Key::Help) => return false,
            (Level::Files, _) => {
                let old = self.index;
                scroll(&mut self.index, page, key);
                if self.files.is_empty() && self.busy {
                    return true;
                }
                self.index = self.index.min(self.files.len().saturating_sub(1));
                if old != self.index {
                    self.reset_preview()
                }
            }
            (Level::Preview, _) => scroll(&mut self.offset, page, key),
        }
        true
    }
    pub fn list(&self, width: usize, page: usize, style: &Style) -> Vec<String> {
        if self.files.is_empty() {
            return vec![style.dim(&fit(
                if self.busy {
                    "Reading changes…"
                } else {
                    "No file changes found"
                },
                width,
            ))];
        }
        let mut lines = Vec::new();
        let mut previous = String::new();
        let mut selected = 0;
        for (index, item) in self.files.iter().enumerate() {
            let heading = item.heading(style);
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
            let prefix = if active { ">" } else { " " };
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
        let Some(item) = self.files.get(self.index) else {
            return vec![
                style.title("Preview"),
                style.dim(if self.busy {
                    "Reading changes…"
                } else {
                    "No differences to show"
                }),
            ];
        };
        let mut lines = vec![style.title(&fit(&item.heading(style), width))];
        if item.has_patch() && fit(&item.title, width.saturating_sub(9)) != item.title {
            for line in crate::report::wrap_words(&item.title, width) {
                lines.push(style.file(&fit(&line, width)));
            }
        }
        for line in item.description.lines() {
            for text in crate::report::wrap_words(line, width) {
                lines.push(style.text(&fit(&text, width)))
            }
        }
        if item.has_patch() {
            lines.push(style.horizontal_rule(width));
        }
        if self.busy {
            lines.push(style.dim("Reading difference…"))
        }
        let labels = match item.direction {
            Direction::Incoming => ("Base", "Remote"),
            Direction::Outgoing => ("Base", "Committed"),
            _ => ("HEAD", "Local"),
        };
        if item.has_patch() && !self.active() && !item.automatic() {
            lines.push(style.command(&fit("→ Inspect file · Space Expand", width)));
        } else {
            lines.extend(changes::render(&self.patch, width, labels, style));
        }
        let title = format!("{}/{} · {}", self.index + 1, self.files.len(), item.title);
        window(
            Some(title),
            &lines,
            &mut self.offset,
            page,
            width,
            if self.full || self.level == Level::Preview {
                Focus::Detail
            } else {
                Focus::List
            },
            style,
        )
    }
    pub fn draw(
        &mut self,
        rows: &mut Vec<String>,
        tree: &[String],
        facts: &[String],
        widths: Option<(usize, usize)>,
        size: (usize, usize),
        style: &Style,
    ) {
        let (width, page) = size;
        let (left, right) = widths.unwrap_or((0, width));
        if self.full || widths.is_none() && self.level == Level::Preview {
            let mut shown = self.detail(width, page, style);
            shown.resize(page, String::new());
            rows.extend(shown);
            return;
        }
        let mut files = self.list(right, page, style);
        if widths.is_none() {
            files.resize(page, String::new());
            rows.extend(files);
        } else {
            let mut middle = Vec::new();
            if !self.active() {
                let keep = facts
                    .iter()
                    .take_while(|line| !line.is_empty())
                    .count()
                    .min(page.saturating_sub(4))
                    .min(5);
                middle.extend_from_slice(&facts[..keep]);
                middle.push(String::new());
                middle.append(&mut files);
                middle.push(String::new());
                middle.extend_from_slice(&facts[keep..]);
            } else {
                middle = files;
            }
            let preview = self.detail(
                width - right - 3 - if left > 0 { left + 3 } else { 0 },
                page,
                style,
            );
            for i in 0..page {
                let line = |v: &[String]| v.get(i).cloned().unwrap_or_default();
                let content = beside(&line(&middle), right, &line(&preview), style);
                rows.push(if left == 0 {
                    content
                } else {
                    beside(&line(tree), left, &content, style)
                });
            }
        }
    }
}
