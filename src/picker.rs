use crate::{Error, Result, report, style::Style};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    termios::{OptionalActions, Termios, tcgetattr, tcgetwinsize, tcsetattr},
};
use signal_hook::{
    consts::{SIGHUP, SIGINT, SIGTERM},
    flag,
};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::unix::process::ExitStatusExt,
    process::ExitStatus,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};
use unicode_width::UnicodeWidthChar;

struct SignalHandlers {
    received: Arc<AtomicUsize>,
    default_action: Arc<AtomicBool>,
}

impl SignalHandlers {
    fn shared() -> io::Result<&'static Self> {
        static HANDLERS: OnceLock<io::Result<SignalHandlers>> = OnceLock::new();
        let handlers = HANDLERS.get_or_init(|| {
            let handlers = Self {
                received: Arc::new(AtomicUsize::new(0)),
                default_action: Arc::new(AtomicBool::new(true)),
            };
            for signal in [SIGHUP, SIGINT, SIGTERM] {
                flag::register_conditional_default(signal, handlers.default_action.clone())?;
                flag::register_usize(signal, handlers.received.clone(), signal as usize)?;
            }
            Ok(handlers)
        });
        handlers
            .as_ref()
            .map_err(|error| io::Error::other(error.to_string()))
    }

    fn begin(&self) {
        self.received.store(0, Ordering::SeqCst);
        self.default_action.store(false, Ordering::SeqCst);
    }

    fn end(&self) {
        self.default_action.store(true, Ordering::SeqCst);
    }

    fn check(&self) -> Result<()> {
        let signal = self.received.load(Ordering::Relaxed) as i32;
        if signal == 0 {
            Ok(())
        } else {
            Err(Error::invalid_status(ExitStatus::from_raw(signal)))
        }
    }
}

struct Terminal {
    file: File,
    original: Termios,
    pending_escape: bool,
    signals: &'static SignalHandlers,
}

impl Terminal {
    fn open() -> io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).open("/dev/tty")?;
        let original = tcgetattr(&file)?;
        let signals = SignalHandlers::shared()?;
        let mut raw = original.clone();
        raw.make_raw();
        signals.begin();
        if let Err(error) = tcsetattr(&file, OptionalActions::Now, &raw) {
            signals.end();
            return Err(error.into());
        }
        let mut terminal = Self {
            file,
            original,
            pending_escape: false,
            signals,
        };
        terminal.file.write_all(b"\x1b[?1049h\x1b[?25l")?;
        Ok(terminal)
    }

    fn size(&self) -> (usize, usize) {
        tcgetwinsize(&self.file).map_or((24, 80), |size| {
            (
                if size.ws_row == 0 {
                    24
                } else {
                    usize::from(size.ws_row)
                },
                if size.ws_col == 0 {
                    80
                } else {
                    usize::from(size.ws_col)
                },
            )
        })
    }

    fn byte(&mut self, millis: i64) -> Result<Option<u8>> {
        self.signals.check()?;
        let wait = Timespec {
            tv_sec: millis / 1000,
            tv_nsec: (millis % 1000) * 1_000_000,
        };
        let mut fds = [PollFd::new(&self.file, PollFlags::IN)];
        match poll(&mut fds, Some(&wait)) {
            Ok(0) | Err(Errno::INTR) => {
                self.signals.check()?;
                Ok(None)
            }
            Err(error) => Err(io::Error::from(error).into()),
            Ok(_) => {
                let mut byte = [0];
                self.file.read_exact(&mut byte)?;
                Ok(Some(byte[0]))
            }
        }
    }

    fn key(&mut self) -> Result<Key> {
        let byte = if std::mem::take(&mut self.pending_escape) {
            0x1b
        } else {
            let Some(byte) = self.byte(150)? else {
                return Ok(Key::Idle);
            };
            byte
        };
        let key = match byte {
            3 => return Err(Error::invalid_status(ExitStatus::from_raw(SIGINT))),
            b'\r' | b'\n' => Key::Enter,
            0x7f | 8 => Key::Backspace,
            0x15 => Key::Clear,
            b'?' => Key::Help,
            0x1b => self.escape()?,
            0x20..=0x7e => Key::Text(char::from(byte)),
            0xc2..=0xf4 => {
                let length = if byte < 0xe0 {
                    2
                } else if byte < 0xf0 {
                    3
                } else {
                    4
                };
                let mut bytes = [0; 4];
                bytes[0] = byte;
                for next in &mut bytes[1..length] {
                    let Some(byte) = self.byte(150)? else {
                        return Ok(Key::Idle);
                    };
                    *next = byte;
                }
                std::str::from_utf8(&bytes[..length])
                    .ok()
                    .and_then(|text| text.chars().next())
                    .filter(|letter| !letter.is_control())
                    .map_or(Key::Idle, Key::Text)
            }
            _ => Key::Idle,
        };
        Ok(key)
    }

    fn escape(&mut self) -> Result<Key> {
        let Some(prefix) = self.byte(25)? else {
            return Ok(Key::Cancel);
        };
        if !matches!(prefix, b'[' | b'O') {
            self.pending_escape = prefix == 0x1b;
            return Ok(Key::Cancel);
        }
        let mut sequence = Vec::new();
        while sequence.len() < 12 {
            let Some(byte) = self.byte(100)? else {
                break;
            };
            sequence.push(byte);
            if (0x40..=0x7e).contains(&byte) {
                break;
            }
        }
        Ok(match sequence.as_slice() {
            b"A" => Key::Up,
            b"B" => Key::Down,
            b"C" => Key::Right,
            b"D" => Key::Left,
            b"H" | b"1~" | b"7~" => Key::Home,
            b"F" | b"4~" | b"8~" => Key::End,
            b"5~" => Key::PageUp,
            b"6~" => Key::PageDown,
            b"M" => Key::Enter,
            _ => Key::Idle,
        })
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.file.write_all(b"\x1b[0m\x1b[?25h\x1b[?1049l");
        let _ = tcsetattr(&self.file, OptionalActions::Now, &self.original);
        self.signals.end();
    }
}

enum Key {
    Idle,
    Enter,
    Cancel,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Clear,
    Backspace,
    Help,
    Text(char),
}

fn fit(text: &str, max_width: usize) -> String {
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

pub(crate) fn select(title: &str, labels: &[String], style: &Style) -> Result<Option<usize>> {
    Ok(menu(title, labels, Menu::Select, style)?.and_then(|items| items.first().copied()))
}

pub(crate) fn multi(
    title: &str,
    labels: &[String],
    chosen: &[usize],
    style: &Style,
) -> Result<Option<Vec<usize>>> {
    menu(title, labels, Menu::Multi(chosen), style)
}

pub(crate) type TextStyle = fn(&Style, &str) -> String;

pub(crate) struct InspectEntry {
    pub(crate) label: String,
    pub(crate) title: String,
    pub(crate) tone: TextStyle,
    pub(crate) lines: Vec<(TextStyle, String)>,
}

#[derive(Clone, Copy)]
pub(crate) struct InspectView<'a> {
    pub(crate) title: &'a str,
    pub(crate) scope: &'a str,
    pub(crate) overview: &'a str,
    pub(crate) entries: &'a [InspectEntry],
}

pub(crate) fn inspect(view: InspectView<'_>, style: &Style) -> Result<()> {
    let labels = view
        .entries
        .iter()
        .map(|entry| entry.label.clone())
        .collect::<Vec<_>>();
    menu(view.title, &labels, Menu::Inspect(view), style)?;
    Ok(())
}

enum Menu<'a> {
    Select,
    Multi(&'a [usize]),
    Inspect(InspectView<'a>),
}

fn draw(terminal: &mut Terminal, previous: &mut Vec<String>, rows: Vec<String>) -> io::Result<()> {
    use std::fmt::Write as _;
    let mut frame = String::new();
    for (index, line) in rows.iter().enumerate() {
        if previous.get(index) != Some(line) {
            let _ = write!(frame, "\x1b[{};1H{line}\x1b[K", index + 1);
        }
    }
    terminal.file.write_all(frame.as_bytes())?;
    *previous = rows;
    Ok(())
}

fn wait_for_key(terminal: &mut Terminal, size: (usize, usize)) -> Result<Key> {
    loop {
        match terminal.key()? {
            Key::Idle if terminal.size() == size => {}
            key => return Ok(key),
        }
    }
}

fn detail(
    terminal: &mut Terminal,
    view: InspectView<'_>,
    entry: &InspectEntry,
    style: &Style,
) -> Result<()> {
    let mut previous = Vec::new();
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
        let summary_rows = summary_rows(view, height, style, columns);
        let header_rows = 1 + summary_rows.len();
        let page = height.saturating_sub(header_rows + 1);
        let last = lines.len().saturating_sub(page);
        offset = offset.min(last);
        let mut rows = vec![String::new(); height];
        let breadcrumb = format!("{} › {}", view.title, entry.title);
        rows[0] = style.title(&fit(&breadcrumb, columns));
        for (row, line) in rows.iter_mut().skip(1).zip(summary_rows) {
            *row = line;
        }
        for (row, (tone, line)) in rows
            .iter_mut()
            .skip(header_rows)
            .take(page)
            .zip(lines.iter().skip(offset))
        {
            *row = tone(style, &fit(line, columns));
        }
        if height > 1 {
            let shown = lines.len().min(offset + page);
            rows[height - 1] = style.dim(&fit(
                &format!(
                    "←/Esc back · ↑/↓ scroll · PgUp/PgDn · {shown}/{}",
                    lines.len()
                ),
                columns,
            ));
        }
        draw(terminal, &mut previous, rows)?;
        match wait_for_key(terminal, (height, width))? {
            Key::Cancel | Key::Left => return Ok(()),
            Key::Up => offset = offset.saturating_sub(1),
            Key::Down => offset += 1,
            Key::Home => offset = 0,
            Key::End => offset = last,
            Key::PageUp => offset = offset.saturating_sub(page),
            Key::PageDown => offset += page,
            _ => {}
        }
    }
}

fn summary_rows(view: InspectView<'_>, height: usize, style: &Style, width: usize) -> Vec<String> {
    let mut rows = Vec::new();
    if height >= 8 {
        rows.push(style.dim(&fit(view.scope, width)));
    }
    if height >= 6 {
        rows.push(style.text(&fit(view.overview, width)));
    }
    rows
}

fn menu(
    title: &str,
    labels: &[String],
    mode: Menu<'_>,
    style: &Style,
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
    let mut terminal = Terminal::open()?;
    let mut previous: Vec<String> = Vec::new();
    let folded: Vec<_> = labels.iter().map(|label| label.to_lowercase()).collect();
    let mut query = String::new();
    let mut cursor = 0usize;
    let mut help = false;
    loop {
        let (height, width) = terminal.size();
        let view = match mode {
            Menu::Inspect(view) => Some(view),
            _ => None,
        };
        let summary_rows = view.map_or_else(Vec::new, |view| {
            summary_rows(view, height, style, width.saturating_sub(1))
        });
        let first = 3 + summary_rows.len();
        let page = height.saturating_sub(first + 1).max(1);
        let needle = query.to_lowercase();
        let matching: Vec<_> = folded
            .iter()
            .enumerate()
            .filter_map(|(index, label)| label.contains(&needle).then_some(index))
            .collect();
        cursor = cursor.min(matching.len().saturating_sub(1));
        let start = (cursor + 1).saturating_sub(page);
        let mut rows = vec![String::new(); height];
        let mut row = |number, tone: fn(&Style, &str) -> String, text: &str| {
            if number > 0 && number <= height && width > 1 {
                rows[number - 1] = tone(style, &fit(text, width - 1));
            }
        };
        let plain = |_: &Style, text: &str| text.to_owned();
        let selected_row = |style: &Style, text: &str| {
            if style.uses_color() {
                format!("\x1b[7m{text}\x1b[0m")
            } else {
                text.to_owned()
            }
        };
        row(
            1,
            Style::title,
            &format!("{title}   {}/{} visible", matching.len(), labels.len()),
        );
        row(first - 1, plain, &format!("Type to filter: {query}"));
        for (index, &label) in matching.iter().enumerate().skip(start).take(page) {
            let selected = index == cursor;
            let tone = match mode {
                Menu::Inspect(view) => view.entries[label].tone,
                _ if selected => selected_row,
                _ => plain,
            };
            row(
                index - start + first,
                tone,
                &format!(
                    "{} {}{}",
                    if selected { ">" } else { " " },
                    if multiple {
                        if checked.contains(&label) {
                            "[x] "
                        } else {
                            "[ ] "
                        }
                    } else {
                        ""
                    },
                    labels[label]
                ),
            );
        }
        if matching.is_empty() {
            row(
                first,
                plain,
                "No matches. Press Ctrl-U to clear the filter.",
            );
        }
        row(
            height,
            Style::dim,
            if help {
                "Home/End first/last  PgUp/PgDn page  Ctrl-U clear  ? close help"
            } else if view.is_some() {
                "↑/↓ move · →/Enter inspect · Esc close · ? help"
            } else if multiple {
                "Up/Down  Space toggle  Enter accept  Esc cancel  ? help"
            } else {
                "Up/Down  Enter select  Esc cancel  ? help"
            },
        );
        for (row, line) in rows.iter_mut().skip(1).zip(summary_rows) {
            *row = line;
        }
        draw(&mut terminal, &mut previous, rows)?;
        match wait_for_key(&mut terminal, (height, width))? {
            Key::Cancel => return Ok(None),
            Key::Enter if multiple => return Ok(Some(checked.into_iter().collect())),
            key @ (Key::Enter | Key::Right)
                if !matching.is_empty() && (matches!(key, Key::Enter) || view.is_some()) =>
            {
                let index = matching[cursor];
                if let Some(view) = view {
                    detail(&mut terminal, view, &view.entries[index], style)?;
                    previous.clear();
                } else if matches!(mode, Menu::Select) {
                    return Ok(Some(vec![index]));
                }
            }
            Key::Text(' ') if multiple && !matching.is_empty() => {
                let item = matching[cursor];
                if !checked.remove(&item) {
                    checked.insert(item);
                }
            }
            Key::Up => cursor = cursor.saturating_sub(1),
            Key::Down => cursor += 1,
            Key::Home => cursor = 0,
            Key::End => cursor = matching.len().saturating_sub(1),
            Key::PageUp => cursor = cursor.saturating_sub(page),
            Key::PageDown => cursor += page,
            Key::Clear => {
                query.clear();
                cursor = 0;
            }
            Key::Backspace => {
                query.pop();
                cursor = 0;
            }
            Key::Help => help = !help,
            Key::Text(letter) => {
                query.push(letter);
                cursor = 0;
            }
            Key::Enter | Key::Left | Key::Right | Key::Idle => {}
        }
    }
}
