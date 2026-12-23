use crate::{Error, Result, report, style::Style};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    termios::{LocalModes, OptionalActions, Termios, tcgetattr, tcgetwinsize, tcsetattr},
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
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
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
    fn open(raw_input: bool) -> io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).open("/dev/tty")?;
        let original = tcgetattr(&file)?;
        let signals = SignalHandlers::shared()?;
        let mut input = original.clone();
        if raw_input {
            input.make_raw();
        } else {
            input
                .local_modes
                .remove(LocalModes::ECHO | LocalModes::ECHONL);
            input.local_modes.insert(LocalModes::ISIG);
        }
        signals.begin();
        if let Err(error) = tcsetattr(&file, OptionalActions::Now, &input) {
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

    fn enable_raw_input(&self) -> Result<()> {
        self.signals.check()?;
        let mut raw = self.original.clone();
        raw.make_raw();
        tcsetattr(&self.file, OptionalActions::Now, &raw).map_err(io::Error::from)?;
        Ok(())
    }

    fn size(&self) -> (usize, usize) {
        terminal_size(&self.file)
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
            b'\t' => Key::Tab,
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

fn terminal_size(file: &File) -> (usize, usize) {
    tcgetwinsize(file).map_or((24, 80), |size| {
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
    Tab,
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

pub(crate) fn inspect_actions(
    view: InspectView<'_>,
    actions: &[(usize, &str)],
    style: &Style,
) -> Result<Option<usize>> {
    let actions = actions
        .iter()
        .map(|&(index, confirmation)| InspectAction {
            entry: &view.entries[index],
            id: index,
            confirmation: Some(confirmation),
        })
        .collect::<Vec<_>>();
    inspect_links(view, "Confirm archive action", &actions, style)
}

pub(crate) struct InspectAction<'a> {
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
    let labels = view
        .entries
        .iter()
        .map(|entry| entry.label.clone())
        .collect::<Vec<_>>();
    Ok(menu_in(
        terminal,
        view.title,
        &labels,
        Menu::Inspect(view, confirmation_title, actions),
        style,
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
    input_in(&mut Terminal::open(true)?, title, prompt, style)
}

fn input_in(
    terminal: &mut Terminal,
    title: &str,
    prompt: &str,
    style: &Style,
) -> Result<Option<String>> {
    let mut previous = Vec::new();
    let mut value = String::new();
    loop {
        let (height, width) = terminal.size();
        let columns = width.saturating_sub(1);
        let mut rows = vec![String::new(); height];
        for (row, line) in rows.iter_mut().zip([
            style.title(&fit(title, columns)),
            style.text(&fit(prompt, columns)),
            style.text(&fit(&format!("> {value}"), columns)),
            style.dim(&fit("Enter continue · Ctrl-U clear · Esc cancel", columns)),
        ]) {
            *row = line;
        }
        draw(&mut terminal.file, &mut previous, rows)?;
        match wait_for_key(terminal, (height, width))? {
            Key::Cancel => return Ok(None),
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

#[derive(Clone, Default)]
pub(crate) struct ScanProgress(Arc<Mutex<String>>);

impl ScanProgress {
    pub(crate) fn phase(&self, phase: String) {
        if let Ok(mut current) = self.0.lock() {
            *current = phase;
        }
    }

    fn current(&self) -> String {
        self.0
            .lock()
            .map_or_else(|_| String::new(), |phase| phase.clone())
    }
}

struct ScanHeader {
    title: &'static str,
    scope: String,
}

pub(crate) struct ScanBrowser {
    worker: Option<(mpsc::Sender<()>, JoinHandle<()>)>,
    progress: ScanProgress,
    terminal: Terminal,
}

impl ScanBrowser {
    pub(crate) fn open(
        title: &'static str,
        scope: String,
        style: &Style,
        animate: bool,
    ) -> Result<Self> {
        let terminal = Terminal::open(false)?;
        let mut file = terminal.file.try_clone()?;
        let header = ScanHeader { title, scope };
        let progress = ScanProgress::default();
        progress.phase("Preparing workspace information".into());
        let observer = progress.clone();
        let style = *style;
        let (stop, receiver) = mpsc::channel();
        let mut previous = Vec::new();
        let started = Instant::now();
        let rows = scan_rows(&file, &header, &progress, &style, animate, started, 0);
        draw(&mut file, &mut previous, rows)?;
        let worker = thread::Builder::new()
            .name("eng-scan-screen".into())
            .spawn(move || {
                let mut frame = 0;
                while let Err(RecvTimeoutError::Timeout) =
                    receiver.recv_timeout(Duration::from_millis(80))
                {
                    frame += 1;
                    let rows =
                        scan_rows(&file, &header, &observer, &style, animate, started, frame);
                    if draw(&mut file, &mut previous, rows).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            worker: Some((stop, worker)),
            progress,
            terminal,
        })
    }

    pub(crate) fn progress(&self) -> ScanProgress {
        self.progress.clone()
    }

    fn finish_scan(&mut self) {
        if let Some((stop, worker)) = self.worker.take() {
            let _ = stop.send(());
            let _ = worker.join();
        }
    }

    pub(crate) fn inspect(self, view: InspectView<'_>, style: &Style) -> Result<()> {
        self.inspect_links(view, "", &[], style).map(|_| ())
    }

    pub(crate) fn inspect_links(
        mut self,
        view: InspectView<'_>,
        title: &str,
        actions: &[InspectAction<'_>],
        style: &Style,
    ) -> Result<Option<usize>> {
        self.finish_scan();
        self.terminal.enable_raw_input()?;
        match inspect_menu(&mut self.terminal, view, title, actions, style) {
            Err(error) if error.code == 130 => Ok(None),
            result => result,
        }
    }
}

impl Drop for ScanBrowser {
    fn drop(&mut self) {
        self.finish_scan();
    }
}

fn scan_rows(
    file: &File,
    header: &ScanHeader,
    scan: &ScanProgress,
    style: &Style,
    animate: bool,
    started: Instant,
    frame: usize,
) -> Vec<String> {
    let (height, width) = terminal_size(file);
    let columns = width.saturating_sub(1);
    let mut rows = vec![String::new(); height];
    rows[0] = style.title(&fit(header.title, columns));
    let state = format!("Scanning · {}s", started.elapsed().as_secs());
    let summary = summary_rows(&header.scope, &state, height, style, columns);
    let first = 1 + summary.len();
    for (row, line) in rows.iter_mut().skip(1).zip(summary) {
        *row = line;
    }
    if let Some(row) = rows.get_mut(first) {
        let marker = if animate {
            crate::activity::spinner(style, frame)
        } else {
            '·'
        };
        *row = style.cyan(&fit(&format!("{marker} {}", scan.current()), columns));
    }
    if height > first + 1 {
        rows[height - 1] = style.dim(&fit("Ctrl+C cancel", columns));
    }
    rows
}

enum Menu<'a> {
    Select,
    Scope,
    Overview(&'a str, &'a str),
    Multi(&'a [usize]),
    Inspect(InspectView<'a>, &'a str, &'a [InspectAction<'a>]),
}

fn draw(file: &mut File, previous: &mut Vec<String>, rows: Vec<String>) -> io::Result<()> {
    use std::fmt::Write as _;
    let mut frame = String::new();
    for (index, line) in rows.iter().enumerate() {
        if previous.get(index) != Some(line) {
            let _ = write!(frame, "\x1b[{};1H{line}\x1b[K", index + 1);
        }
    }
    file.write_all(frame.as_bytes())?;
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
        let summary_rows = summary_rows(view.scope, view.overview, height, style, columns);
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
                if let Some(query) = input_in(terminal, "Find in help", "Search this page", style)?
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

fn summary_rows(
    scope: &str,
    overview: &str,
    height: usize,
    style: &Style,
    width: usize,
) -> Vec<String> {
    let mut rows = Vec::new();
    if height >= 8 {
        rows.push(style.dim(&fit(scope, width)));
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
    let scoped = matches!(mode, Menu::Scope | Menu::Overview(..));
    let mut help = false;
    let mut attention_only = false;
    loop {
        let (height, width) = terminal.size();
        let headings = view.map(|view| (view.scope, view.overview)).or({
            if let Menu::Overview(scope, overview) = mode {
                Some((scope, overview))
            } else {
                None
            }
        });
        let summary_rows = headings.map_or_else(Vec::new, |(scope, overview)| {
            summary_rows(scope, overview, height, style, width.saturating_sub(1))
        });
        let first = 3 + summary_rows.len();
        let page = height.saturating_sub(first + 1).max(1);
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
        let start = (*cursor + 1).saturating_sub(page);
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
        let filter = if attention_only {
            "Attention only · Type to filter"
        } else {
            "Type to filter"
        };
        row(first - 1, plain, &format!("{filter}: {query}"));
        for (index, &label) in matching.iter().enumerate().skip(start).take(page) {
            let selected = index == *cursor;
            let tone = match mode {
                Menu::Inspect(view, ..) => view.entries[label].tone,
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
                if attention_only {
                    "No matches. Tab shows all results."
                } else {
                    "No matches. Press Ctrl-U to clear the filter."
                },
            );
        }
        row(
            height,
            Style::dim,
            if help {
                "Home/End first/last  PgUp/PgDn page  Ctrl-U clear  ? close help"
            } else if view.is_some() && width < 66 {
                "↑/↓ move · Enter open · Tab filter · Esc back · ? help"
            } else if view.is_some() {
                "↑/↓ move · →/Enter inspect · Tab attention · Esc close · ? help"
            } else if scoped {
                "↑/↓ move · →/Enter select · ←/Esc back · ? help"
            } else if multiple {
                "Up/Down  Space toggle  Enter accept  Esc cancel  ? help"
            } else {
                "Up/Down  Enter select  Esc cancel  ? help"
            },
        );
        for (row, line) in rows.iter_mut().skip(1).zip(summary_rows) {
            *row = line;
        }
        draw(&mut terminal.file, &mut previous, rows)?;
        match wait_for_key(terminal, (height, width))? {
            Key::Cancel => return Ok(None),
            Key::Left if view.is_some() || scoped => return Ok(None),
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
                        if let Some(confirmation) = action.confirmation {
                            let choices = ["Cancel".to_owned(), confirmation.to_owned()];
                            if menu_in(terminal, title, &choices, Menu::Select, style)?
                                != Some(vec![1])
                            {
                                previous.clear();
                                continue;
                            }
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
            Key::Tab if view.is_some() => {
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
