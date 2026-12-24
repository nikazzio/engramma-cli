//! Shared terminal controls. Each screen reserves its header and footer before paging the body.
mod banner;
pub(crate) mod board;
mod button;
pub(crate) mod changes;
mod findings;
mod layout;
pub(crate) mod plan;
mod scan;
mod terminal;
use crate::{Result, report, style::Style};
pub(crate) use button::Button;
pub(crate) use findings::Finding;
pub(crate) use layout::Pane;
use layout::{Header, MenuBody, fit};
pub(crate) use scan::{ScanBrowser, ScanProgress};
pub(crate) use terminal::{AppSession, in_app, scope};
use terminal::{Key, Terminal, draw, wait_for_key};

pub(crate) fn select_saved(
    title: &str,
    labels: &[String],
    state: &mut SelectionState,
    style: &Style,
) -> Result<Option<usize>> {
    Ok(menu_with_state(
        &mut Terminal::open(true)?,
        title,
        labels,
        Menu::Scope,
        style,
        state,
    )?
    .and_then(|items| items.first().copied()))
}
pub(crate) fn select(title: &str, labels: &[String], style: &Style) -> Result<Option<usize>> {
    Ok(menu(title, labels, Menu::Select, style)?.and_then(|items| items.first().copied()))
}

#[derive(Default)]
pub(crate) struct SelectionState {
    query: String,
    cursor: usize,
}

pub(crate) fn select_overview(
    title: &str,
    scope: &str,
    overview: &str,
    labels: &[String],
    state: &mut SelectionState,
    style: &Style,
) -> Result<Option<usize>> {
    Ok(menu_with_state(
        &mut Terminal::open(true)?,
        title,
        labels,
        Menu::Overview(scope, overview),
        style,
        state,
    )?
    .and_then(|items| items.first().copied()))
}

pub(crate) fn multi(
    title: &str,
    labels: &[String],
    chosen: &[usize],
    style: &Style,
) -> Result<Option<Vec<usize>>> {
    menu(title, labels, Menu::Multi(chosen), style)
}

pub(crate) struct ScopeMenu(Terminal);

impl ScopeMenu {
    pub(crate) fn open() -> Result<Self> {
        Ok(Self(Terminal::open(true)?))
    }

    pub(crate) fn select_with_state(
        &mut self,
        title: &str,
        labels: &[String],
        state: &mut SelectionState,
        style: &Style,
    ) -> Result<Option<usize>> {
        Ok(
            menu_with_state(&mut self.0, title, labels, Menu::Scope, style, state)?
                .and_then(|items| items.first().copied()),
        )
    }
}

pub(crate) type TextStyle = fn(&Style, &str) -> String;
pub(crate) type Line = (TextStyle, String);

pub(crate) struct InspectEntry {
    pub(crate) label: String,
    pub(crate) title: String,
    pub(crate) tone: TextStyle,
    pub(crate) attention: bool,
    pub(crate) lines: Vec<(TextStyle, String)>,
    pub(crate) children: Vec<InspectEntry>,
}

impl InspectEntry {
    fn search_text(&self, text: &mut String) {
        text.push_str(&self.label.to_lowercase());
        for (_, line) in &self.lines {
            text.push(' ');
            text.push_str(&line.to_lowercase());
        }
        for child in &self.children {
            text.push(' ');
            child.search_text(text);
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct InspectView<'a> {
    pub(crate) title: &'a str,
    pub(crate) scope: &'a str,
    pub(crate) overview: &'a str,
    pub(crate) entries: &'a [InspectEntry],
}

pub(crate) fn inspect(view: InspectView<'_>, style: &Style) -> Result<()> {
    inspect_in(&mut Terminal::open(true)?, view, style)
}

pub(crate) struct InspectAction<'a> {
    pub(crate) primary: Option<&'static str>,
    pub(crate) entry: &'a InspectEntry,
    pub(crate) id: usize,
    pub(crate) confirmation: Option<&'a str>,
}

pub(crate) fn inspect_links(
    view: InspectView<'_>,
    title: &str,
    actions: &[InspectAction<'_>],
    style: &Style,
) -> Result<Option<usize>> {
    inspect_menu(&mut Terminal::open(true)?, view, title, actions, style)
}

fn inspect_in(terminal: &mut Terminal, view: InspectView<'_>, style: &Style) -> Result<()> {
    inspect_menu(terminal, view, "", &[], style)?;
    Ok(())
}

fn inspect_menu(
    terminal: &mut Terminal,
    view: InspectView<'_>,
    confirmation_title: &str,
    actions: &[InspectAction<'_>],
    style: &Style,
) -> Result<Option<usize>> {
    inspect_saved(
        terminal,
        view,
        confirmation_title,
        actions,
        style,
        &mut SelectionState::default(),
    )
}

pub(crate) fn inspect_section(
    view: InspectView<'_>,
    actions: &[InspectAction<'_>],
    style: &Style,
    state: &mut SelectionState,
) -> Result<Option<usize>> {
    inspect_saved(&mut Terminal::open(true)?, view, "", actions, style, state)
}

fn inspect_saved(
    terminal: &mut Terminal,
    view: InspectView<'_>,
    confirmation_title: &str,
    actions: &[InspectAction<'_>],
    style: &Style,
    state: &mut SelectionState,
) -> Result<Option<usize>> {
    let labels = view
        .entries
        .iter()
        .map(|entry| entry.label.clone())
        .collect::<Vec<_>>();
    Ok(menu_with_state(
        terminal,
        view.title,
        &labels,
        Menu::Inspect(view, confirmation_title, actions),
        style,
        state,
    )?
    .and_then(|items| items.first().copied()))
}

pub(crate) fn read_report(
    view: InspectView<'_>,
    entry: &InspectEntry,
    style: &Style,
) -> Result<()> {
    let mut terminal = Terminal::open(true)?;
    detail(&mut terminal, view, entry, style)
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

enum Menu<'a> {
    Select,
    Scope,
    Overview(&'a str, &'a str),
    Multi(&'a [usize]),
    Inspect(InspectView<'a>, &'a str, &'a [InspectAction<'a>]),
}

fn detail(
    terminal: &mut Terminal,
    view: InspectView<'_>,
    entry: &InspectEntry,
    style: &Style,
) -> Result<()> {
    let mut previous = Vec::new();
    let breadcrumb = format!("{} › {}", view.title, entry.title);
    let header = Header::new(&breadcrumb, view.scope, view.overview);
    let mut offset = 0usize;
    let mut last_width = 0;
    let mut lines = Vec::new();
    loop {
        let (height, width) = terminal.size();
        let columns = width.saturating_sub(1);
        if width != last_width {
            last_width = width;
            lines = entry
                .lines
                .iter()
                .flat_map(|(tone, text)| {
                    let wrapped = if text.is_empty() {
                        vec![String::new()]
                    } else {
                        text.lines()
                            .flat_map(|line| report::wrap_words(line, columns))
                            .collect()
                    };
                    wrapped.into_iter().map(|line| (*tone, line))
                })
                .collect();
        }
        let mut rows = header.rows(height, columns, style, "");
        let header_rows = rows.len();
        let page = height.saturating_sub(header_rows + 1);
        let last = lines.len().saturating_sub(page);
        offset = offset.min(last);
        rows.resize(height, String::new());
        for (row, (tone, line)) in rows
            .iter_mut()
            .skip(header_rows)
            .take(page)
            .zip(lines.iter().skip(offset))
        {
            *row = tone(style, &fit(line, columns));
        }
        let is_help = view.title == "Help";
        if height > 1 {
            let shown = lines.len().min(offset + page);
            let find = if is_help { " · / find" } else { "" };
            rows[height - 1] = style.dim(&fit(
                &format!(
                    "←/Esc back · ↑/↓ scroll · PgUp/PgDn{find} · {shown}/{}",
                    lines.len()
                ),
                columns,
            ));
        }
        draw(&mut terminal.file, &mut previous, rows)?;
        match wait_for_key(terminal, (height, width))? {
            Key::Cancel | Key::Left => return Ok(()),
            Key::Up => offset = offset.saturating_sub(1),
            Key::Down => offset += 1,
            Key::Home => offset = 0,
            Key::End => offset = last,
            Key::PageUp => offset = offset.saturating_sub(page),
            Key::PageDown => offset += page,
            Key::Text('/') if is_help => {
                if let Some(query) =
                    input_in(terminal, "Find in help", "Search this page", "", style)?
                {
                    let query = query.to_lowercase();
                    if let Some(index) = (0..lines.len())
                        .cycle()
                        .skip(offset + 1)
                        .take(lines.len())
                        .find(|&index| lines[index].1.to_lowercase().contains(&query))
                    {
                        offset = index;
                    }
                }
                previous.clear();
            }
            _ => {}
        }
    }
}

fn menu(
    title: &str,
    labels: &[String],
    mode: Menu<'_>,
    style: &Style,
) -> Result<Option<Vec<usize>>> {
    let mut terminal = Terminal::open(true)?;
    menu_in(&mut terminal, title, labels, mode, style)
}

fn menu_in(
    terminal: &mut Terminal,
    title: &str,
    labels: &[String],
    mode: Menu<'_>,
    style: &Style,
) -> Result<Option<Vec<usize>>> {
    menu_with_state(
        terminal,
        title,
        labels,
        mode,
        style,
        &mut SelectionState::default(),
    )
}

// Confirmation has no text filter. Typing cannot hide Cancel or select a write.
fn confirm_action(
    terminal: &mut Terminal,
    title: &str,
    view: InspectView<'_>,
    action: &InspectAction<'_>,
    style: &Style,
) -> Result<bool> {
    let Some(label) = action.confirmation else {
        return Ok(true);
    };
    if !in_app() {
        let choices = ["Cancel".to_owned(), label.to_owned()];
        return Ok(menu_in(
            terminal,
            title,
            &choices,
            Menu::Overview(view.scope, view.overview),
            style,
        )? == Some(vec![1]));
    }
    let header = Header::new(title, view.scope, view.overview);
    let mut previous = Vec::new();
    let mut apply = false;
    loop {
        let size @ (height, width) = terminal.size();
        let columns = width.saturating_sub(1);
        let mut rows = header.rows(height, columns, style, "");
        for (tone, text) in &action.entry.lines {
            for line in report::wrap_words(text, columns) {
                rows.push(tone(style, &fit(&line, columns)));
            }
        }
        let enough = rows.len() + 3 <= height && columns >= 24;
        if enough {
            if rows.len() + 4 <= height {
                rows.push(String::new());
            }
            for (chosen, text) in [(false, "Cancel"), (true, label)] {
                let selected = apply == chosen;
                let marker = if selected { ">" } else { " " };
                let line = fit(&format!("{marker} {text}"), columns);
                rows.push(if selected {
                    style.focus(&line)
                } else {
                    style.text(&line)
                });
            }
        } else {
            apply = false;
        }
        rows.resize(height.saturating_sub(1), String::new());
        rows.push(style.dim(&fit(
            if enough {
                "Up/Down select · Enter confirm · Esc cancel"
            } else {
                "Enlarge terminal · Esc cancel"
            },
            columns,
        )));
        draw(&mut terminal.file, &mut previous, rows)?;
        match wait_for_key(terminal, size)? {
            Key::Left | Key::Cancel => return Ok(false),
            Key::Up | Key::Home => apply = false,
            Key::Down | Key::End if enough => apply = true,
            Key::Enter if enough => return Ok(apply),
            _ => {}
        }
    }
}

fn menu_with_state(
    terminal: &mut Terminal,
    title: &str,
    labels: &[String],
    mode: Menu<'_>,
    style: &Style,
    state: &mut SelectionState,
) -> Result<Option<Vec<usize>>> {
    let chosen = match mode {
        Menu::Multi(chosen) => Some(chosen),
        _ => None,
    };
    let multiple = chosen.is_some();
    let mut checked = chosen
        .unwrap_or_default()
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    let mut previous: Vec<String> = Vec::new();
    let view = match mode {
        Menu::Inspect(view, ..) => Some(view),
        _ => None,
    };
    let folded: Vec<_> = match view {
        Some(view) => view
            .entries
            .iter()
            .map(|entry| {
                let mut searchable = String::new();
                entry.search_text(&mut searchable);
                searchable
            })
            .collect(),
        None => labels.iter().map(|label| label.to_lowercase()).collect(),
    };
    let SelectionState { query, cursor } = state;
    let scoped = matches!(mode, Menu::Scope | Menu::Overview(..)) || (in_app() && !multiple);
    let (scope, overview) = match mode {
        Menu::Inspect(view, ..) => (view.scope, view.overview),
        Menu::Overview(scope, overview) => (scope, overview),
        _ => ("", ""),
    };
    let header = Header::new(title, scope, overview);
    let mut help = false;
    let can_filter_attention =
        view.is_some_and(|view| !in_app() || view.entries.iter().any(|entry| entry.attention));
    let mut attention_only = false;
    let primary = match mode {
        Menu::Inspect(_, title, actions) if in_app() => actions
            .iter()
            .find(|action| action.primary.is_some())
            .map(|action| (title, action)),
        _ => None,
    };
    loop {
        let (height, width) = terminal.size();
        let mut rows = header.rows(height, width.saturating_sub(1), style, "");
        let page = height.saturating_sub(rows.len() + 2).max(1);
        let needle = query.to_lowercase();
        let matching: Vec<_> = folded
            .iter()
            .enumerate()
            .filter_map(|(index, label)| {
                let show =
                    !attention_only || view.is_some_and(|view| view.entries[index].attention);
                (show && label.contains(&needle)).then_some(index)
            })
            .collect();
        *cursor = (*cursor).min(matching.len().saturating_sub(1));
        MenuBody {
            primary: primary.and_then(|(_, action)| action.primary),
            labels,
            view,
            scoped,
            help,
            can_filter_attention,
            attention_only,
            query,
            checked: multiple.then_some(&checked),
            matching: &matching,
            cursor: *cursor,
            home: title == "Engramma",
        }
        .render(&mut rows, height, width, page, style);
        draw(&mut terminal.file, &mut previous, rows)?;
        match wait_for_key(terminal, (height, width))? {
            Key::Primary => {
                if let (Some((title, action)), Some(view)) = (primary, view) {
                    if confirm_action(terminal, title, view, action, style)? {
                        return Ok(Some(vec![action.id]));
                    }
                    previous.clear();
                }
            }
            Key::Cancel => return Ok(None),
            Key::Left if view.is_some() || scoped || in_app() => return Ok(None),
            Key::Enter if multiple => return Ok(Some(checked.into_iter().collect())),
            key @ (Key::Enter | Key::Right)
                if !matching.is_empty()
                    && (matches!(key, Key::Enter) || view.is_some() || scoped) =>
            {
                let index = matching[*cursor];
                if let Some(view) = view {
                    let entry = &view.entries[index];
                    if let Menu::Inspect(_, title, actions) = mode
                        && let Some(action) = actions
                            .iter()
                            .find(|action| std::ptr::eq(action.entry, entry))
                    {
                        if !confirm_action(terminal, title, view, action, style)? {
                            previous.clear();
                            continue;
                        }
                        return Ok(Some(vec![action.id]));
                    }
                    if entry.children.is_empty() {
                        detail(terminal, view, entry, style)?;
                    } else {
                        let title = format!("{} › {}", view.title, entry.title);
                        let (confirmation_title, actions) = match mode {
                            Menu::Inspect(_, title, actions) => (title, actions),
                            _ => ("", &[][..]),
                        };
                        if let Some(action) = inspect_menu(
                            terminal,
                            InspectView {
                                title: &title,
                                entries: &entry.children,
                                ..view
                            },
                            confirmation_title,
                            actions,
                            style,
                        )? {
                            return Ok(Some(vec![action]));
                        }
                    }
                    previous.clear();
                } else if scoped || matches!(mode, Menu::Select) {
                    return Ok(Some(vec![index]));
                }
            }
            Key::Text(' ') if multiple && !matching.is_empty() => {
                let item = matching[*cursor];
                if !checked.remove(&item) {
                    checked.insert(item);
                }
            }
            Key::Up => *cursor = cursor.saturating_sub(1),
            Key::Down => *cursor += 1,
            Key::Home => *cursor = 0,
            Key::End => *cursor = matching.len().saturating_sub(1),
            Key::PageUp => *cursor = cursor.saturating_sub(page),
            Key::PageDown => *cursor += page,
            Key::Clear => {
                query.clear();
                *cursor = 0;
            }
            Key::Backspace => {
                query.pop();
                *cursor = 0;
            }
            Key::Help => {
                if let Some(entry) = crate::help::for_screen(title) {
                    detail(
                        terminal,
                        InspectView {
                            title: "Help",
                            scope: "",
                            overview: "",
                            entries: &[],
                        },
                        &entry,
                        style,
                    )?;
                    previous.clear();
                } else {
                    help = !help;
                }
            }
            Key::Tab if can_filter_attention => {
                attention_only = !attention_only;
                *cursor = 0;
            }
            Key::Text(letter) => {
                query.push(letter);
                *cursor = 0;
            }
            Key::Enter | Key::Tab | Key::Left | Key::Right | Key::Idle => {}
        }
    }
}
