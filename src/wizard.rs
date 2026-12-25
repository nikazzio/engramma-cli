use crate::{
    Result, archive, archive_config, archive_push,
    cancellation::Cancellation,
    config::{self, Config},
    destination,
    git::Repository,
    init, project_sync, storage,
    style::Style,
    workspace_checks::manifest,
    workstation,
};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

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
    ssh: Option<crate::wizard_ssh::Agent>,
}

pub(crate) struct Prompt {
    terminal: io::BufReader<fs::File>,
    cancel: Cancellation,
}

impl Prompt {
    fn open() -> Result<Self> {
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

    /// Waits for an answer or for Ctrl+C.
    fn wait(&self) -> Result<()> {
        let timeout = Timespec {
            tv_sec: 0,
            tv_nsec: 100_000_000,
        };
        while self.terminal.buffer().is_empty() {
            self.check()?;
            let mut terminal = [PollFd::new(self.terminal.get_ref(), PollFlags::IN)];
            match poll(&mut terminal, Some(&timeout)) {
                Ok(0) | Err(Errno::INTR) => {}
                Ok(_) => break,
                Err(error) => return Err(io::Error::from(error).into()),
            }
        }
        Ok(())
    }

    pub(crate) fn ask(&mut self, prompt: &str) -> Result<Option<String>> {
        self.check()?;
        write!(self.terminal.get_mut(), "\n  > {prompt} ")?;
        self.terminal.get_mut().flush()?;
        self.wait()?;
        let mut line = String::new();
        let size = self.terminal.read_line(&mut line)?;
        let answer = line.trim();
        Ok((size > 0 && !matches!(answer, "q" | "Q")).then(|| answer.to_owned()))
    }
}

pub(crate) fn run(
    explicit: Option<&str>,
    config: &Config,
    style: &Style,
    plain: bool,
    dry: bool,
    forced: bool,
) -> Result<()> {
    let mut prompt = Prompt::open()?;
    println!(
        "\n  {}  Engramma guided setup\n  Enter accepts the default. Type q to cancel.",
        style.brand()
    );
    let finished = guide(&mut prompt, explicit, config, style, plain, dry, forced);
    prompt.check()?;
    if !finished? {
        println!("Setup cancelled.");
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn guide(
    prompt: &mut Prompt,
    explicit: Option<&str>,
    config: &Config,
    style: &Style,
    plain: bool,
    dry: bool,
    forced: bool,
) -> Result<bool> {
    let appearance = if !plain
        && config::variable("ENGRAMMA_ICONS").is_none()
        && (forced || config.get("icons") == "auto")
    {
        let icons = ["nerd", "unicode", "ascii"];
        let default = icons
            .iter()
            .position(|&value| value == config.get("icons"))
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
        loop {
            let Some(answer) = prompt.ask(&format!("Symbols [enter={}, q cancel]", default + 1))?
            else {
                return Ok(false);
            };
            let index = if answer.is_empty() {
                Some(default)
            } else {
                answer
                    .parse::<usize>()
                    .ok()
                    .and_then(|value| value.checked_sub(1))
            };
            if let Some(icon) = index.and_then(|index| icons.get(index)) {
                println!(
                    "  {} Using {icon} symbols.",
                    if *icon == "ascii" { "o" } else { "✓" }
                );
                break Some(*icon);
            }
            println!("Choose 1, 2 or 3.");
        }
    } else {
        None
    };
    'archive: loop {
        let Some(mut choice) = choose_source(prompt, explicit, config, style, dry, plain)? else {
            return Ok(false);
        };
        identity(&choice.directory)?;
        'agents: loop {
            println!(
                "\n  2. Agents\n  Select the agents that should receive your project context.\n"
            );
            for agent in ["claude", "codex", "copilot"] {
                println!(
                    "   {agent:<8} {}",
                    if crate::agents::installed(agent) {
                        "installed"
                    } else {
                        "not installed"
                    }
                );
            }
            println!("   Write the names separated by commas, or none.");
            let Some(answer) =
                prompt.ask(&format!("Agents [{}, b back, q cancel]", choice.agents))?
            else {
                return Ok(false);
            };
            if answer == "b" {
                continue 'archive;
            }
            let names = if answer == "?" && !plain {
                let labels = ["claude", "codex", "copilot"];
                let Some(answer) = multi("Setup › Agents", &labels, &choice.agents, style)?
                else {
                    continue;
                };
                answer
            } else {
                compact(&answer, &choice.agents)
            };
            if names != "none" && !config::valid_agents(&names) {
                println!(
                    "   '{names}' is not valid: write claude, codex or copilot once each, separated by commas, or none."
                );
                continue;
            }
            choice.agents = names;
            let claude = choice.agents.split(',').any(|agent| agent == "claude");
            if claude {
                println!(
                    "\n  3. Claude memory\n  Choose whether project memories travel with your archive.\n\n   You can keep in the private archive the memories Claude writes for your projects."
                );
                loop {
                    let default = if choice.memory { "Y" } else { "N" };
                    let Some(answer) = prompt.ask(&format!(
                        "Sync the memory? [y/n, enter={default}, b back, q cancel]"
                    ))?
                    else {
                        return Ok(false);
                    };
                    match answer.to_ascii_lowercase().as_str() {
                        "" => break,
                        "y" | "yes" => {
                            choice.memory = true;
                            break;
                        }
                        "n" | "no" => {
                            choice.memory = false;
                            break;
                        }
                        "b" => continue 'agents,
                        _ => println!("   Answer y or n."),
                    }
                }
                println!(
                    "\n  4. Session start\n  Choose what Engramma does when a Claude Code session starts on this computer.\n\n   check   fetch the archive and tell Claude what is new or unsaved, without changing files\n   update  also download the archive and apply the shared settings\n   off     nothing: eng sync receives the archive when you run it\n   Only this computer: eng config set session_start <mode> changes it later."
                );
                loop {
                    let Some(answer) = prompt.ask(&format!(
                        "Session start [check/update/off, enter={}, b back, q cancel]",
                        choice.session
                    ))?
                    else {
                        return Ok(false);
                    };
                    match answer.as_str() {
                        "" => break,
                        "check" | "update" | "off" => {
                            choice.session = answer;
                            break;
                        }
                        "b" => continue 'agents,
                        _ => println!("   Answer check, update or off."),
                    }
                }
            } else {
                choice.memory = false;
            }
            if matches!(choice.source, Source::Local | Source::Reuse) {
                let list =
                    storage::read_optional(&choice.directory.join("shared/integrations.txt"))?;
                let names = manifest(&list)
                    .filter_map(|line| line.split_whitespace().next())
                    .collect::<Vec<_>>();
                if !names.is_empty() {
                    println!(
                        "\n  5. Integrations\n  Select the integrations you use on this computer.\n   In the archive: {}",
                        names.join(" ")
                    );
                    let default = if choice.integrations.is_empty() {
                        "all"
                    } else {
                        &choice.integrations
                    };
                    loop {
                        let Some(answer) =
                            prompt.ask(&format!("Integrations [{default}, b back, q cancel]"))?
                        else {
                            return Ok(false);
                        };
                        if answer == "b" {
                            continue 'agents;
                        }
                        let selected = if answer == "?" && !plain {
                            let Some(answer) =
                                multi("Setup › Integrations", &names, default, style)?
                            else {
                                continue;
                            };
                            answer
                        } else {
                            compact(&answer, default)
                        };
                        let mut seen = BTreeSet::new();
                        if matches!(selected.as_str(), "all" | "none")
                            || selected
                                .split(',')
                                .all(|name| names.contains(&name) && seen.insert(name))
                        {
                            choice.integrations = selected;
                            break;
                        }
                        println!("   Choose from {}, all or none.", names.join(" "));
                    }
                }
            }
            'preview: loop {
                // A new or cloned archive has no earlier version to compare.
                let mut commit = None;
                let directory = choice.directory.to_string_lossy();
                let memory = if choice.memory { "on" } else { "off" };
                println!(
                    "\n  6. Preview\n  Review the destination and the choices below before applying.\n\n   Archive: {}\n   Agents: {}\n   Claude memory: {memory}",
                    config::short(&choice.directory),
                    choice.agents
                );
                if claude {
                    println!("   Session start: {}", choice.session);
                }
                if !choice.integrations.is_empty() {
                    println!("   Integrations: {}", choice.integrations);
                }
                match &choice.source {
                    Source::New => {
                        init::run(&[&directory, "--dry-run"], style)?;
                        println!(
                            "   Then I would link the eng command, check Git and mise, and prepare the chosen agents."
                        );
                    }
                    _ => {
                        if matches!(choice.source, Source::Local | Source::Reuse) {
                            commit = Some(workstation::archive_commit(&choice.directory)?);
                        }
                        if matches!(choice.source, Source::Remote(_)) {
                            println!(
                                "   After the clone Engramma can check the archive and computer files."
                            );
                        }
                        if let Err(error) = configure(&choice, None, config, style, true)
                            && (dry || error.code > 1 || !error.message.is_empty())
                        {
                            return Err(error);
                        }
                    }
                }
                if dry {
                    return Ok(true);
                }
                println!("\nThe archive and workstation setup shown above has not been applied.");
                loop {
                    let Some(answer) =
                        prompt.ask("Apply the setup? [y apply, e edit, N cancel]")?
                    else {
                        return Ok(false);
                    };
                    match answer.to_ascii_lowercase().as_str() {
                        "e" | "edit" => continue 'agents,
                        "y" | "yes" => {
                            if apply(&choice, commit.as_deref(), config, style, appearance)?
                                == workstation::Outcome::Changed
                            {
                                println!("\n {}", workstation::NEW_PLAN);
                                continue 'preview;
                            }
                            next_steps(prompt, &choice, config, style, plain)?;
                            return Ok(true);
                        }
                        "" | "n" | "no" => return Ok(false),
                        _ => println!("   Answer y, e or n."),
                    }
                }
            }
        }
    }
}

fn multi(title: &str, labels: &[&str], default: &str, style: &Style) -> Result<Option<String>> {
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

fn compact(answer: &str, default: &str) -> String {
    if answer.is_empty() {
        default.to_owned()
    } else {
        answer.chars().filter(|ch| !ch.is_whitespace()).collect()
    }
}

fn choose_source(
    prompt: &mut Prompt,
    explicit: Option<&str>,
    config: &Config,
    style: &Style,
    dry: bool,
    plain: bool,
) -> Result<Option<Choice>> {
    let selected = archive::select(explicit).ok();
    let default = config::home().join("engramma-data");
    println!("\n  1. Archive\n  Where should this computer keep your private context?\n");
    let locked = selected.is_some() && archive_config::saved()?.is_some();
    if let Some(path) = &selected {
        println!(
            "   Selected archive: {}\n   [1]  Use this archive",
            config::short(path)
        );
        if locked {
            println!("   To link another one, detach the saved archive with eng detach all.");
        }
    } else {
        println!("   [1]  Create an empty archive");
    }
    if !locked {
        println!("   [2]  Link an existing directory\n   [3]  Clone a private repository");
        if selected.is_some() {
            println!("   [4]  Create an empty archive");
        }
    }
    loop {
        let Some(input) = prompt.ask("Choice [1, q cancel]")? else {
            return Ok(None);
        };
        let menu = if !plain && input == "?" {
            let options = if locked {
                vec!["Use this archive"]
            } else if selected.is_some() {
                vec![
                    "Use this archive",
                    "Link an existing directory",
                    "Clone a private repository",
                    "Create an empty archive",
                ]
            } else {
                vec![
                    "Create an empty archive",
                    "Link an existing directory",
                    "Clone a private repository",
                ]
            };
            let options = options.into_iter().map(str::to_owned).collect::<Vec<_>>();
            let Some(chosen) = crate::picker::choose(
                "Setup › Archive",
                "",
                &options,
                &mut Default::default(),
                style,
            )?
            else {
                continue;
            };
            (chosen + 1).to_string()
        } else {
            input
        };
        let choice = if menu.is_empty() { "1" } else { &menu };
        let mut ssh = None;
        if locked && choice != "1" {
            println!("   Choose 1 to use the selected archive.");
            continue;
        }
        let (source, directory) = match choice {
            "1" if selected.is_some() => (Source::Reuse, selected.clone().unwrap_or_default()),
            "1" | "4" if choice == "1" || selected.is_some() => {
                let Some(input) = prompt.ask(&format!(
                    "Directory to create [{}, b back, q cancel]",
                    config::short(&default)
                ))?
                else {
                    return Ok(None);
                };
                if input == "b" {
                    continue;
                }
                let Some(directory) = full_path(&input, Some(&default))? else {
                    continue;
                };
                (Source::New, directory)
            }
            "2" => {
                let Some(input) = prompt.ask("Archive directory [b back, q cancel]")? else {
                    return Ok(None);
                };
                if input == "b" {
                    continue;
                }
                let Some(directory) = full_path(&input, None)? else {
                    continue;
                };
                if let Err(error) = archive::select(directory.to_str()) {
                    eprintln!("{}", error.message);
                    continue;
                }
                (Source::Local, directory)
            }
            "3" => {
                let Some(address) =
                    prompt.ask("Git address of the private repository [b back, q cancel]")?
                else {
                    return Ok(None);
                };
                if address == "b" {
                    continue;
                }
                if !workstation::git_address(&address) {
                    println!(
                        "   Enter a Git address, for example git@github.com:account/archive.git."
                    );
                    continue;
                }
                if !dry {
                    if let Some(host) = crate::wizard_ssh::host(&address) {
                        let Some(agent) = crate::wizard_ssh::prepare(prompt, host)? else {
                            return Ok(None);
                        };
                        ssh = agent;
                    }
                    match remote_access(prompt, &address, ssh.as_ref())? {
                        Remote::Cancel => return Ok(None),
                        Remote::Back => continue,
                        Remote::Continue => {}
                    }
                }
                let Some(input) = prompt.ask(&format!(
                    "Destination directory [{}, b back, q cancel]",
                    config::short(&default)
                ))?
                else {
                    return Ok(None);
                };
                if input == "b" {
                    continue;
                }
                let Some(directory) = full_path(&input, Some(&default))? else {
                    continue;
                };
                (Source::Remote(address), directory)
            }
            _ => {
                println!("   Choose one of the menu items.");
                continue;
            }
        };
        if let Err(error) = archive_config::check(&directory, style) {
            eprintln!("{}", error.message);
            continue;
        }
        if matches!(source, Source::New | Source::Remote(_)) && !workstation::free(&directory) {
            println!("   The directory exists and is not empty. Choose another destination.");
            continue;
        }
        let mut agents = config.get("default_agents");
        if agents == "archive" {
            agents = "none".into();
        }
        let mut memory = false;
        let mut integrations = String::new();
        if matches!(source, Source::Reuse | Source::Local) {
            let key = storage::path_hash(&directory)?;
            let profile = config.agent_profile(&directory, &key, style)?;
            agents = profile.selected.unwrap_or("claude".into());
            memory = profile.claude_memory;
            if config::root()
                .join("integration-profiles")
                .join(&key)
                .exists()
            {
                integrations = crate::integrations::Selection::load(&key, style)?
                    .value()
                    .into();
            }
        }
        let session = if config.chosen("session_start") {
            config.get("session_start")
        } else {
            "check".into()
        };
        return Ok(Some(Choice {
            source,
            directory,
            agents,
            memory,
            session,
            integrations,
            ssh,
        }));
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

enum Remote {
    Back,
    Continue,
    Cancel,
}

fn remote_access(
    prompt: &mut Prompt,
    address: &str,
    agent: Option<&crate::wizard_ssh::Agent>,
) -> Result<Remote> {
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
        let answered = prompt.cancel.run(&mut git);
        prompt.check()?;
        if answered.is_ok_and(|status| status.success()) {
            println!("   The archive answers.");
            return Ok(Remote::Continue);
        }
        println!("   Cannot read the archive.");
        match prompt
            .ask("[r check again, b back, c continue anyway, q cancel]")?
            .as_deref()
        {
            Some("r") => {}
            Some("b") => return Ok(Remote::Back),
            Some("c") => return Ok(Remote::Continue),
            _ => return Ok(Remote::Cancel),
        }
    }
}

fn apply(
    choice: &Choice,
    approved: Option<&str>,
    config: &Config,
    style: &Style,
    appearance: Option<&str>,
) -> Result<workstation::Outcome> {
    let directory = choice.directory.to_string_lossy();
    if matches!(choice.source, Source::New) {
        init::run(&[&directory], &Style::new(config, false, None))?;
    }
    let outcome = configure(choice, approved, config, style, false)?;
    if let Some(appearance) = appearance
        && outcome == workstation::Outcome::Finished
    {
        config.command(&["set", "icons", appearance], style, None)?;
    }
    Ok(outcome)
}

fn configure(
    choice: &Choice,
    approved: Option<&str>,
    config: &Config,
    style: &Style,
    preview: bool,
) -> Result<workstation::Outcome> {
    let directory = choice.directory.to_string_lossy();
    let mut args = vec![
        "--agents",
        &choice.agents,
        "--claude-memory",
        if choice.memory { "on" } else { "off" },
    ];
    if choice.agents.split(',').any(|agent| agent == "claude") {
        args.extend(["--session-start", &choice.session]);
    }
    if !choice.integrations.is_empty() {
        args.extend(["--integrations", &choice.integrations]);
    }
    let mut explicit = Some(directory.as_ref());
    match &choice.source {
        Source::Local => {
            explicit = None;
            args.push(&directory);
        }
        Source::Remote(source) => {
            explicit = None;
            args.extend([source.as_str(), &directory]);
        }
        _ => {}
    }
    if preview {
        return workstation::apply(
            explicit,
            &args,
            approved,
            config,
            style,
            false,
            workstation::Operation::Preview,
        );
    }
    crate::archive_push::using_socket(choice.ssh.as_ref().map(|agent| agent.socket()), || {
        workstation::apply(
            explicit,
            &args,
            approved,
            config,
            style,
            true,
            workstation::Operation::Setup,
        )
    })
}

fn next_steps(
    prompt: &mut Prompt,
    choice: &Choice,
    config: &Config,
    style: &Style,
    plain: bool,
) -> Result<()> {
    let archive = &choice.directory;
    let names = archive::workspaces(archive)?;
    if !matches!(choice.source, Source::New) && !names.is_empty() {
        println!(
            "\n  7. First workspace\n  Pick a workspace to bring onto this computer.\n\n   Available: {}",
            names.join(" ")
        );
        println!(
            "   Sync can clone or update the repos and push notes and memory to the archive remote."
        );
        if !plain {
            println!("   Type ? to search workspaces with the keyboard.");
        }
        while let Some(mut name) = prompt.ask("Workspace to sync [enter to skip]")? {
            if name == "?" && !plain {
                let Some(index) = crate::picker::choose(
                    "Setup › Workspace",
                    "",
                    &names,
                    &mut Default::default(),
                    style,
                )?
                else {
                    continue;
                };
                name.clone_from(&names[index]);
            }
            if name.is_empty() {
                break;
            }
            if names.contains(&name) {
                project_sync::run(archive.to_str(), &[&name], config, style, false, false)?;
                break;
            }
            println!("   Choose a workspace from the list.");
        }
    }
    println!("\nNext steps\n   eng check                    what is left to fix on this computer");
    if !names.is_empty() {
        println!(
            "   eng sync <workspace>         clone and link a workspace: {}",
            names.join(" ")
        );
    }
    Ok(())
}
