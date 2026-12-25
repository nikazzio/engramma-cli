use super::{Choice, Guide, Source, prompt::Step};
use crate::{
    Result, archive, archive_config, archive_push, config, destination, integrations, storage,
    wizard_ssh, workstation,
};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const REUSE: &str = "Use this archive";
const NEW: &str = "Create an empty archive";
const LINK: &str = "Link an existing directory";
const CLONE: &str = "Clone a private repository";

/// Archive chosen in the first step, with the SSH agent started to reach it.
type Chosen = (Source, PathBuf, Option<wizard_ssh::Agent>);

impl Guide<'_> {
    /// Asks for the archive until one can be used.
    pub(super) fn choose_source(&mut self) -> Result<Option<Choice>> {
        let selected = archive::select(self.explicit).ok();
        let locked = selected.is_some() && archive_config::saved()?.is_some();
        let options: &[&str] = match (&selected, locked) {
            (Some(_), true) => &[REUSE],
            (Some(_), false) => &[REUSE, LINK, CLONE, NEW],
            (None, _) => &[NEW, LINK, CLONE],
        };
        println!("\n  1. Archive\n  Where should this computer keep your private context?\n");
        if let Some(path) = &selected {
            println!("   Selected archive: {}", config::short(path));
        }
        for (index, option) in options.iter().enumerate() {
            println!("   [{}]  {option}", index + 1);
        }
        if locked {
            println!("   To link another one, detach the saved archive with eng detach all.");
        }
        while let Some(option) = self.choose_option(options)? {
            let chosen = match option {
                REUSE => Step::Next((Source::Reuse, selected.clone().unwrap_or_default(), None)),
                NEW => self.new_archive()?,
                LINK => self.local_archive()?,
                _ => self.remote_archive()?,
            };
            let (source, directory, ssh) = match chosen {
                Step::Next(chosen) => chosen,
                Step::Back => continue,
                Step::Cancel => return Ok(None),
            };
            if let Err(error) = archive_config::check(&directory, self.style) {
                eprintln!("{}", error.message);
                continue;
            }
            if matches!(source, Source::New | Source::Remote(_)) && !workstation::free(&directory) {
                println!("   The directory exists and is not empty. Choose another destination.");
                continue;
            }
            return self.current_choice(source, directory, ssh).map(Some);
        }
        Ok(None)
    }

    /// Asks for a number of the menu. Enter chooses the first.
    fn choose_option(&mut self, options: &[&'static str]) -> Result<Option<&'static str>> {
        while let Some(input) = self.prompt.ask("Choice [1, q cancel]")? {
            if input.is_empty() {
                return Ok(Some(options[0]));
            }
            if input == "?" && !self.plain {
                match self.pick("Setup › Archive", options)? {
                    Some(option) => return Ok(Some(option)),
                    None => continue,
                }
            }
            let row = (1..=options.len()).find(|row| input == row.to_string());
            if let Some(row) = row {
                return Ok(Some(options[row - 1]));
            }
            println!(
                "   {}",
                if options.len() == 1 {
                    "Choose 1 to use the selected archive."
                } else {
                    "Choose one of the menu items."
                }
            );
        }
        Ok(None)
    }

    fn new_archive(&mut self) -> Result<Step<Chosen>> {
        self.destination("Directory to create")?
            .and_then(|directory| Ok(Step::Next((Source::New, directory, None))))
    }

    fn local_archive(&mut self) -> Result<Step<Chosen>> {
        self.prompt
            .step("Archive directory [b back, q cancel]")?
            .and_then(|input| {
                let Some(directory) = full_path(&input, None)? else {
                    return Ok(Step::Back);
                };
                if let Err(error) = archive::select(directory.to_str()) {
                    eprintln!("{}", error.message);
                    return Ok(Step::Back);
                }
                Ok(Step::Next((Source::Local, directory, None)))
            })
    }

    fn remote_archive(&mut self) -> Result<Step<Chosen>> {
        self.prompt
            .step("Git address of the private repository [b back, q cancel]")?
            .and_then(|address| {
                if !workstation::git_address(&address) {
                    println!(
                        "   Enter a Git address, for example git@github.com:account/archive.git."
                    );
                    return Ok(Step::Back);
                }
                self.reach(&address)?.and_then(|ssh| {
                    self.destination("Destination directory")?
                        .and_then(|directory| {
                            Ok(Step::Next((Source::Remote(address), directory, ssh)))
                        })
                })
            })
    }

    fn destination(&mut self, question: &str) -> Result<Step<PathBuf>> {
        let default = config::home().join("engramma-data");
        self.prompt
            .step(&format!(
                "{question} [{}, b back, q cancel]",
                config::short(&default)
            ))?
            .and_then(|input| Ok(full_path(&input, Some(&default))?.map_or(Step::Back, Step::Next)))
    }

    /// Prepares SSH and checks that the archive answers. A preview does neither.
    fn reach(&mut self, address: &str) -> Result<Step<Option<wizard_ssh::Agent>>> {
        if self.dry {
            return Ok(Step::Next(None));
        }
        let mut ssh = None;
        if let Some(host) = wizard_ssh::host(address) {
            let Some(agent) = wizard_ssh::prepare(&mut self.prompt, host)? else {
                return Ok(Step::Cancel);
            };
            ssh = agent;
        }
        self.remote_access(address, ssh.as_ref())?
            .and_then(|()| Ok(Step::Next(ssh)))
    }

    fn remote_access(
        &mut self,
        address: &str,
        agent: Option<&wizard_ssh::Agent>,
    ) -> Result<Step<()>> {
        loop {
            println!("   Checking access to the private repository.");
            let mut git = Command::new("timeout");
            git.args(["20", "git", "ls-remote", "--", address])
                .env("GIT_TERMINAL_PROMPT", "0")
                .env(
                    "GIT_SSH_COMMAND",
                    "ssh -o BatchMode=yes -o ConnectTimeout=10 -o StrictHostKeyChecking=yes",
                )
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            if let Some(socket) = agent
                .map(|agent| agent.socket().to_owned())
                .or_else(archive_push::agent_socket)
            {
                git.env("SSH_AUTH_SOCK", socket);
            }
            if self
                .prompt
                .run(&mut git)?
                .is_ok_and(|status| status.success())
            {
                println!("   The archive answers.");
                return Ok(Step::Next(()));
            }
            println!("   Cannot read the archive.");
            match self
                .prompt
                .ask("[r check again, b back, c continue anyway, q cancel]")?
                .as_deref()
            {
                Some("r") => {}
                Some("b") => return Ok(Step::Back),
                Some("c") => return Ok(Step::Next(())),
                _ => return Ok(Step::Cancel),
            }
        }
    }

    /// Starts from what this computer already chose for the archive.
    fn current_choice(
        &self,
        source: Source,
        directory: PathBuf,
        ssh: Option<wizard_ssh::Agent>,
    ) -> Result<Choice> {
        let mut agents = self.config.get("default_agents");
        if agents == "archive" {
            agents = "none".into();
        }
        let mut memory = false;
        let mut integrations = String::new();
        if matches!(source, Source::Reuse | Source::Local) {
            let key = storage::path_hash(&directory)?;
            let profile = self.config.agent_profile(&directory, &key, self.style)?;
            agents = profile.selected.unwrap_or("claude".into());
            memory = profile.claude_memory;
            if config::root()
                .join("integration-profiles")
                .join(&key)
                .exists()
            {
                integrations = integrations::Selection::load(&key, self.style)?
                    .value()
                    .into();
            }
        }
        let session = if self.config.chosen("session_start") {
            self.config.get("session_start")
        } else {
            "check".into()
        };
        Ok(Choice {
            source,
            directory,
            agents,
            memory,
            session,
            integrations,
            ssh,
        })
    }
}

fn full_path(answer: &str, default: Option<&Path>) -> Result<Option<PathBuf>> {
    let path = if answer.is_empty() {
        let Some(default) = default else {
            println!("   Enter the archive directory.");
            return Ok(None);
        };
        default.to_owned()
    } else if let Some(relative) = answer.strip_prefix("~/") {
        config::home().join(relative)
    } else if answer.starts_with('/') {
        PathBuf::from(answer)
    } else {
        println!("   Write a full path: one starting with / or with ~/.");
        return Ok(None);
    };
    Ok(Some(destination::resolve(&path)?))
}
