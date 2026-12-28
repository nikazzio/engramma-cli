//! One structure for every app screen: a list, its details and a command bar.
//! Tab moves between them, arrows move inside them and Enter runs a command.
use super::{
    Button,
    layout::{beside, fit},
    terminal::Key,
};
use crate::style::Style;
use unicode_width::UnicodeWidthStr;

/// In place of the buttons of a row that has none.
pub(super) const NO_COMMANDS: &str = "  No commands for this row";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Focus {
    List,
    Detail,
    Actions(usize),
}

/// What the current row offers besides its place in the list.
pub(super) struct Areas {
    /// The details need scrolling, or a narrow window hides them.
    pub(super) detail: bool,
    pub(super) actions: usize,
    pub(super) first_action: usize,
}

impl Areas {
    fn after(&self, focus: Focus) -> Focus {
        match focus {
            Focus::List if self.detail => Focus::Detail,
            Focus::List | Focus::Detail if self.actions > 0 => Focus::Actions(self.first_action),
            _ => Focus::List,
        }
    }

    fn before(&self, focus: Focus) -> Focus {
        match focus {
            Focus::List if self.actions > 0 => Focus::Actions(self.first_action),
            Focus::List | Focus::Actions(_) if self.detail => Focus::Detail,
            _ => Focus::List,
        }
    }

    /// Moves the focus. Returns false when the key belongs to the focused area.
    pub(super) fn travel(&self, focus: &mut Focus, key: &Key) -> bool {
        *focus = match (*focus, key) {
            (_, Key::Tab) => self.after(*focus),
            (_, Key::BackTab) => self.before(*focus),
            (Focus::List, Key::Right) => self.after(Focus::List),
            (Focus::Detail, Key::Right) if self.actions > 0 => Focus::Actions(self.first_action),
            (Focus::Detail, Key::Left | Key::Cancel) => Focus::List,
            (Focus::Actions(0), Key::Left) | (Focus::Actions(_), Key::Cancel | Key::Up) => {
                Focus::List
            }
            (Focus::Actions(index), Key::Left) => Focus::Actions(index - 1),
            (Focus::Actions(index), Key::Right) => {
                Focus::Actions((index + 1).min(self.actions.saturating_sub(1)))
            }
            _ => return false,
        };
        true
    }

    pub(super) fn hint(&self, focus: Focus) -> &'static str {
        match (focus, self.after(focus)) {
            (Focus::List, Focus::Detail) => "Tab Details",
            (Focus::List, Focus::Actions(_)) => "Tab Commands",
            (Focus::List, Focus::List) => "",
            (Focus::Detail, Focus::Actions(_)) => "↑↓ Scroll · Tab Commands · ← Back",
            (Focus::Detail, _) => "↑↓ Scroll · ← Back",
            (Focus::Actions(_), _) => "←→ Choose · Enter Run · Tab List · Esc Back",
        }
    }
}

/// Scrolls the details with the usual keys.
pub(super) fn scroll(offset: &mut usize, page: usize, key: &Key) {
    match key {
        Key::Up => *offset = offset.saturating_sub(1),
        Key::Down => *offset += 1,
        Key::PageUp => *offset = offset.saturating_sub(page),
        Key::PageDown => *offset += page,
        Key::Home => *offset = 0,
        Key::End => *offset = usize::MAX / 2,
        _ => {}
    }
}

/// The bar keeps its height while the selection moves, so the list never jumps.
pub(super) fn bar<A>(
    buttons: &[Button<A>],
    focus: Focus,
    height: usize,
    columns: usize,
    style: &Style,
) -> Vec<String> {
    let mut rows = Vec::new();
    if height >= 12 {
        rows.push(style.horizontal_rule(columns));
    }
    let mut row = String::new();
    let mut used = 0;
    // Keep multi-key confirmations visually distinct from shortcut bars.
    let shortcuts = style.uses_color() && buttons.iter().all(|button| button.key.width() == 1);
    for (index, button) in buttons.iter().enumerate() {
        let focused = focus == Focus::Actions(index);
        let key = if button.key.is_empty() {
            String::new()
        } else {
            format!("  {}", button.key)
        };
        let room = columns.saturating_sub(key.width() + 6);
        let name = fit(&button.label, room);
        let text = if shortcuts {
            format!(
                "{} {}  {name}   ",
                if focused { ">" } else { " " },
                button.key
            )
        } else {
            format!("{}[ {name}{key} ]", if focused { ">" } else { " " })
        };
        if used > 0 && used + text.width() + 1 > columns {
            rows.push(std::mem::take(&mut row));
            used = 0;
        }
        if used > 0 {
            row.push(' ');
            used += 1;
        }
        used += text.width();
        row.push_str(&if focused {
            style.focus(&text)
        } else if shortcuts {
            let name = if button.reason.is_some() {
                style.ok(&name)
            } else {
                style.text(&name)
            };
            format!(" {} {name}   ", style.focus(&format!(" {} ", button.key)))
        } else if button.reason.is_some() {
            style.ok(&text)
        } else {
            style.command(&text)
        });
    }
    rows.push(if buttons.is_empty() {
        style.dim(&fit(NO_COMMANDS, columns))
    } else {
        row
    });
    if height >= 16 {
        rows.push(
            buttons
                .iter()
                .find_map(|button| {
                    let reason = button.reason.as_ref()?;
                    Some(style.ok(&fit(
                        &format!("  Next step: {} · {reason}", button.label),
                        columns,
                    )))
                })
                .unwrap_or_default(),
        );
    }
    rows
}

pub(super) struct Body<'a> {
    pub(super) list: Vec<String>,
    pub(super) detail: Vec<String>,
    pub(super) split: Option<(usize, usize)>,
    pub(super) focus: Focus,
    pub(super) page: usize,
    pub(super) style: &'a Style,
}

impl Body<'_> {
    /// Narrow windows show one area at a time. The command bar is always there.
    pub(super) fn render(self, rows: &mut Vec<String>) {
        let empty = String::new();
        for index in 0..self.page {
            let list = self.list.get(index).unwrap_or(&empty);
            let detail = self.detail.get(index).unwrap_or(&empty);
            rows.push(match self.split {
                Some((left, _)) => beside(list, left, detail, self.style),
                None if self.focus == Focus::Detail => detail.clone(),
                None => list.clone(),
            });
        }
    }
}

/// The visible part of the details, with the position when there is more.
pub(super) fn window(
    title: Option<String>,
    body: &[String],
    offset: &mut usize,
    page: usize,
    width: usize,
    focus: Focus,
    style: &Style,
) -> Vec<String> {
    let mut rows = Vec::new();
    let room = page.saturating_sub(usize::from(title.is_some())).max(1);
    *offset = (*offset).min(body.len().saturating_sub(room));
    if let Some(title) = title {
        let position = if body.len() > room {
            format!(
                "  {}-{} of {}",
                *offset + 1,
                (*offset + room).min(body.len()),
                body.len()
            )
        } else {
            String::new()
        };
        let name = fit(&title, width.saturating_sub(position.width() + 1));
        rows.push(format!(
            "{}{}",
            if focus == Focus::Detail {
                style.focus(&name)
            } else {
                style.title(&name)
            },
            style.dim(&position)
        ));
    }
    rows.extend(body.iter().skip(*offset).take(room).cloned());
    rows
}

impl super::Terminal {
    /// Keep the last row for navigation, including after a resize.
    pub(super) fn draw_frame(
        &mut self,
        previous: &mut Vec<String>,
        mut rows: Vec<String>,
        height: usize,
        footer: String,
    ) -> std::io::Result<()> {
        rows.resize(height.saturating_sub(1), String::new());
        rows.push(footer);
        super::draw(&mut self.file, previous, rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn areas(detail: bool, actions: usize) -> Areas {
        Areas {
            detail,
            actions,
            first_action: 0,
        }
    }

    #[test]
    fn tab_visits_the_useful_areas_and_returns_to_the_list() {
        let mut focus = Focus::List;
        let full = areas(true, 2);
        for expected in [Focus::Detail, Focus::Actions(0), Focus::List] {
            assert!(full.travel(&mut focus, &Key::Tab));
            assert_eq!(focus, expected);
        }
        for expected in [Focus::Actions(0), Focus::Detail, Focus::List] {
            full.travel(&mut focus, &Key::BackTab);
            assert_eq!(focus, expected);
        }
        areas(false, 1).travel(&mut focus, &Key::Tab);
        assert_eq!(focus, Focus::Actions(0));
        focus = Focus::List;
        areas(false, 0).travel(&mut focus, &Key::Right);
        assert_eq!(focus, Focus::List);
    }

    #[test]
    fn arrows_choose_a_command_and_leave_from_the_first_one() {
        let mut focus = Focus::Actions(0);
        let areas = areas(true, 2);
        areas.travel(&mut focus, &Key::Right);
        areas.travel(&mut focus, &Key::Right);
        assert_eq!(focus, Focus::Actions(1));
        areas.travel(&mut focus, &Key::Left);
        areas.travel(&mut focus, &Key::Left);
        assert_eq!(focus, Focus::List);
        assert!(!areas.travel(&mut focus, &Key::Left));
        assert!(!areas.travel(&mut focus, &Key::Enter));
    }
}
