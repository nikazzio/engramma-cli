//! JSON results for commands whose operations also print for people.
use crate::{Error, Result};
use rustix::{fd::OwnedFd, io::fcntl_dupfd_cloexec, stdio};
use serde_json::{Map, Value, json};
use std::{
    fs::OpenOptions,
    io::{self, Write},
};

/// Sends standard output to /dev/null, also for the programs started meanwhile.
/// Dropping it restores the original output.
pub(crate) struct Silence {
    stdout: OwnedFd,
    stderr: Option<OwnedFd>,
}

impl Silence {
    pub(crate) fn stdout() -> io::Result<Self> {
        Self::new(false)
    }

    /// For the app, which owns the whole terminal.
    pub(crate) fn everything() -> io::Result<Self> {
        Self::new(true)
    }

    fn new(errors: bool) -> io::Result<Self> {
        io::stdout().flush()?;
        let null = OpenOptions::new().write(true).open("/dev/null")?;
        let stdout = fcntl_dupfd_cloexec(io::stdout(), 3)?;
        let stderr = if errors {
            Some(fcntl_dupfd_cloexec(io::stderr(), 3)?)
        } else {
            None
        };
        let silence = Self { stdout, stderr };
        stdio::dup2_stdout(&null)?;
        if errors {
            stdio::dup2_stderr(&null)?;
        }
        Ok(silence)
    }
}

impl Drop for Silence {
    fn drop(&mut self) {
        let _ = io::stdout().flush();
        let _ = stdio::dup2_stdout(&self.stdout);
        if let Some(stderr) = &self.stderr {
            let _ = stdio::dup2_stderr(stderr);
        }
    }
}

/// Error text without the decoration used on a terminal.
pub(crate) fn plain_message(message: &str) -> String {
    let message = crate::log::sanitize(message);
    message
        .trim()
        .trim_start_matches(['✗', '✖'])
        .trim_start()
        .to_owned()
}

/// Prints one document with the outcome first. The exit status matches it.
/// Usage errors keep their normal text on standard error.
pub(crate) fn report(format: &str, fields: Value, outcome: Result<()>) -> Result<()> {
    if let Err(error) = &outcome
        && error.code == 2
    {
        return outcome;
    }
    let code = outcome.as_ref().err().map_or(0, |error| error.code);
    let message = outcome
        .as_ref()
        .err()
        .map(|error| plain_message(&error.message))
        .filter(|message| !message.is_empty());
    let mut document = Map::new();
    document.insert("format".into(), format!("engramma.{format}").into());
    document.insert("version".into(), 1.into());
    document.insert("ok".into(), (code == 0).into());
    document.insert("exit_status".into(), code.into());
    document.insert("error".into(), json!(message));
    if let Value::Object(fields) = fields {
        document.extend(fields);
    }
    println!("{:#}", Value::Object(document));
    if code == 0 {
        Ok(())
    } else {
        Err(Error {
            code,
            message: String::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_lose_marks_and_addresses_but_keep_their_words() {
        assert_eq!(plain_message(" ✗ commit failed"), "commit failed");
        assert_eq!(plain_message("plain text"), "plain text");
    }
}
