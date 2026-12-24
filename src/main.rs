#![forbid(unsafe_code)]

mod activity;
mod agent_plugins;
mod agents;
mod app;
mod archive;
mod archive_config;
mod archive_overview;
mod archive_push;
mod archive_sync;
mod cancellation;
mod check;
mod checkout;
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
mod installation;
mod integrations;
mod json_merge;
mod link_install;
mod links;
mod log;
mod memory_inventory;
mod memory_report;
mod mise;
mod note;
mod output;
mod picker;
mod portability;
mod profile;
mod program;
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
mod tools;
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

#[derive(Default)]
struct Options<'a> {
    directory: Option<&'a str>,
    color: Option<&'a str>,
    plain: bool,
    non_interactive: bool,
    /// Asked by the user. JSON output also avoids questions but approves nothing.
    unattended: bool,
    json: bool,
    help: bool,
    words: Vec<&'a str>,
}

impl<'a> Options<'a> {
    fn parse(args: &'a [String]) -> Result<Self> {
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
                "--plain" => options.plain = true,
                "--non-interactive" => {
                    options.non_interactive = true;
                    options.unattended = true;
                }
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

    fn run(&self) -> Result<()> {
        let words = self.words.as_slice();
        match words {
            ["app", args @ ..] => {
                if self.help {
                    return help::show("app");
                }
                if !terminal_prompt::interactive(self.non_interactive || self.plain)
                    || config::variable("TERM").is_none_or(|term| term == "dumb")
                {
                    return Err(Error::usage(
                        "app",
                        format!("eng {} requires an interactive terminal", words.join(" ")),
                    ));
                }
                return app::run(args, self.directory, self.color);
            }
            ["--config-candidates", rest @ ..] => return config::completion_candidates(rest),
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
            ["help", "resolve"] => return help::show("conflicts"),
            ["help", name] => return help::show(name),
            ["help", ..] => return Err(Error::usage("", "Usage: eng help [command]")),
            _ => {}
        }
        let (command, args) = match words {
            // Former name of the command.
            ["resolve", rest @ ..] => ("conflicts", rest),
            [name, rest @ ..] if help::known(name) => (*name, rest),
            _ => ("", words),
        };
        if self.help {
            if command.is_empty() {
                self.general_help();
                return Ok(());
            }
            return help::show(command);
        }
        if command != "status"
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
                command,
                "" | "check"
                    | "diff"
                    | "list"
                    | "receive"
                    | "repair"
                    | "save"
                    | "search"
                    | "status"
                    | "sync"
            )
        {
            return Err(Error::usage(
                command,
                "--json works with check, diff, list, receive, repair, save, search, status and sync",
            ));
        }
        if matches!(
            command,
            "list"
                | "config"
                | "log"
                | "changes"
                | "diff"
                | "agents"
                | "new"
                | "add"
                | "integrations"
                | "tools"
                | "session-start"
        ) {
            for &arg in args {
                match arg {
                    "--" => return Err(Error::usage(command, "Unexpected --")),
                    "--all" if command == "config" => {}
                    "-p" | "--patch" if command == "diff" => {}
                    "-n" | "--dry-run" if command == "tools" => {}
                    "--ids" | "-v" | "--verbose" if command == "log" => {}
                    "--short" => {
                        return Err(Error::usage(command, "--short only works with status"));
                    }
                    flag if flag.starts_with('-') => {
                        let message = if matches!(command, "list" | "changes" | "diff" | "tools") {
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
        let config = config::Config::load()?;
        let style = style::Style::new(&config, self.plain, self.color);
        match command {
            "config" => config.command(args, &style, self.directory),
            "session-start" if args.is_empty() => {
                session_start::run(&archive::select(self.directory)?, &config, &style)
            }
            "session-start" => Err(Error::usage(
                command,
                "eng session-start does not accept arguments",
            )),
            "check" | "" => check::run(
                self.directory,
                &if command.is_empty() && !args.contains(&"--refresh") {
                    [args, &["--local"]].concat()
                } else {
                    args.to_vec()
                },
                &config,
                &style,
                self.json,
                self.non_interactive,
            ),
            "sync" => project_sync::run(
                self.directory,
                args,
                &config,
                &style,
                self.non_interactive,
                self.unattended,
                self.json,
            ),
            "repair" => repair::run(self.directory, args, &config, &style, self.json),
            "receive" => receive::run(self.directory, args, &config, &style, self.json),
            "conflicts" => conflicts::run(
                self.directory,
                args,
                &config,
                &style,
                terminal_prompt::interactive(self.non_interactive || self.plain),
            ),
            "detach" => detach::run(self.directory, args, &config, &style, self.unattended),
            "update" => update::run(self.directory, args, &config, &style),
            "setup" => workstation::run(
                self.directory,
                args,
                &config,
                &style,
                self.plain,
                self.non_interactive,
                self.unattended,
            ),
            "save" => save::run(self.directory, args, &config, &style, self.plain, self.json),
            "status" => {
                if self.json {
                    if !args.is_empty() {
                        return Err(Error::usage(
                            command,
                            "--json does not accept other status options",
                        ));
                    }
                    return status::json(&archive::select(self.directory)?, &config, &style);
                }
                let interactive = terminal_prompt::interactive(self.non_interactive || self.plain)
                    && config::variable("TERM").is_some_and(|term| term != "dumb");
                let mode = status::mode(args, interactive)?;
                status::report(&archive::select(self.directory)?, &config, &style, mode)
            }
            "init" => init::run(args, &style),
            "tools" => tools::run(&archive::select(self.directory)?, args, &config, &style),
            "new" | "add" => {
                let expected = if command == "new" { 1..=2 } else { 2..=3 };
                if !expected.contains(&args.len()) {
                    return Err(Error::usage(
                        command,
                        format!("Invalid number of arguments for eng {command}"),
                    ));
                }
                let dir = archive::select(self.directory)?;
                let _guard = archive::lock(&dir)?;
                report::command_title(
                    &format!("{command} {}", args[0]),
                    &config::short(&dir),
                    &style,
                );
                if command == "new" {
                    workspace_edit::create(&dir, args, &config, &style)
                } else {
                    workspace_edit::add(&dir, args, &style)
                }
            }
            "log" => match args {
                [] => log::show(&style),
                ["browse"] => {
                    log::browse(self.non_interactive, false, self.directory, &config, &style)
                }
                ["browse", "--ids"] => {
                    log::browse(self.non_interactive, true, self.directory, &config, &style)
                }
                [id] => log::show_id(id, false),
                [id, "-v" | "--verbose"] if *id != "browse" => log::show_id(id, true),
                _ => Err(Error::usage(
                    command,
                    "Usage: eng log [browse [--ids] | <id> [--verbose]]",
                )),
            },
            "agents" | "integrations" if args.is_empty() => {
                let dir = archive::select(self.directory)?;
                let profile = profile::ComputerProfile::load(&dir, &config, &style)?;
                if command == "agents" {
                    agents::report(&dir, &profile.agents, &style)
                } else {
                    integrations::report(&dir, &profile.agents, &profile.integrations, &style)
                }
            }
            "agents" | "integrations" => Err(Error::usage(
                command,
                format!("eng {command} does not accept arguments"),
            )),
            "note" => {
                let mut positionals = Vec::new();
                let mut literal = false;
                for &arg in args {
                    if !literal && arg == "--" {
                        literal = true;
                        continue;
                    }
                    if !literal && arg.starts_with('-') {
                        return Err(Error::usage(command, format!("Unknown option: {arg}")));
                    }
                    positionals.push(arg);
                }
                let (name, repo, text) = match positionals.as_slice() {
                    [name, text] => (*name, None, *text),
                    [name, repo, text] => (*name, Some(*repo), *text),
                    _ => {
                        return Err(Error::usage(
                            command,
                            "Invalid number of arguments for eng note",
                        ));
                    }
                };
                let dir = archive::select(self.directory)?;
                let shown = note::record(&dir, name, repo, text, &config, &style)?;
                println!(
                    " {} Note added to {shown}\n   send: eng save {name}",
                    style.ok(style.ok_icon())
                );
                Ok(())
            }
            "diff" | "changes" => {
                let patch = args.iter().any(|arg| matches!(*arg, "-p" | "--patch"));
                let names = args
                    .iter()
                    .copied()
                    .filter(|arg| !arg.starts_with('-'))
                    .collect::<Vec<_>>();
                let [workspace] = names[..] else {
                    return Err(Error::usage(
                        command,
                        format!("Invalid number of arguments for eng {command}"),
                    ));
                };
                let dir = archive::select(self.directory)?;
                let _guard = if command == "changes" {
                    Some(archive::lock(&dir)?)
                } else {
                    None
                };
                let profile = profile::ComputerProfile::load(&dir, &config, &style)?;
                if command != "diff" || workspace != "global" {
                    review::validate_workspace(&dir, command, workspace)?;
                }
                if self.json {
                    review::diff_json(&dir, workspace, &profile.agents, patch)
                } else if command == "diff" {
                    review::diff(&dir, workspace, &profile.agents, patch, &style)
                } else {
                    review::changes(&dir, &profile.archive_key, workspace, &style)
                }
            }
            "search" => search::run(self.directory, args, self.json),
            "list" => archive::list(
                &archive::select(self.directory)?,
                args,
                &config,
                &style,
                self.json,
            ),
            _ => Err(Error::fail(
                "This command is not yet available in the Rust build.",
            )),
        }
    }
}

fn run() -> Result<()> {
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
    Options::parse(&args)?.run()
}

fn main() -> ExitCode {
    match hooks::invoked_hook().unwrap_or_else(run) {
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
                if let Ok(config) = config::Config::load() {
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
