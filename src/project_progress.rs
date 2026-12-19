use crate::{
    Error, Result,
    config::{self, Config},
    style::Style,
};
use signal_hook::{
    SigId,
    consts::{SIGHUP, SIGINT, SIGTERM},
};
use std::{
    io::{self, IsTerminal, Write},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::Instant,
};
use unicode_width::UnicodeWidthChar;

static SIGNAL: OnceLock<Arc<AtomicUsize>> = OnceLock::new();

pub(crate) fn interrupted() -> bool {
    SIGNAL
        .get()
        .is_some_and(|code| code.load(Ordering::Relaxed) != 0)
}

pub(crate) struct Cancellation {
    code: Arc<AtomicUsize>,
    registered: Vec<SigId>,
}

impl Cancellation {
    pub(crate) fn new() -> Result<Self> {
        let mut signals = Self {
            code: SIGNAL.get_or_init(|| Arc::new(AtomicUsize::new(0))).clone(),
            registered: Vec::new(),
        };
        signals.code.store(0, Ordering::Relaxed);
        for signal in [SIGHUP, SIGINT, SIGTERM] {
            signals.registered.push(signal_hook::flag::register_usize(
                signal,
                signals.code.clone(),
                signal as usize,
            )?);
        }
        Ok(signals)
    }

    pub(crate) fn stopped(&self) -> bool {
        self.code.load(Ordering::Relaxed) != 0
    }

    pub(crate) fn check(&self) -> Result<()> {
        let code = self.code.load(Ordering::Relaxed);
        if code == 0 {
            Ok(())
        } else {
            Err(Error {
                code: (128 + code) as u8,
                message: String::new(),
            })
        }
    }
}

impl Drop for Cancellation {
    fn drop(&mut self) {
        for registration in self.registered.drain(..) {
            signal_hook::low_level::unregister(registration);
        }
    }
}

pub(crate) struct Progress {
    active: bool,
    width: usize,
    start: Instant,
}

impl Progress {
    pub(crate) fn start(config: &Config, style: &Style, dry: bool) -> Self {
        let active = !dry
            && !style.plain
            && config.get("progress") == "live"
            && config::variable("CI").is_none()
            && config::variable("NO_COLOR").is_none()
            && config::variable("TERM").is_some_and(|term| term != "dumb")
            && io::stdout().is_terminal();
        let width = if active {
            rustix::termios::tcgetwinsize(io::stdout())
                .ok()
                .map_or(80, |window| usize::from(window.ws_col).max(10))
        } else {
            80
        };
        if active {
            print!("\x1b[?25l");
            let _ = io::stdout().flush();
        }
        Self {
            active,
            width,
            start: Instant::now(),
        }
    }

    pub(crate) fn line(&self, workspace: &str, repo: &str, done: usize, total: usize) {
        if !self.active {
            return;
        }
        let text = format!(
            " {done}/{total} repo · {workspace}/{repo} waiting for remote {}s",
            self.start.elapsed().as_secs()
        );
        let mut width = 0;
        let mut shown = String::new();
        for ch in text.chars() {
            if ch.is_control() {
                continue;
            }
            width += ch.width().unwrap_or(0);
            if width >= self.width {
                shown.push('…');
                break;
            }
            shown.push(ch);
        }
        print!("\r\x1b[2K{shown}");
        let _ = io::stdout().flush();
    }

    pub(crate) fn clear(&self) {
        if self.active {
            print!("\r\x1b[2K");
            let _ = io::stdout().flush();
        }
    }

    pub(crate) fn active(&self) -> bool {
        self.active
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        if self.active {
            print!("\r\x1b[2K\x1b[?25h");
            let _ = io::stdout().flush();
        }
    }
}
