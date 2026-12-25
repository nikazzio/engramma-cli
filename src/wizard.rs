mod apply;
mod prompt;
mod source;

pub(crate) use prompt::Prompt;

use crate::{
    Result, agents,
    config::{self, Config},
    git::Repository,
    storage,
    style::Style,
    wizard_ssh,
    workspace_checks::manifest,
};
use prompt::{Step, compact, multi};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

const AGENTS: [&str; 3] = ["claude", "codex", "copilot"];

enum Source {
    Reuse,
    New,
    Local,
    Remote(String),
}

struct Choice {
    source: Source,
    directory: PathBuf,
    agents: String,
    memory: bool,
    session: String,
    integrations: String,
    ssh: Option<wizard_ssh::Agent>,
}

impl Choice {
    fn claude(&self) -> bool {
        self.agents.split(',').any(|agent| agent == "claude")
    }

    fn memory(&self) -> &'static str {
        if self.memory { "on" } else { "off" }
    }
}

struct Guide<'a> {
    prompt: Prompt,
    explicit: Option<&'a str>,
    config: &'a Config,
    style: &'a Style,
    plain: bool,
    dry: bool,
}

pub(crate) fn run(
    explicit: Option<&str>,
    config: &Config,
    style: &Style,
    plain: bool,
    dry: bool,
    forced: bool,
) -> Result<()> {
    let mut guide = Guide {
        prompt: Prompt::open()?,
        explicit,
        config,
        style,
        plain,
        dry,
    };
    println!(
        "\n  {}  Engramma guided setup\n  Enter accepts the default. Type q to cancel.",
        style.brand()
    );
    let finished = guide.run(forced);
    guide.prompt.check()?;
    if !finished? {
        println!("Setup cancelled.");
    }
    Ok(())
}

impl Guide<'_> {
    /// Asks every question in order. Tells whether the setup was finished.
    fn run(&mut self, forced: bool) -> Result<bool> {
        let mut appearance = None;
        if !self.plain
            && config::variable("ENGRAMMA_ICONS").is_none()
            && (forced || self.config.get("icons") == "auto")
        {
            appearance = self.choose_symbols()?;
            if appearance.is_none() {
                return Ok(false);
            }
        }
        loop {
            let Some(mut choice) = self.choose_source()? else {
                return Ok(false);
            };
            identity(&choice.directory)?;
            loop {
                let step = match self.choose_options(&mut choice)? {
                    Step::Next(()) => self.review(&choice, appearance)?,
                    // Only the first question goes back to the archive.
                    Step::Back => break,
                    Step::Cancel => Step::Cancel,
                };
                match step {
                    Step::Next(()) => return Ok(true),
                    Step::Back => {}
                    Step::Cancel => return Ok(false),
                }
            }
        }
    }

    fn choose_symbols(&mut self) -> Result<Option<&'static str>> {
        let icons = ["nerd", "unicode", "ascii"];
        let current = self.config.get("icons");
        let default = icons
            .iter()
            .position(|&value| value == current)
            .unwrap_or(1);
        println!("\nTerminal appearance\nChoose a row with three clear, aligned symbols.");
        for (index, row) in [
            "󰄬 Done     Warning     Error",
            "✓ Done    ▲ Warning    ✗ Error",
            "o Done    ! Warning    x Error",
        ]
        .into_iter()
        .enumerate()
        {
            println!("  [{}]  {row}", index + 1);
        }
        let question = format!("Symbols [enter={}, q cancel]", default + 1);
        while let Some(answer) = self.prompt.ask(&question)? {
            let index = if answer.is_empty() {
                Some(default)
            } else {
                answer
                    .parse::<usize>()
                    .ok()
                    .and_then(|value| value.checked_sub(1))
            };
            if let Some(&icon) = index.and_then(|index| icons.get(index)) {
                println!(
                    "  {} Using {icon} symbols.",
                    if icon == "ascii" { "o" } else { "✓" }
                );
                return Ok(Some(icon));
            }
            println!("Choose 1, 2 or 3.");
        }
        Ok(None)
    }

    /// Asks for the agents and what depends on them. Every question goes back to the agents.
    fn choose_options(&mut self, choice: &mut Choice) -> Result<Step<()>> {
        loop {
            let agents = match self.choose_agents(&choice.agents)? {
                Step::Next(agents) => agents,
                Step::Back => return Ok(Step::Back),
                Step::Cancel => return Ok(Step::Cancel),
            };
            choice.agents = agents;
            let claude = if choice.claude() {
                self.choose_memory(choice)?
                    .and_then(|()| self.choose_session(choice))?
            } else {
                choice.memory = false;
                Step::Next(())
            };
            match claude.and_then(|()| self.choose_integrations(choice))? {
                Step::Back => {}
                step => return Ok(step),
            }
        }
    }

    fn choose_agents(&mut self, current: &str) -> Result<Step<String>> {
        loop {
            println!(
                "\n  2. Agents\n  Select the agents that should receive your project context.\n"
            );
            for agent in AGENTS {
                println!(
                    "   {agent:<8} {}",
                    if agents::installed(agent) {
                        "installed"
                    } else {
                        "not installed"
                    }
                );
            }
            println!("   Write the names separated by commas, or none.");
            let answer = match self
                .prompt
                .step(&format!("Agents [{current}, b back, q cancel]"))?
            {
                Step::Next(answer) => answer,
                step => return Ok(step),
            };
            let Some(names) = self.names("Setup › Agents", &AGENTS, &answer, current)? else {
                continue;
            };
            if names == "none" || config::valid_agents(&names) {
                return Ok(Step::Next(names));
            }
            println!(
                "   '{names}' is not valid: write claude, codex or copilot once each, separated by commas, or none."
            );
        }
    }

    fn choose_memory(&mut self, choice: &mut Choice) -> Result<Step<()>> {
        println!(
            "\n  3. Claude memory\n  Choose whether project memories travel with your archive.\n\n   You can keep in the private archive the memories Claude writes for your projects."
        );
        let question = format!(
            "Sync the memory? [y/n, enter={}, b back, q cancel]",
            if choice.memory { "Y" } else { "N" }
        );
        while let Some(answer) = self.prompt.ask(&question)? {
            match answer.to_ascii_lowercase().as_str() {
                "" => {}
                "y" | "yes" => choice.memory = true,
                "n" | "no" => choice.memory = false,
                "b" => return Ok(Step::Back),
                _ => {
                    println!("   Answer y or n.");
                    continue;
                }
            }
            return Ok(Step::Next(()));
        }
        Ok(Step::Cancel)
    }

    fn choose_session(&mut self, choice: &mut Choice) -> Result<Step<()>> {
        println!(
            "\n  4. Session start\n  Choose what Engramma does when a Claude Code session starts on this computer.\n\n   check   fetch the archive and tell Claude what is new or unsaved, without changing files\n   update  also download the archive and apply the shared settings\n   off     nothing: eng sync receives the archive when you run it\n   Only this computer: eng config set session_start <mode> changes it later."
        );
        let question = format!(
            "Session start [check/update/off, enter={}, b back, q cancel]",
            choice.session
        );
        while let Some(answer) = self.prompt.ask(&question)? {
            match answer.as_str() {
                "" => {}
                "check" | "update" | "off" => choice.session = answer,
                "b" => return Ok(Step::Back),
                _ => {
                    println!("   Answer check, update or off.");
                    continue;
                }
            }
            return Ok(Step::Next(()));
        }
        Ok(Step::Cancel)
    }

    /// Asks only when the archive is on this computer and lists integrations.
    fn choose_integrations(&mut self, choice: &mut Choice) -> Result<Step<()>> {
        if matches!(choice.source, Source::New | Source::Remote(_)) {
            return Ok(Step::Next(()));
        }
        let list = storage::read_optional(&choice.directory.join("shared/integrations.txt"))?;
        let names = manifest(&list)
            .filter_map(|line| line.split_whitespace().next())
            .collect::<Vec<_>>();
        if names.is_empty() {
            return Ok(Step::Next(()));
        }
        println!(
            "\n  5. Integrations\n  Select the integrations you use on this computer.\n   In the archive: {}",
            names.join(" ")
        );
        let default = if choice.integrations.is_empty() {
            "all"
        } else {
            &choice.integrations
        };
        let question = format!("Integrations [{default}, b back, q cancel]");
        loop {
            let answer = match self.prompt.step(&question)? {
                Step::Next(answer) => answer,
                Step::Back => return Ok(Step::Back),
                Step::Cancel => return Ok(Step::Cancel),
            };
            let Some(selected) = self.names("Setup › Integrations", &names, &answer, default)?
            else {
                continue;
            };
            let mut seen = BTreeSet::new();
            if matches!(selected.as_str(), "all" | "none")
                || selected
                    .split(',')
                    .all(|name| names.contains(&name) && seen.insert(name))
            {
                choice.integrations = selected;
                return Ok(Step::Next(()));
            }
            println!("   Choose from {}, all or none.", names.join(" "));
        }
    }

    /// Names written in an answer, or chosen from a list after `?`. `None` asks again.
    fn names(
        &self,
        title: &str,
        labels: &[&str],
        answer: &str,
        default: &str,
    ) -> Result<Option<String>> {
        if answer == "?" && !self.plain {
            multi(title, labels, default, self.style)
        } else {
            Ok(Some(compact(answer, default)))
        }
    }

    /// Chooses one row from a list. `None` when it was closed.
    fn pick<'l>(&self, title: &str, labels: &[&'l str]) -> Result<Option<&'l str>> {
        let rows = labels
            .iter()
            .map(|&label| label.to_owned())
            .collect::<Vec<_>>();
        let chosen = crate::picker::choose(title, "", &rows, &mut Default::default(), self.style)?;
        Ok(chosen.map(|index| labels[index]))
    }
}

fn identity(directory: &Path) -> Result<()> {
    let repo = Repository::new(if directory.join(".git").exists() {
        directory
    } else {
        Path::new("/")
    });
    let name = repo
        .probe(&["config", "--get", "user.name"])?
        .filter(|value| !value.is_empty());
    let email = repo
        .probe(&["config", "--get", "user.email"])?
        .filter(|value| !value.is_empty());
    if let (Some(name), Some(email)) = (&name, &email) {
        println!(
            "   Git identity: {} <{}>",
            String::from_utf8_lossy(name).trim_end(),
            String::from_utf8_lossy(email).trim_end()
        );
    } else {
        println!(
            "   Git identity missing: the archive commits need it. Set it in another terminal:"
        );
        if name.is_none() {
            println!("      git config --global user.name \"Your Name\"");
        }
        if email.is_none() {
            println!("      git config --global user.email you@example.com");
        }
    }
    Ok(())
}
