use super::{
    InspectView,
    terminal::{APP, in_app},
};
use crate::{report, style::Style};
use std::collections::BTreeSet;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub(super) fn fit(text: &str, max_width: usize) -> String {
    let mut cells: Vec<(char, usize)> = Vec::new();
    let mut width = 0;
    for mut letter in text.chars() {
        if letter.is_control() {
            letter = '?';
        }
        let size = letter.width().unwrap_or(1);
        if width + size > max_width {
            while width >= max_width {
                let Some((_, size)) = cells.pop() else {
                    break;
                };
                width -= size;
            }
            return cells
                .into_iter()
                .map(|(letter, _)| letter)
                .chain(['…'])
                .collect();
        }
        if size > 0 || !cells.is_empty() {
            cells.push((letter, size));
            width += size;
        }
    }
    cells.into_iter().map(|(letter, _)| letter).collect()
}

fn summary_rows(
    scope: &str,
    overview: &str,
    height: usize,
    style: &Style,
    width: usize,
) -> Vec<String> {
    let mut rows = Vec::new();
    if height >= 8 {
        let lines = report::wrap_words(scope, width);
        if height >= 12 && lines.len() == 2 {
            rows.extend(lines.iter().map(|line| style.dim(line)));
        } else {
            rows.push(style.dim(&fit(scope, width)));
        }
    }
    if height >= 6 {
        let wrapped = report::wrap_words(overview, width);
        if height >= 12 && wrapped.len() == 2 {
            rows.extend(wrapped.iter().map(|line| style.text(line)));
        } else {
            rows.push(style.text(&fit(overview, width)));
        }
    }
    if height >= 7 {
        rows.push(style.brand_rule(width));
    }
    rows
}

pub(super) struct Header {
    target: Option<(String, Option<String>)>,
    pub(super) title: String,
    scope: String,
    overview: String,
    banner: Option<super::banner::Banner>,
}

impl Header {
    pub fn tall(&self, height: usize, columns: usize) -> bool {
        self.banner.is_some() && super::banner::Banner::fits(height, columns)
    }

    pub fn new(title: &str, scope: &str, overview: &str) -> Self {
        let mut header = Self {
            target: None,
            title: title.into(),
            scope: scope.into(),
            overview: overview.into(),
            banner: super::banner::Banner::load(),
        };
        APP.with_borrow(|context| {
            let Some(context) = context else { return };
            let section = context.section;
            header.target.clone_from(&context.target);
            if title != "Engramma" && !title.starts_with("Engramma › ") {
                header.title = if section.is_empty()
                    || title == section
                    || title.starts_with(&format!("{section} "))
                {
                    format!("Engramma › {title}")
                } else {
                    format!("Engramma › {section} › {title}")
                };
            }
            if scope.is_empty() || overview.is_empty() {
                let (archive, summary) = match crate::archive::select(context.directory.as_deref())
                {
                    Ok(dir) => (
                        format!("Archive · {}", crate::config::short(&dir)),
                        crate::status::home_summary(&dir).unwrap_or_else(|_| {
                            "Archive status unavailable. Open Check for details.".into()
                        }),
                    ),
                    Err(_) => (
                        "No archive configured".into(),
                        "Open Setup Wizard to connect or create an archive.".into(),
                    ),
                };
                if scope.is_empty() {
                    header.scope = archive;
                }
                if overview.is_empty() {
                    header.overview = summary;
                }
            }
        });
        header
    }

    /// Breadcrumb and target, for screens that draw their own facts below.
    pub fn title_rows(&self, height: usize, columns: usize, style: &Style) -> Vec<String> {
        let path = self.target.as_ref().map(|(workspace, repo)| {
            let target = repo
                .as_ref()
                .map_or_else(|| workspace.clone(), |repo| format!("{workspace} › {repo}"));
            match self.title.split_once(" › ") {
                Some((app, screen)) => format!("{app} › {target} › {screen}"),
                None => format!("{} › {target}", self.title),
            }
        });
        let in_path = path
            .as_ref()
            .is_some_and(|path| path.width() + 2 <= columns);
        let title = match path {
            Some(path) if in_path => path,
            _ => breadcrumb(&self.title, columns),
        };
        let mut rows = Vec::new();
        if let Some(banner) = &self.banner
            && self.tall(height, columns)
        {
            rows.extend(banner.rows(height, columns, style));
            rows.push(style.brand_rule(columns));
        }
        rows.push(if let Some(path) = title.strip_prefix("Engramma") {
            if let Some((parents, leaf)) = path.rsplit_once(" › ") {
                format!(
                    "{}{}{}",
                    style.brand(),
                    style.dim(&format!("{parents} › ")),
                    if style.uses_color() && title.width() + 2 <= columns {
                        style.focus(&format!(" {leaf} "))
                    } else {
                        style.title(leaf)
                    }
                )
            } else {
                format!("{}{}", style.brand(), style.title(path))
            }
        } else {
            style.title(&title)
        });
        // Long names get a row of their own, shortened one by one.
        if let Some((name, repo)) = &self.target
            && !in_path
            && height >= 8
        {
            rows.push(target_line(name, repo.as_deref(), columns, style));
        }
        rows
    }

    pub fn rows(&self, height: usize, columns: usize, style: &Style, message: &str) -> Vec<String> {
        let mut rows = self.title_rows(height, columns, style);
        let overview = if message.is_empty() {
            &self.overview
        } else {
            message
        };
        if !self.scope.is_empty() || !overview.is_empty() {
            rows.extend(summary_rows(&self.scope, overview, height, style, columns));
        }
        rows
    }
}

// Truncate the two names independently so a long workspace cannot hide the repo.
pub(super) fn target_line(
    workspace: &str,
    repo: Option<&str>,
    columns: usize,
    style: &Style,
) -> String {
    let (ws, rs) = if columns >= 52 {
        ("Workspace  ", "   /   Repo  ")
    } else {
        ("WS  ", " / Repo  ")
    };
    let Some(repo) = repo else {
        return format!(
            "{}{}",
            style.dim(&fit(ws, columns)),
            style.bold(&style.changed(&fit(workspace, columns.saturating_sub(ws.width()))))
        );
    };
    if columns < 24 {
        return style.repo(&fit(&format!("{workspace}/{repo}"), columns));
    }
    let space = columns.saturating_sub(ws.width() + rs.width());
    let first = workspace
        .width()
        .min((space / 2).max(space.saturating_sub(repo.width())));
    format!(
        "{}{}{}{}",
        style.dim(ws),
        style.bold(&style.changed(&fit(workspace, first))),
        style.dim(rs),
        style.repo(&fit(repo, space - first))
    )
}

// Drop intermediate levels before truncating the current screen.
fn breadcrumb(path: &str, width: usize) -> String {
    if path.width() <= width {
        return fit(path, width);
    }
    let Some((parent, leaf)) = path.rsplit_once(" › ") else {
        return fit(path, width);
    };
    let section = parent
        .strip_prefix("Engramma › ")
        .unwrap_or(parent)
        .split(" › ")
        .next()
        .unwrap_or(parent);
    let compact = format!("{section} › {leaf}");
    if compact.width() <= width || width >= section.width() + 16 {
        fit(&compact, width)
    } else {
        fit(leaf, width)
    }
}

// Keep the divider in the same column from scope selection through reports.
pub(super) fn pane_widths(columns: usize) -> Option<(usize, usize)> {
    if columns < 75 {
        return None;
    }
    let left = (columns / 2).min(60);
    Some((left, columns - left - 3))
}

pub(super) fn painted(line: &[super::Line], columns: usize, style: &Style) -> String {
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

/// A marked row. The highlight follows the focus, the marker stays on the row.
pub(super) fn list_row(
    (tone, mark): &super::Line,
    label: &str,
    width: usize,
    active: bool,
    focused: bool,
    style: &Style,
) -> String {
    if active {
        let text = fit(&format!("> {mark} {label}"), width);
        let gap = " ".repeat(width.saturating_sub(text.width()));
        if focused {
            style.focus(&format!("{text}{gap}"))
        } else {
            style.title(&text)
        }
    } else {
        let label = fit(label, width.saturating_sub(3 + mark.width()));
        format!("  {} {}", tone(style, mark), style.text(&label))
    }
}

#[derive(Clone)]
pub(crate) struct Pane {
    pub(crate) title: String,
    pub(crate) lines: Vec<super::Line>,
}

pub(super) fn pane_rows(panes: &[Pane], width: usize, style: &Style) -> Vec<String> {
    let mut rows = Vec::new();
    for pane in panes {
        if !rows.is_empty() {
            rows.push(String::new());
        }
        if !pane.title.is_empty() {
            rows.push(style.title(&fit(&pane.title, width)));
        }
        for (tone, text) in &pane.lines {
            if text.is_empty() {
                rows.push(String::new());
            }
            for part in report::wrap_words(text, width) {
                rows.push(tone(style, &fit(&part, width)));
            }
        }
    }
    rows
}

/// Visible width of a row that may already contain color codes.
fn painted_width(row: &str) -> usize {
    let mut width = 0;
    let mut letters = row.chars();
    while let Some(letter) = letters.next() {
        if letter == '\x1b' {
            letters.by_ref().find(char::is_ascii_alphabetic);
        } else {
            width += letter.width().unwrap_or(0);
        }
    }
    width
}

pub(super) fn beside(left: &str, left_width: usize, right: &str, style: &Style) -> String {
    let gap = " ".repeat(left_width.saturating_sub(painted_width(left)));
    let divider = style.rule(if style.ascii_icons() { " | " } else { " │ " });
    format!("{left}{gap}{divider}{right}")
}

fn report_pane(
    entry: &super::InspectEntry,
    width: usize,
    height: usize,
    style: &Style,
) -> Vec<String> {
    let mut lines = vec![style.title(&fit(&entry.title, width))];
    for child in entry.children.iter().take(height) {
        lines.push((child.tone)(style, &fit(&child.label, width)));
    }
    if entry.lines.is_empty() && entry.children.is_empty() {
        lines.push(style.dim("Enter to continue"));
    }
    for (tone, text) in &entry.lines {
        if lines.len() >= height {
            break;
        }
        for part in report::wrap_words(text, width) {
            lines.push(tone(style, &fit(&part, width)));
            if lines.len() >= height {
                break;
            }
        }
    }
    lines
}

pub(super) struct MenuBody<'a> {
    pub labels: &'a [String],
    pub view: Option<InspectView<'a>>,
    pub scoped: bool,
    pub help: bool,
    pub can_filter_attention: bool,
    pub attention_only: bool,
    pub query: &'a str,
    pub checked: Option<&'a BTreeSet<usize>>,
    pub matching: &'a [usize],
    pub cursor: usize,
    pub home: bool,
}

impl MenuBody<'_> {
    pub fn render(
        &self,
        rows: &mut Vec<String>,
        height: usize,
        width: usize,
        page: usize,
        style: &Style,
    ) {
        let columns = width.saturating_sub(1);
        let filter = if self.attention_only {
            "Attention only · Type to filter"
        } else {
            "Type to filter"
        };
        let start = (self.cursor + 1).saturating_sub(page);
        let matches = self.matching.len();
        let mut prompt = if matches > page {
            let end = (start + page).min(matches);
            format!(
                "{}-{end} of {matches} · {filter}: {}",
                start + 1,
                self.query
            )
        } else {
            format!(
                "{filter}: {}   {matches}/{} visible",
                self.query,
                self.labels.len()
            )
        };
        if let Some(items) = self.checked {
            prompt.push_str(&format!(" · {} selected", items.len()));
        }
        let split = self
            .view
            .filter(|_| in_app())
            .and_then(|_| pane_widths(columns));
        let body_start = rows.len();
        let left = split.map_or(columns, |(left, _)| left);
        let mut lengths = Vec::new();
        let prompt = fit(&prompt, left);
        lengths.push(prompt.width());
        rows.push(style.text(&prompt));

        for (index, &label) in self.matching.iter().enumerate().skip(start).take(page) {
            let selected = index == self.cursor;
            let marker = if selected { ">" } else { " " };
            let checkbox = match self.checked {
                Some(items) if items.contains(&label) => "[x] ",
                Some(_) => "[ ] ",
                None => "",
            };
            let line = fit(&format!("{marker} {checkbox}{}", self.labels[label]), left);
            lengths.push(line.width());
            let tone = match self.view {
                _ if selected && (in_app() || self.view.is_none()) => Style::focus,
                Some(view) if !in_app() || view.entries[label].attention => {
                    view.entries[label].tone
                }
                _ => Style::text,
            };
            rows.push(tone(style, &line));
        }
        if self.matching.is_empty() {
            let message = if self.attention_only {
                "No matches. Tab shows all results."
            } else {
                "No matches. Press Ctrl-U to clear the filter."
            };
            rows.push(style.text(&fit(message, columns)));
        }
        if let (Some((_, right)), Some(view), Some(index)) =
            (split, self.view, self.matching.get(self.cursor))
        {
            let pane = report_pane(&view.entries[*index], right, page + 1, style);
            let divider = style.rule(if style.ascii_icons() { " | " } else { " │ " });
            rows.resize(height.saturating_sub(1).max(body_start), String::new());
            for (i, line) in rows[body_start..].iter_mut().enumerate() {
                line.push_str(
                    &" ".repeat(left.saturating_sub(lengths.get(i).copied().unwrap_or(0))),
                );
                line.push_str(&divider);
                if let Some(detail) = pane.get(i) {
                    line.push_str(detail);
                }
            }
        }
        if rows.len() < height {
            rows.resize(height - 1, String::new());
            rows.push(style.dim(&fit(self.footer(width), columns)));
        }
        rows.truncate(height);
    }

    fn footer(&self, width: usize) -> &'static str {
        if self.help {
            "Home/End first/last  PgUp/PgDn page  Ctrl-U clear  ? close help"
        } else if self.can_filter_attention && width < 66 {
            "↑/↓ move · Enter open · Tab filter · Esc back · ? help"
        } else if self.can_filter_attention {
            "↑/↓ move · →/Enter open · Tab attention · ←/Esc back · ? help"
        } else if self.home {
            "↑/↓ move · →/Enter open · Esc quit · ? help"
        } else if self.scoped {
            "↑/↓ move · →/Enter select · ←/Esc back · ? help"
        } else if self.checked.is_some() {
            "Up/Down  Space toggle  Enter accept  Esc cancel  ? help"
        } else {
            "Up/Down  Enter select  Esc cancel  ? help"
        }
    }
}
