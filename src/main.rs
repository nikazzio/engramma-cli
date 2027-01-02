#![forbid(unsafe_code)]

mod activity;
mod agent_plugins;
mod agents;
mod app;
mod archive;
mod archive_config;
mod archive_format;
mod archive_overview;
mod archive_push;
mod archive_sync;
mod cancellation;
mod check;
mod check_state;
mod checkout;
mod cli;
mod config;
mod conflicts;
mod context_health;
mod destination;
mod detach;
mod git;
mod global_conflict;
mod global_settings;
mod help;
mod hooks;
mod init;
mod inspect;
mod installation;
mod integrations;
mod json_merge;
mod link_install;
mod links;
mod log;
mod manifest;
mod memory_inventory;
mod memory_report;
mod mise;
mod note;
mod output;
mod picker;
mod portability;
mod profile;
mod program;
mod programs;
mod project_destinations;
mod project_progress;
mod project_sync;
mod prune;
mod receive;
mod release_package;
mod removed_links;
mod repair;
mod repo_state;
mod report;
mod repository_context;
mod repository_sync;
mod review;
mod save;
mod search;
mod secret_scan;
mod session;
mod session_start;
mod status;
mod storage;
mod style;
mod terminal_prompt;
mod timing;
mod update;
mod update_clone;
mod wizard;
mod wizard_ssh;
mod workspace_checks;
mod workspace_edit;
mod workspace_environment;
mod workspace_picker;
mod workstation;
mod workstation_agents;
mod workstation_checks;
mod workstation_tools;

use cli::Options;
use std::{env, io, process::ExitCode};

type Result<T> = std::result::Result<T, Error>;

#[cfg_attr(test, derive(Debug))]
struct Error {
    message: String,
    code: u8,
}

impl Error {
    fn fail(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: 1,
        }
    }
    fn invalid(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: 2,
        }
    }

    fn invalid_status(status: std::process::ExitStatus) -> Self {
        use std::os::unix::process::ExitStatusExt;
        let code = status
            .code()
            .or_else(|| status.signal().map(|signal| 128 + signal));
        Self {
            message: String::new(),
            code: code.and_then(|code| u8::try_from(code).ok()).unwrap_or(1),
        }
    }

    /// The message without the help line that the CLI adds below it.
    fn reason(&self) -> &str {
        self.message
            .split_once("\nHelp: ")
            .map_or(self.message.as_str(), |(reason, _)| reason)
            .trim()
    }

    /// Stopped by a signal, such as Ctrl+C.
    fn interrupted(&self) -> bool {
        self.code > 128
    }
    fn usage(command: &str, message: impl Into<String>) -> Self {
        let prefix = if command.is_empty() {
            String::new()
        } else {
            format!("{command} ")
        };
        Self::invalid(format!("{}\nHelp: eng {prefix}--help", message.into()))
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::fail(error.to_string())
    }
}

fn run(started: std::time::Instant) -> Result<()> {
    let args = env::args_os()
        .skip(1)
        .map(|arg| {
            arg.into_string()
                .map_err(|_| Error::invalid("Arguments must be valid UTF-8"))
        })
        .collect::<Result<Vec<_>>>()?;
    if args
        .iter()
        .take_while(|s| s.as_str() != "--")
        .any(|s| s == "--version")
    {
        println!("Engramma {}", include_str!("../VERSION").trim_end());
        return Ok(());
    }
    let options = Options::parse(&args)?;
    if options.timings {
        timing::enable(started);
    }
    let result = options.run();
    timing::print();
    result
}

fn main() -> ExitCode {
    let started = std::time::Instant::now();
    update::remember_program();
    match hooks::invoked_hook().unwrap_or_else(|| run(started)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if error.code == 2 && !error.message.is_empty() {
                let args = env::args_os()
                    .skip(1)
                    .map_while(|arg| arg.into_string().ok())
                    .take_while(|word| word != "--")
                    .collect::<Vec<_>>();
                let parsed = Options::parse(&args).ok();
                let plain = parsed.as_ref().map_or_else(
                    || args.iter().any(|arg| arg == "--plain"),
                    |opts| opts.plain,
                );
                let color = parsed.as_ref().and_then(|opts| opts.color);
                if let Ok(config) = config::Config::load(None) {
                    let style = style::Style::new(&config, plain, color);
                    if let Some((reason, command)) = error.message.rsplit_once("\nHelp: ") {
                        eprintln!(
                            " {} {reason}\n   {} {}",
                            style.error(style.error_icon()),
                            style.dim("help:"),
                            style.command(command)
                        );
                    } else {
                        eprintln!(" {} {}", style.error(style.error_icon()), error.message);
                    }
                } else {
                    eprintln!("{}", error.message);
                }
            } else if !error.message.is_empty() {
                eprintln!("{}", error.message);
            }
            ExitCode::from(error.code)
        }
    }
}
