//! Shared terminal controls. Each screen reserves its header and footer before paging the body.
mod banner;
pub(crate) mod board;
mod button;
pub(crate) mod changes;
mod choose;
pub(crate) mod findings;
mod frame;
mod layout;
pub(crate) mod plan;
mod scan;
mod terminal;
use crate::{Result, report, style::Style};
pub(crate) use button::Button;
pub(crate) use choose::{Chooser, SelectionState, choose, choose_many};
pub(crate) use findings::Finding;
pub(crate) use layout::Pane;
use layout::{Header, fit};
pub(crate) use scan::{ScanBrowser, ScanProgress, phase};
pub(crate) use terminal::{AppSession, copy, in_app, scope};
use terminal::{Key, Terminal, draw, wait_for_key};

pub(crate) type TextStyle = fn(&Style, &str) -> String;
pub(crate) type Line = (TextStyle, String);

pub(crate) fn input(title: &str, prompt: &str, style: &Style) -> Result<Option<String>> {
    edit(title, prompt, "", style)
}

pub(crate) fn edit(
    title: &str,
    prompt: &str,
    initial: &str,
    style: &Style,
) -> Result<Option<String>> {
    input_in(&mut Terminal::open(true)?, title, prompt, initial, style)
}

fn input_in(
    terminal: &mut Terminal,
    title: &str,
    prompt: &str,
    initial: &str,
    style: &Style,
) -> Result<Option<String>> {
    let mut previous = Vec::new();
    let mut value = initial.to_owned();
    let header = Header::new(title, "", prompt);
    loop {
        let (height, width) = terminal.size();
        let columns = width.saturating_sub(1);
        let mut rows = header.rows(height, columns, style, "");
        let lines = report::wrap_words(&format!("> {value}"), columns);
        let room = height.saturating_sub(rows.len() + 1);
        rows.extend(
            lines
                .iter()
                .skip(lines.len().saturating_sub(room))
                .map(|line| style.text(&fit(line, columns))),
        );
        rows.resize(height.saturating_sub(1).max(1), String::new());
        if height > 1 {
            rows.push(style.dim(&fit("Enter continue · Ctrl-U clear · Esc cancel", columns)));
        }
        draw(&mut terminal.file, &mut previous, rows)?;
        match wait_for_key(terminal, (height, width))? {
            Key::Cancel | Key::Left => return Ok(None),
            Key::Enter if !value.trim().is_empty() => return Ok(Some(value)),
            Key::Text(letter) => value.push(letter),
            Key::Help => value.push('?'),
            Key::Backspace => {
                value.pop();
            }
            Key::Clear => value.clear(),
            _ => {}
        }
    }
}
