use crate::{Error, Result, cancellation::Handling, style::Style};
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
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

struct SignalHandlers {
    received: Arc<AtomicUsize>,
}

impl SignalHandlers {
    fn shared() -> io::Result<&'static Self> {
        static HANDLERS: OnceLock<io::Result<SignalHandlers>> = OnceLock::new();
        let handlers = HANDLERS.get_or_init(|| {
            let handlers = Self {
                received: Arc::new(AtomicUsize::new(0)),
            };
            for signal in [SIGHUP, SIGINT, SIGTERM] {
                flag::register_conditional_default(signal, Handling::default_action().clone())?;
                flag::register_usize(signal, handlers.received.clone(), signal as usize)?;
            }
            Ok(handlers)
        });
        handlers
            .as_ref()
            .map_err(|error| io::Error::other(error.to_string()))
    }

    fn begin(&self) -> Handling {
        self.received.store(0, Ordering::SeqCst);
        Handling::start()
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

pub(super) struct Terminal {
    pub(super) file: File,
    original: Termios,
    mouse: bool,
    pending_escape: bool,
    signals: &'static SignalHandlers,
    _handling: Handling,
}

impl Terminal {
    pub(super) fn open(raw_input: bool) -> io::Result<Self> {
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
        let handling = signals.begin();
        if let Err(error) = tcsetattr(&file, OptionalActions::Now, &input) {
            return Err(error.into());
        }
        let mut terminal = Self {
            file,
            original,
            mouse: false,
            pending_escape: false,
            signals,
            _handling: handling,
        };
        if !in_app() {
            terminal.file.write_all(ENTER)?;
        }
        Ok(terminal)
    }

    pub(super) fn enable_raw_input(&self) -> Result<()> {
        self.signals.check()?;
        let mut raw = self.original.clone();
        raw.make_raw();
        tcsetattr(&self.file, OptionalActions::Now, &raw).map_err(io::Error::from)?;
        Ok(())
    }

    pub(super) fn size(&self) -> (usize, usize) {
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

    pub(super) fn key(&mut self) -> Result<Key> {
        self.key_with_timeout(150)
    }

    pub(super) fn key_with_timeout(&mut self, millis: i64) -> Result<Key> {
        let byte = if std::mem::take(&mut self.pending_escape) {
            0x1b
        } else {
            let Some(byte) = self.byte(millis)? else {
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
            1 => Key::Home,
            5 => Key::End,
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

    pub(super) fn mouse(&mut self, enabled: bool) -> io::Result<()> {
        if enabled != self.mouse {
            self.mouse = enabled;
            self.file.write_all(if enabled {
                b"\x1b[?1006h\x1b[?1003h"
            } else {
                b"\x1b[?1003l\x1b[?1006l"
            })?;
        }
        Ok(())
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
        while sequence.len() < 32 {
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
            b"3~" => Key::Delete,
            b"5~" => Key::PageUp,
            b"6~" => Key::PageDown,
            b"M" if prefix == b'O' => Key::Enter,
            b"M" => {
                // Older terminals may send three raw coordinates instead of SGR.
                for _ in 0..3 {
                    if self.byte(100)?.is_none() {
                        break;
                    }
                }
                Key::Idle
            }
            [b'<', data @ .., end @ (b'M' | b'm')] if self.mouse && prefix == b'[' => {
                let mut fields = data.split(|b| *b == b';');
                let number = |bytes| {
                    std::str::from_utf8(bytes)
                        .ok()?
                        .parse::<u16>()
                        .ok()
                        .map(usize::from)
                };
                match (
                    fields.next(),
                    fields.next().and_then(number),
                    fields.next().and_then(number),
                    fields.next(),
                    end,
                ) {
                    (Some(b"0"), Some(x), Some(y), None, b'M') => Key::Mouse(Mouse::Press, x, y),
                    (Some(b"35"), Some(x), Some(y), None, b'M') => Key::Mouse(Mouse::Hover, x, y),
                    (Some(b"32"), Some(x), Some(y), None, b'M') => Key::Mouse(Mouse::Move, x, y),
                    (Some(b"0"), Some(x), Some(y), None, b'm') => Key::Mouse(Mouse::Release, x, y),
                    _ => Key::Idle,
                }
            }
            b"Z" => Key::BackTab,
            _ => Key::Idle,
        })
    }
}

pub(super) fn terminal_size(file: &File) -> (usize, usize) {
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
        let _ = self.mouse(false);
        if !in_app() {
            let _ = self.file.write_all(LEAVE);
        }
        let _ = tcsetattr(&self.file, OptionalActions::Now, &self.original);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mouse {
    Hover,
    Press,
    Move,
    Release,
}

pub(super) enum Key {
    Mouse(Mouse, usize, usize),
    Idle,
    Enter,
    Tab,
    BackTab,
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
    Delete,
    Help,
    Text(char),
}

pub(super) fn draw(
    file: &mut File,
    previous: &mut Vec<String>,
    rows: Vec<String>,
) -> io::Result<()> {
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

pub(super) fn wait_for_key(terminal: &mut Terminal, size: (usize, usize)) -> Result<Key> {
    let _timer = crate::timing::input();
    loop {
        match terminal.key()? {
            Key::Idle if terminal.size() == size => {}
            key => {
                APP.with_borrow_mut(|app| {
                    if let Some(app) = app {
                        app.back = matches!(key, Key::Left);
                    }
                });
                return Ok(key);
            }
        }
    }
}

const ENTER: &[u8] = b"\x1b[?1049h\x1b[?25l";
const LEAVE: &[u8] = b"\x1b[0m\x1b[?25h\x1b[?1049l";

// Only the UI thread owns the alternate screen. Scan workers receive a
// snapshot of the header and never access the terminal session themselves.
pub(super) struct Context {
    pub section: &'static str,
    pub target: Option<(String, Option<String>)>,
    back: bool,
    pub directory: Option<String>,
}

thread_local! {
    pub(super) static APP: std::cell::RefCell<Option<Context>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn in_app() -> bool {
    APP.with_borrow(Option::is_some)
}

// Save and restore the outer operation when Check opens a Sync preview.
pub(crate) struct Scope {
    section: &'static str,
    target: Option<(String, Option<String>)>,
}

pub(crate) fn scope(section: &'static str, workspace: Option<&str>, repo: Option<&str>) -> Scope {
    let mut previous = Scope {
        section,
        target: workspace.map(|name| (name.to_owned(), repo.map(str::to_owned))),
    };
    previous.swap();
    previous
}

impl Scope {
    fn swap(&mut self) {
        APP.with_borrow_mut(|ctx| {
            if let Some(ctx) = ctx {
                std::mem::swap(&mut self.section, &mut ctx.section);
                std::mem::swap(&mut self.target, &mut ctx.target);
            }
        });
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        self.swap();
    }
}

/// Prints a command below the shell history. The terminal wraps a long line by
/// itself, so copying it gives the whole command back.
pub(crate) fn copy(command: &str, style: &Style) -> Result<()> {
    let mut terminal = Terminal::open(true)?;
    // The command comes from the archive: what is shown must be what is copied.
    let command = command.replace(char::is_control, "?");
    write!(
        terminal.file,
        "{}\r\n {}\r\n\r\n{}\r\n\r\n {}\r\n",
        std::str::from_utf8(LEAVE).unwrap_or_default(),
        style.title("Copy the command"),
        style.command(&command),
        style.dim("Enter goes back"),
    )?;
    let outcome = loop {
        match terminal.key() {
            Ok(Key::Enter | Key::Cancel | Key::Left) => break Ok(()),
            Ok(_) => {}
            Err(error) => break Err(error),
        }
    };
    terminal.file.write_all(ENTER)?;
    outcome
}

pub(crate) struct AppSession(File);

impl AppSession {
    pub(crate) fn open(explicit: Option<&str>) -> Result<Self> {
        let mut session = Self(OpenOptions::new().write(true).open("/dev/tty")?);
        session.0.write_all(ENTER)?;
        APP.set(Some(Context {
            section: "",
            target: None,
            back: false,
            directory: explicit.map(str::to_owned),
        }));
        Ok(session)
    }

    pub(crate) fn returned_left(&self) -> bool {
        APP.with_borrow(|app| app.as_ref().is_some_and(|ctx| ctx.back))
    }

    pub(crate) fn section(&mut self, label: &'static str) {
        APP.with_borrow_mut(|ctx| ctx.as_mut().expect("active app").section = label);
    }

    // Setup uses line prompts and manages its own optional pickers.
    pub(crate) fn suspend(&mut self, run: impl FnOnce() -> Result<()>) -> Result<()> {
        self.0.write_all(LEAVE)?;
        let context = APP.take();
        let result = run();
        APP.set(context);
        self.0.write_all(ENTER)?;
        result
    }
}

impl Drop for AppSession {
    fn drop(&mut self) {
        APP.take();
        let _ = self.0.write_all(LEAVE);
    }
}
