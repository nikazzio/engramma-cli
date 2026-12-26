use crate::{Result, cancellation::Cancellation, style::Style};
use std::{
    fs,
    io::{self, BufRead, Write},
    process::{Command, ExitStatus},
};

/// What follows a question of the guided setup.
pub(super) enum Step<T> {
    Next(T),
    Back,
    Cancel,
}

impl<T> Step<T> {
    pub(super) fn and_then<U>(self, next: impl FnOnce(T) -> Result<Step<U>>) -> Result<Step<U>> {
        match self {
            Self::Next(value) => next(value),
            Self::Back => Ok(Step::Back),
            Self::Cancel => Ok(Step::Cancel),
        }
    }
}

pub(crate) struct Prompt {
    terminal: io::BufReader<fs::File>,
    cancel: Cancellation,
}

impl Prompt {
    pub(super) fn open() -> Result<Self> {
        let terminal = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/tty")
            .map_err(|_| {
                crate::Error::usage("setup", "the guided setup needs an interactive terminal")
            })?;
        Ok(Self {
            terminal: io::BufReader::new(terminal),
            cancel: Cancellation::new()?,
        })
    }

    /// Fails when Ctrl+C was pressed. Returning, instead of ending the process,
    /// also ends the SSH agent of the setup and removes its temporary files.
    pub(crate) fn check(&self) -> Result<()> {
        self.cancel.check()
    }

    pub(crate) fn ask(&mut self, prompt: &str) -> Result<Option<String>> {
        self.check()?;
        write!(self.terminal.get_mut(), "\n  > {prompt} ")?;
        self.terminal.get_mut().flush()?;
        if self.terminal.buffer().is_empty() {
            crate::terminal_prompt::wait(self.terminal.get_ref(), &self.cancel)?;
        }
        let mut line = String::new();
        let size = self.terminal.read_line(&mut line)?;
        let answer = line.trim();
        Ok((size > 0 && !matches!(answer, "q" | "Q")).then(|| answer.to_owned()))
    }

    /// Like `ask`, for a question where `b` goes back.
    pub(super) fn step(&mut self, prompt: &str) -> Result<Step<String>> {
        Ok(match self.ask(prompt)? {
            None => Step::Cancel,
            Some(answer) if answer == "b" => Step::Back,
            Some(answer) => Step::Next(answer),
        })
    }

    /// Runs a command that needs no terminal. Ctrl+C ends it with the setup.
    pub(super) fn run(&self, command: &mut Command) -> Result<io::Result<ExitStatus>> {
        let status = self.cancel.run(command);
        self.check()?;
        Ok(status)
    }
}

/// Selection from a list, as names separated by commas. `None` when it was closed.
pub(super) fn multi(
    title: &str,
    labels: &[&str],
    default: &str,
    style: &Style,
) -> Result<Option<String>> {
    let indices = labels
        .iter()
        .enumerate()
        .filter_map(|(index, label)| {
            (default == "all" || default.split(',').any(|name| &name == label)).then_some(index)
        })
        .collect::<Vec<_>>();
    let choices = labels
        .iter()
        .map(|label| (*label).to_owned())
        .collect::<Vec<_>>();
    Ok(
        crate::picker::choose_many(title, "", &choices, &indices, style)?.map(|chosen| {
            if chosen.is_empty() {
                "none".into()
            } else {
                chosen
                    .into_iter()
                    .map(|index| labels[index])
                    .collect::<Vec<_>>()
                    .join(",")
            }
        }),
    )
}

/// Names written with or without spaces. An empty answer is the default.
pub(super) fn compact(answer: &str, default: &str) -> String {
    if answer.is_empty() {
        default.to_owned()
    } else {
        answer.chars().filter(|ch| !ch.is_whitespace()).collect()
    }
}
