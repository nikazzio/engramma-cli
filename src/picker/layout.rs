use super::terminal::APP;
use crate::{report, style::Style};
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
    pub(super) tree: Option<super::board::Tree>,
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
            tree: None,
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
                    Err(error) if crate::archive::locate(context.directory.as_deref()).is_ok() => {
                        ("Archive needs attention".into(), error.message)
                    }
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
    pane_rows_with(panes, width, style, |name| style.title(name))
}

pub(super) fn pane_rows_with(
    panes: &[Pane],
    width: usize,
    style: &Style,
    heading: impl Fn(&str) -> String,
) -> Vec<String> {
    let mut rows = Vec::new();
    for pane in panes {
        if !rows.is_empty() {
            rows.push(String::new());
        }
        if !pane.title.is_empty() {
            rows.push(heading(&fit(&pane.title, width)));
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
    beside_with(left, left_width, right, &divider(style))
}

pub(super) fn divider(style: &Style) -> String {
    style.rule(if style.ascii_icons() { " | " } else { " │ " })
}

pub(super) fn beside_with(left: &str, left_width: usize, right: &str, divider: &str) -> String {
    let gap = " ".repeat(left_width.saturating_sub(painted_width(left)));
    format!("{left}{gap}{divider}{right}")
}
