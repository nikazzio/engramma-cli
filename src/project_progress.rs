use crate::config;
use std::{
    cell::Cell,
    io::{self, Write},
};

pub(crate) struct Progress {
    active: bool,
    native: bool,
    percentage: Cell<Option<usize>>,
}

impl Progress {
    pub(crate) fn start(active: bool) -> Self {
        let native = active
            && (config::variable("WT_SESSION").is_some()
                || config::variable("TERM_PROGRAM").as_deref() == Some("ghostty")
                || config::variable("TERM").as_deref() == Some("xterm-ghostty"));
        if active {
            print!("\x1b[?25l");
            let _ = io::stdout().flush();
        }
        Self {
            active,
            native,
            percentage: Cell::new(None),
        }
    }

    pub(crate) fn repository_count(&self, done: usize, total: usize) {
        if !self.native || total == 0 {
            return;
        }
        let percentage = done.min(total) * 100 / total;
        if self.percentage.replace(Some(percentage)) != Some(percentage) {
            print!("\x1b]9;4;1;{percentage}\x07");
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
            if self.percentage.get().is_some() {
                print!("\x1b]9;4;0;0\x07");
            }
            print!("\x1b[?25h");
            let _ = io::stdout().flush();
        }
    }
}
