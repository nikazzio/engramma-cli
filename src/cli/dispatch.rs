use super::{Options, commands::Command};
use crate::{
    Error, Result, agents, app, archive, check, config, conflicts, detach, init, integrations, log,
    note, profile, project_sync, receive, repair, report, review, save, search, session_start,
    status, style, terminal_prompt, update, workspace_edit, workstation,
};

impl Options<'_> {
    pub(super) fn dispatch(&self, id: Command, command: &str, args: &[&str]) -> Result<()> {
        match id {
            Command::App => {
                if !terminal_prompt::interactive(self.non_interactive || self.plain)
                    || config::variable("TERM").is_none_or(|term| term == "dumb")
                {
                    return Err(Error::usage(
                        "app",
                        format!(
                            "eng {} requires an interactive terminal",
                            self.words.join(" ")
                        ),
                    ));
                }
                app::run(args, self.directory, self.color)
            }
            _ => self.shell(id, command, args),
        }
    }

    fn shell(&self, id: Command, command: &str, args: &[&str]) -> Result<()> {
        let config = config::Config::load(self.directory)?;
        let style = style::Style::new(&config, self.plain, self.color);
        match id {
            Command::App => unreachable!("app runs in its own terminal session"),
            Command::Config => config.command(args, &style, self.directory),
            Command::SessionStart if args.is_empty() => {
                // Claude reads the output only when the hook succeeds.
                match archive::select(self.directory) {
                    Err(error) if archive::locate(self.directory).is_ok() => {
                        println!("engramma: {}", error.message);
                        Ok(())
                    }
                    archive => session_start::run(&archive?, &config, &style),
                }
            }
            Command::SessionStart => Err(Error::usage(
                command,
                "eng session-start does not accept arguments",
            )),
            Command::Check => check::run(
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
            Command::Sync => project_sync::run(
                self.directory,
                args,
                &config,
                &style,
                self.non_interactive,
                self.json,
            ),
            Command::Repair => repair::run(self.directory, args, &config, &style, self.json),
            Command::Receive => receive::run(self.directory, args, &config, &style, self.json),
            Command::Conflicts => conflicts::run(
                self.directory,
                args,
                &config,
                &style,
                terminal_prompt::interactive(self.non_interactive || self.plain),
            ),
            Command::Detach => detach::run(
                self.directory,
                args,
                &config,
                &style,
                terminal_prompt::interactive(self.non_interactive),
            ),
            Command::Update => {
                update::run(self.directory, args, &config, &style, self.non_interactive)
            }
            Command::Setup => workstation::run(
                self.directory,
                args,
                &config,
                &style,
                self.plain,
                self.non_interactive,
            ),
            Command::Save => {
                save::run(self.directory, args, &config, &style, self.plain, self.json)
            }
            Command::Status => {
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
            Command::Init => init::run(args, &style),
            Command::New | Command::Add => self.edit_workspace(command, args, &config, &style),
            Command::Log => match args {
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
            Command::Agents | Command::Integrations if args.is_empty() => {
                let dir = archive::select(self.directory)?;
                let profile = profile::ComputerProfile::load(&dir, &config, &style)?;
                if id == Command::Agents {
                    agents::report(&dir, &profile.agents, &style)
                } else {
                    integrations::report(&dir, &profile.agents, &profile.integrations, &style)
                }
            }
            Command::Agents | Command::Integrations => Err(Error::usage(
                command,
                format!("eng {command} does not accept arguments"),
            )),
            Command::Note => self.note(command, args, &config, &style),
            Command::Diff | Command::Changes => self.review(command, args, &config, &style),
            Command::Search => search::run(self.directory, args, self.json),
            Command::List => archive::list(
                &archive::select(self.directory)?,
                args,
                &config,
                &style,
                self.json,
            ),
        }
    }

    fn edit_workspace(
        &self,
        command: &str,
        args: &[&str],
        config: &config::Config,
        style: &style::Style,
    ) -> Result<()> {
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
            style,
        );
        if command == "new" {
            workspace_edit::create(&dir, args, config, style)
        } else {
            workspace_edit::add(&dir, args, style)
        }
    }

    fn note(
        &self,
        command: &str,
        args: &[&str],
        config: &config::Config,
        style: &style::Style,
    ) -> Result<()> {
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
        let shown = note::record(&dir, name, repo, text, config, style)?;
        println!(
            " {} Note added to {shown}\n   send: eng save {name}",
            style.ok(style.ok_icon())
        );
        Ok(())
    }

    fn review(
        &self,
        command: &str,
        args: &[&str],
        config: &config::Config,
        style: &style::Style,
    ) -> Result<()> {
        let patch = args.iter().any(|arg| matches!(*arg, "-p" | "--patch"));
        let mut names = Vec::new();
        let mut repo = None;
        let mut iter = args.iter().copied();
        while let Some(arg) = iter.next() {
            if arg == "--repo" {
                if repo.is_some() || self.json {
                    return Err(Error::usage(command, "Use --repo once, without --json"));
                }
                repo = Some(iter.next().filter(|v| !v.starts_with('-')).ok_or_else(|| {
                    Error::usage(command, "Expected a repository folder after --repo")
                })?);
            } else if !arg.starts_with('-') {
                names.push(arg);
            }
        }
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
        let profile = profile::ComputerProfile::load(&dir, config, style)?;
        if command != "diff" || workspace != "shared" {
            review::validate_workspace(&dir, command, workspace)?;
        }
        if let Some(repo) = repo {
            if workspace == "shared" {
                return Err(Error::usage(command, "--repo requires a workspace"));
            }
            return crate::inspect::print(
                &dir,
                workspace,
                repo,
                config,
                profile.agents.claude_memory,
                patch,
                style,
            );
        }
        if self.json {
            review::diff_json(&dir, workspace, &profile.agents, patch)
        } else if command == "diff" {
            review::diff(&dir, workspace, &profile.agents, patch, style)
        } else {
            review::changes(&dir, &profile.archive_key, workspace, style)
        }
    }
}
