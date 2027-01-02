//! Global options and routing. Each command validates its own arguments.
pub(crate) mod commands;
mod dispatch;
use crate::{Error, Result, archive, config, help};
use commands::Command;

#[derive(Default)]
pub(super) struct Options<'a> {
    directory: Option<&'a str>,
    pub(super) color: Option<&'a str>,
    pub(super) plain: bool,
    pub(super) timings: bool,
    non_interactive: bool,
    json: bool,
    help: bool,
    words: Vec<&'a str>,
}

impl<'a> Options<'a> {
    pub(super) fn parse(args: &'a [String]) -> Result<Self> {
        let mut options = Self::default();
        let mut args = args.iter().map(String::as_str).peekable();
        if args.next_if_eq(&"--data-dir").is_some() {
            let directory = args
                .next()
                .filter(|s| !s.is_empty() && !s.starts_with('-'))
                .ok_or_else(|| Error::invalid("Missing directory after --data-dir"))?;
            options.directory = Some(directory);
        }
        if args.peek() == Some(&"--print-data-dir") {
            options.words.extend(args);
            return Ok(options);
        }
        let invalid_color = || Error::invalid("--color needs auto, always or never");
        while let Some(arg) = args.next() {
            match arg {
                "--" => {
                    options.words.push(arg);
                    options.words.extend(args);
                    break;
                }
                "--timings" => options.timings = true,
                "--plain" => options.plain = true,
                "--non-interactive" => options.non_interactive = true,
                "--json" => {
                    options.json = true;
                    options.plain = true;
                    options.non_interactive = true;
                }
                "--color" => options.color = Some(args.next().ok_or_else(invalid_color)?),
                "-h" | "--help" if options.words.first() != Some(&"help") => options.help = true,
                _ => {
                    if let Some(value) = arg.strip_prefix("--color=") {
                        options.color = Some(value)
                    } else {
                        options.words.push(arg)
                    }
                }
            }
        }
        if let Some(value) = options.color
            && !matches!(value, "auto" | "always" | "never")
        {
            return Err(invalid_color());
        }
        Ok(options)
    }

    fn general_help(&self) {
        let names = archive::select(self.directory)
            .and_then(|dir| archive::workspaces(&dir))
            .unwrap_or_default();
        let available = if names.is_empty() {
            "none".into()
        } else {
            names.join(" ")
        };
        println!("{} {available}", include_str!("help.txt").trim_end());
    }

    pub(super) fn run(&self) -> Result<()> {
        let words = self.words.as_slice();
        match words {
            ["--config-candidates", rest @ ..] => return config::completion_candidates(rest),
            ["--manifest-candidates", rest @ ..] => {
                return archive::completion_candidates(self.directory, rest);
            }
            ["--print-data-dir", rest @ ..] => {
                let dir = archive::select(self.directory)?;
                if !rest.is_empty() {
                    return Err(Error::invalid("Usage: eng --print-data-dir"));
                }
                println!("{}", dir.display());
                return Ok(());
            }
            ["help"] => {
                self.general_help();
                return Ok(());
            }
            ["help", name] => return help::show(name),
            ["help", ..] => return Err(Error::usage("", "Usage: eng help [command]")),
            _ => {}
        }
        let (id, command, args) = if let Some((name, rest)) = words.split_first()
            && let Some((syntax, _, id)) = commands::lookup(name)
        {
            (id, syntax.split(' ').next().expect("command name"), rest)
        } else {
            (Command::Check, "", words)
        };
        if self.help {
            if command.is_empty() {
                self.general_help();
                return Ok(());
            }
            return help::show(command);
        }
        if id != Command::App {
            self.validate(id, command, args)?;
        }
        self.dispatch(id, command, args)
    }

    fn validate(&self, id: Command, command: &str, args: &[&str]) -> Result<()> {
        if args.first() == Some(&"global")
            && matches!(
                id,
                Command::Check
                    | Command::Conflicts
                    | Command::Detach
                    | Command::Diff
                    | Command::Save
                    | Command::Sync
            )
        {
            return Err(Error::usage(
                command,
                "Unknown target: global. The shared files are called shared.",
            ));
        }
        if id != Command::Status
            && args
                .iter()
                .take_while(|&&arg| arg != "--")
                .any(|&arg| arg == "--short")
        {
            return Err(Error::usage(command, "--short only works with status"));
        }
        if command.is_empty() && args.contains(&"--global") {
            return Err(Error::usage("", "Unknown option: --global"));
        }
        if self.json
            && !matches!(
                id,
                Command::Check
                    | Command::Diff
                    | Command::List
                    | Command::Receive
                    | Command::Repair
                    | Command::Save
                    | Command::Search
                    | Command::Status
                    | Command::Sync
            )
        {
            return Err(Error::usage(
                command,
                "--json works with check, diff, list, receive, repair, save, search, status and sync",
            ));
        }
        if matches!(
            id,
            Command::List
                | Command::Config
                | Command::Log
                | Command::Changes
                | Command::Diff
                | Command::Agents
                | Command::New
                | Command::Add
                | Command::Integrations
                | Command::SessionStart
        ) {
            for &arg in args {
                match arg {
                    "--" => return Err(Error::usage(command, "Unexpected --")),
                    "--all" | "--shared" if id == Command::Config => {}
                    "--repo" | "-p" | "--patch" if id == Command::Diff => {}
                    "--ids" | "-v" | "--verbose" if id == Command::Log => {}
                    flag if flag.starts_with('-') => {
                        let message =
                            if matches!(id, Command::List | Command::Changes | Command::Diff) {
                                format!("Unknown option: {flag}")
                            } else {
                                format!("eng {command} does not accept options: {flag}")
                            };
                        return Err(Error::usage(command, message));
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
}
