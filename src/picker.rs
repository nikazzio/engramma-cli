//! Shared terminal controls. Each screen reserves its header and footer before paging the body.
mod banner;
pub(crate) mod board;
mod button;
pub(crate) mod changes;
mod choose;
mod field;
pub(crate) mod findings;
mod frame;
mod inspector;
mod layout;
pub(crate) mod plan;
mod scan;
mod terminal;
use crate::{Result, report, style::Style};
pub(crate) use button::Button;
pub(crate) use choose::{Chooser, SelectionState, choose, choose_many};
use field::Field;
pub(crate) use findings::Finding;
pub(crate) use layout::Pane;
use layout::{Header, fit};
pub(crate) use scan::{ScanBrowser, ScanProgress, phase, scan_count};
use std::io::Write as _;
pub(crate) use terminal::{AppSession, copy, in_app, scope};
use terminal::{Key, Terminal, draw, wait_for_key};

pub(crate) type TextStyle = fn(&Style, &str) -> String;
pub(crate) type Line = (TextStyle, String);

/// A text asked in an app screen.
pub(crate) struct Question<'a> {
    pub(crate) title: &'a str,
    pub(crate) prompt: &'a str,
    /// Shown below the prompt, for example what an empty answer means.
    pub(crate) hint: &'a str,
}

pub(crate) fn input(title: &str, prompt: &str, style: &Style) -> Result<Option<String>> {
    edit(title, prompt, "", style)
}

pub(crate) fn edit(
    title: &str,
    prompt: &str,
    initial: &str,
    style: &Style,
) -> Result<Option<String>> {
    let question = Question {
        title,
        prompt,
        hint: "",
    };
    type_in(&question, initial, style, |value| {
        value.is_empty().then(String::new)
    })
}

/// Asks until the check accepts the answer. The reason of a refusal stays above the
/// text, which can be corrected. An empty answer goes through the check too.
pub(crate) fn ask(
    question: &Question,
    initial: &str,
    style: &Style,
    check: impl Fn(&str) -> Result<()>,
) -> Result<Option<String>> {
    let answer = type_in(question, initial, style, |value| {
        check(value).err().map(|error| error.reason().to_owned())
    })?;
    Ok(answer.map(|value| value.trim().to_owned()))
}

/// The check gets the trimmed text and returns the reason of a refusal.
fn type_in(
    question: &Question,
    initial: &str,
    style: &Style,
    refuse: impl Fn(&str) -> Option<String>,
) -> Result<Option<String>> {
    let mut terminal = Terminal::open(true)?;
    let answer = type_text(&mut terminal, question, initial, style, refuse);
    // The other screens have no cursor.
    terminal.file.write_all(b"\x1b[?25l")?;
    answer
}

fn type_text(
    terminal: &mut Terminal,
    question: &Question,
    initial: &str,
    style: &Style,
    refuse: impl Fn(&str) -> Option<String>,
) -> Result<Option<String>> {
    let mut previous = Vec::new();
    let mut field = Field::new(initial);
    let mut refused = String::new();
    let header = Header::new(question.title, "", question.prompt);
    loop {
        let (height, width) = terminal.size();
        let columns = width.saturating_sub(1);
        let mut rows = header.rows(height, columns, style, "");
        let (tone, note): (TextStyle, _) = if refused.is_empty() {
            (Style::dim, question.hint.to_owned())
        } else {
            (Style::warn, format!("{} {refused}", style.warning_icon()))
        };
        // The text being typed always keeps a row.
        let room = height.saturating_sub(rows.len() + 2);
        rows.extend(
            report::wrap_words(&note, columns)
                .iter()
                .take(room)
                .map(|line| tone(style, &fit(line, columns))),
        );
        let (lines, (line, column)) = field.lines(columns);
        let room = height.saturating_sub(rows.len() + 1).max(1);
        // The line of the cursor is always on the screen.
        let hidden = (line + 1).saturating_sub(room);
        let cursor = (rows.len() + line - hidden + 1, column + 1);
        rows.extend(
            lines
                .iter()
                .skip(hidden)
                .take(room)
                .map(|line| style.text(line)),
        );
        rows.resize(height.saturating_sub(1).max(1), String::new());
        if height > 1 {
            rows.push(style.dim(&fit(
                "←→ Move · Enter continue · Ctrl-U clear · Esc cancel",
                columns,
            )));
        }
        draw(&mut terminal.file, &mut previous, rows)?;
        write!(terminal.file, "\x1b[{};{}H\x1b[?25h", cursor.0, cursor.1)?;
        match wait_for_key(terminal, (height, width))? {
            Key::Cancel => return Ok(None),
            Key::Enter => {
                let value = field.text();
                match refuse(value.trim()) {
                    None => return Ok(Some(value)),
                    Some(reason) => refused = reason,
                }
            }
            key => field.press(&key),
        }
    }
}
