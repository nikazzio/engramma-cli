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
        let rule = if style.ascii_icons() { "-" } else { "─" };
        rows.push(style.brand_text(&rule.repeat(width)));
    }
    rows
}

pub(super) struct Header {
    title: String,
    scope: String,
    overview: String,
}

impl Header {
    pub fn new(title: &str, scope: &str, overview: &str) -> Self {
        let mut header = Self {
            title: title.into(),
            scope: scope.into(),
            overview: overview.into(),
        };
        APP.with_borrow(|context| {
            let Some(context) = context else { return };
            let section = context.section;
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

    pub fn rows(&self, height: usize, columns: usize, style: &Style, message: &str) -> Vec<String> {
        let mut rows = vec![style.title(&breadcrumb(&self.title, columns))];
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
        let mut prompt = format!(
            "{filter}: {}   {}/{} visible",
            self.query,
            self.matching.len(),
            self.labels.len()
        );
        if let Some(items) = self.checked {
            prompt.push_str(&format!(" · {} selected", items.len()));
        }
        rows.push(style.text(&fit(&prompt, columns)));

        let start = (self.cursor + 1).saturating_sub(page);
        for (index, &label) in self.matching.iter().enumerate().skip(start).take(page) {
            let selected = index == self.cursor;
            let marker = if selected { ">" } else { " " };
            let checkbox = match self.checked {
                Some(items) if items.contains(&label) => "[x] ",
                Some(_) => "[ ] ",
                None => "",
            };
            let line = fit(
                &format!("{marker} {checkbox}{}", self.labels[label]),
                columns,
            );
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
