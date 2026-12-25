//! Picks rows from a list, with the rows, filter and keys of the other screens.
use super::{
    Key, Line, Terminal, fit,
    layout::{Header, list_row},
    wait_for_key,
};
use crate::{Result, style::Style};
use std::collections::BTreeSet;

/// Filter and selected row, kept when a later step returns to the list.
#[derive(Default)]
pub(crate) struct SelectionState {
    filter: Option<String>,
    cursor: usize,
    /// The filter is always open, so letters never need the slash.
    typing: bool,
}

impl SelectionState {
    pub(super) fn typing() -> Self {
        Self {
            filter: Some(String::new()),
            typing: true,
            ..Self::default()
        }
    }
}

/// Keeps one terminal open across consecutive choices.
pub(crate) struct Chooser(Terminal);

impl Chooser {
    pub(crate) fn open() -> Result<Self> {
        Ok(Self(Terminal::open(true)?))
    }

    pub(crate) fn one(
        &mut self,
        title: &str,
        summary: &str,
        labels: &[String],
        state: &mut SelectionState,
        style: &Style,
    ) -> Result<Option<usize>> {
        show(&mut self.0, (title, summary), labels, None, state, style)
    }
}

pub(crate) fn choose(
    title: &str,
    summary: &str,
    labels: &[String],
    state: &mut SelectionState,
    style: &Style,
) -> Result<Option<usize>> {
    Chooser::open()?.one(title, summary, labels, state, style)
}

/// Space marks rows and Enter accepts all of them. Returns None when canceled.
pub(crate) fn choose_many(
    title: &str,
    summary: &str,
    labels: &[String],
    chosen: &[usize],
    style: &Style,
) -> Result<Option<Vec<usize>>> {
    let mut marked = chosen.iter().copied().collect::<BTreeSet<_>>();
    let accepted = show(
        &mut Terminal::open(true)?,
        (title, summary),
        labels,
        Some(&mut marked),
        &mut SelectionState::default(),
        style,
    )?;
    Ok(accepted.map(|_| marked.into_iter().collect()))
}

pub(super) fn show(
    terminal: &mut Terminal,
    (title, summary): (&str, &str),
    labels: &[String],
    mut marked: Option<&mut BTreeSet<usize>>,
    state: &mut SelectionState,
    style: &Style,
) -> Result<Option<usize>> {
    let header = Header::new(title, " ", " ");
    let folded = labels
        .iter()
        .map(|label| label.to_lowercase())
        .collect::<Vec<_>>();
    let mut previous = Vec::new();
    loop {
        let size @ (height, width) = terminal.size();
        let columns = width.saturating_sub(1);
        let query = state.filter.as_deref().unwrap_or_default().to_lowercase();
        let matches = (0..labels.len())
            .filter(|&index| folded[index].contains(&query))
            .collect::<Vec<_>>();
        state.cursor = state.cursor.min(matches.len().saturating_sub(1));

        let mut rows = header.title_rows(height, columns, style);
        let count = marked
            .as_ref()
            .map(|marked| format!("{} selected", marked.len()));
        let facts = [Some(summary.to_owned()), count]
            .into_iter()
            .flatten()
            .filter(|fact| !fact.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        if !facts.is_empty() {
            rows.push(style.text(&fit(&facts, columns)));
        }
        if height >= 9 {
            rows.push(style.brand_rule(columns));
        }
        if let Some(filter) = &state.filter {
            let line = format!("/ {filter} · {} matches", matches.len());
            rows.push(style.title(&fit(&line, columns)));
        }
        let page = height.saturating_sub(rows.len() + 1).max(1);
        let first = (state.cursor + 1).saturating_sub(page);
        for (position, &index) in matches.iter().enumerate().skip(first).take(page) {
            let mark: Line = match &marked {
                Some(marked) if marked.contains(&index) => (Style::ok, "[x]".into()),
                Some(_) => (Style::dim, "[ ]".into()),
                None => (Style::command, style.suggestion().into()),
            };
            rows.push(list_row(
                &mark,
                &labels[index],
                columns,
                position == state.cursor,
                true,
                style,
            ));
        }
        let enter = if marked.is_some() {
            "Space Select · Enter Accept"
        } else {
            "Enter Choose"
        };
        let back = match &state.filter {
            Some(filter) if state.typing && filter.is_empty() => "Type to find · Esc Back",
            Some(_) => "Esc Clear filter",
            None => "← Back · / Find",
        };
        let place = if matches.len() > page {
            format!(" · {} of {}", state.cursor + 1, matches.len())
        } else {
            String::new()
        };
        let footer = format!("↑↓ Move · {enter} · {back}{place}");
        terminal.draw_frame(
            &mut previous,
            rows,
            height,
            style.dim(&fit(&footer, columns)),
        )?;

        let key = wait_for_key(terminal, size)?;
        let selected = matches.get(state.cursor).copied();
        match (key, marked.as_deref_mut()) {
            (Key::Text(' '), Some(marked)) => {
                if let Some(index) = selected
                    && !marked.remove(&index)
                {
                    marked.insert(index);
                }
                continue;
            }
            (Key::Enter, Some(_)) => return Ok(Some(state.cursor)),
            (Key::Enter | Key::Right, None) if selected.is_some() => return Ok(selected),
            (key, _) => {
                if let Some(filter) = &mut state.filter {
                    let edited = match key {
                        Key::Text(letter) => {
                            filter.push(letter);
                            true
                        }
                        Key::Backspace => {
                            filter.pop();
                            true
                        }
                        Key::Left | Key::Cancel if state.typing && filter.is_empty() => {
                            return Ok(None);
                        }
                        Key::Left | Key::Cancel | Key::Clear => {
                            state.filter = state.typing.then(String::new);
                            true
                        }
                        _ => false,
                    };
                    if edited {
                        state.cursor = 0;
                        continue;
                    }
                }
                match key {
                    Key::Left | Key::Cancel => return Ok(None),
                    Key::Up => state.cursor = state.cursor.saturating_sub(1),
                    Key::Down => state.cursor += 1,
                    Key::PageUp => state.cursor = state.cursor.saturating_sub(page),
                    Key::PageDown => state.cursor += page,
                    Key::Home => state.cursor = 0,
                    Key::End => state.cursor = matches.len().saturating_sub(1),
                    Key::Text('/') => state.filter = Some(String::new()),
                    Key::Help => {
                        super::findings::help(terminal, title, style)?;
                        previous.clear();
                    }
                    _ => {}
                }
            }
        }
    }
}
