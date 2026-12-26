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

/// Asks after a plan was shown. When nobody can be asked, the plan is the whole answer.
/// Every command that changes many things at once uses this question.
pub(crate) fn approved(question: &str, interactive: bool) -> Result<bool> {
    if !interactive {
        println!("\n Nothing changed. Apply this plan with --yes.");
        return Err(crate::Error::fail(""));
    }
    // Earlier steps handled Ctrl+C themselves. While waiting it has to stop the command.
    let always = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let handler =
        signal_hook::flag::register_conditional_shutdown(signal_hook::consts::SIGINT, 130, always)?;
    println!();
    let answer = read(&format!("{question} [y/N]"));
    signal_hook::low_level::unregister(handler);
    let accepted = matches!(answer?.as_str(), "y" | "yes");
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
