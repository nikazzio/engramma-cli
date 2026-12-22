use crate::Result;
use std::io::{self, BufRead, IsTerminal, Write};

pub(crate) fn interactive(disabled: bool) -> bool {
    !disabled
        && io::stdin().is_terminal()
        && io::stdout().is_terminal()
        && std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/tty")
            .is_ok()
}

pub(crate) fn read(prompt: &str) -> Result<String> {
    let tty = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")?;
    let mut tty = io::BufReader::new(tty);
    write!(tty.get_mut(), "     {prompt} ")?;
    tty.get_mut().flush()?;
    let mut answer = String::new();
    tty.read_line(&mut answer)?;
    Ok(answer.trim().to_ascii_lowercase())
}
