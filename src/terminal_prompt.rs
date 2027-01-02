use crate::{Result, cancellation::Cancellation};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
};
use std::{
    fs::File,
    io::{self, BufRead, IsTerminal, Write},
};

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

/// Waits for an answer or for Ctrl+C. Returning, instead of ending the process,
/// lets the caller remove what it has prepared.
pub(crate) fn wait(terminal: &File, cancel: &Cancellation) -> Result<()> {
    let _timer = crate::timing::input();
    let timeout = Timespec {
        tv_sec: 0,
        tv_nsec: 100_000_000,
    };
    loop {
        cancel.check()?;
        let mut terminal = [PollFd::new(terminal, PollFlags::IN)];
        match poll(&mut terminal, Some(&timeout)) {
            Ok(0) | Err(Errno::INTR) => {}
            Ok(_) => return Ok(()),
            Err(error) => return Err(io::Error::from(error).into()),
        }
    }
}

// A slow shared-file operation may be reporting progress on another thread.
static PROMPT: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) fn when_idle(write: impl FnOnce()) {
    if let Ok(_guard) = PROMPT.try_lock() {
        write();
    }
}

pub(crate) fn read(prompt: &str) -> Result<String> {
    let _guard = PROMPT.lock().unwrap_or_else(|error| error.into_inner());
    let mut tty = File::options().read(true).write(true).open("/dev/tty")?;
    write!(tty, "     {prompt}\n     > ")?;
    tty.flush()?;
    if let Err(error) = wait(&tty, &Cancellation::new()?) {
        writeln!(tty)?;
        return Err(error);
    }
    let mut answer = String::new();
    io::BufReader::new(tty).read_line(&mut answer)?;
    Ok(answer.trim().to_ascii_lowercase())
}

/// Asks after a plan was shown. When nobody can be asked, the plan is the whole answer.
/// Every command that changes many things at once uses this question.
pub(crate) fn approved(question: &str, interactive: bool) -> Result<bool> {
    if !interactive {
        println!("\n Nothing changed. Apply this plan with --yes.");
        return Err(crate::Error::fail(""));
    }
    println!();
    let answer = read(&format!("{question} [y/N]"))?;
    let accepted = matches!(answer.as_str(), "y" | "yes");
    if !accepted {
        println!(" Nothing changed.");
    }
    Ok(accepted)
}

/// A plan that found problems still has parts to apply. Other errors stop here.
pub(crate) fn planned(outcome: Result<()>) -> Result<()> {
    match outcome {
        Err(error) if error.code == 1 && error.message.is_empty() => Ok(()),
        other => other,
    }
}
