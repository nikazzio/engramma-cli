use crate::{
    Error, Result, archive, archive_config, archive_push, archive_sync,
    config::{self, Config},
    destination,
    global_settings::{self, Homes},
    installation,
    json_merge::{Kind, Mode as MergeMode},
    log::RunLog,
    memory_report::MemoryReport,
    mise::Mise,
    profile::ComputerProfile,
    program, project_destinations, project_sync, session, storage,
    style::{Style, shell_path},
    workspace_checks::{Audit, Mode},
};
use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Default)]
struct Arguments<'a> {
    inputs: Vec<&'a str>,
    agents: Option<&'a str>,
    integrations: Option<&'a str>,
    session: Option<&'a str>,
    memory: Option<&'a str>,
    wizard: bool,
    dry: bool,
    verbose: bool,
}

impl<'a> Arguments<'a> {
    fn parse(words: &[&'a str]) -> Result<Self> {
        let mut options = Self::default();
        let mut words = words.iter().copied();
        while let Some(word) = words.next() {
            match word {
                "-n" | "--dry-run" => options.dry = true,
                "-v" | "--verbose" => options.verbose = true,
                "--wizard" => options.wizard = true,
                "--agents" | "--claude-memory" | "--integrations" | "--session-start" => {
                    let value = words
                        .next()
                        .filter(|value| !value.is_empty() && !value.starts_with('-'))
                        .ok_or_else(|| {
                            Error::usage("setup", format!("Missing value after {word}"))
                        })?;
                    match word {
                        "--agents" if value == "none" || config::valid_agents(value) => {
                            options.agents = Some(value)
                        }
                        "--claude-memory" if matches!(value, "on" | "off") => {
                            options.memory = Some(value)
                        }
                        "--integrations" => options.integrations = Some(value),
                        "--session-start"
                            if matches!(value, "manual" | "off" | "check" | "update") =>
                        {
                            options.session = Some(value)
                        }
                        _ => {
                            return Err(Error::usage(
                                "setup",
                                format!("Invalid value for {word}: {value}"),
                            ));
                        }
                    }
                }
                flag if flag.starts_with('-') => {
                    return Err(Error::usage("setup", format!("Unknown option: {flag}")));
                }
                argument => options.inputs.push(argument),
            }
        }
        if options.inputs.len() > 2 {
            return Err(Error::usage(
                "setup",
                "Usage: eng setup [directory or Git address] [destination]",
            ));
        }
        Ok(options)
    }
}

fn git_address(source: &str) -> bool {
    source.split_once("://").is_some_and(|(scheme, _)| {
        scheme
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_lowercase)
            && scheme.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"+.-".contains(&byte)
            })
    }) || crate::workspace_environment::ssh_host(source).is_some()
}

fn free(path: &Path) -> bool {
    match path.symlink_metadata() {
        Ok(meta) => {
            meta.is_dir() && fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none())
        }
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

fn attach(args: &Arguments<'_>, style: &Style) -> Result<Option<PathBuf>> {
    let source = args.inputs[0];
    let path = Path::new(source);
    let archive;
    if path.is_dir() {
        if args.inputs.len() != 1 {
            return Err(Error::usage(
                "setup",
                "The destination directory is only used with a Git address",
            ));
        }
        archive = archive::select(Some(source))?;
        archive_config::check(&archive, style)?;
    } else if git_address(source) {
        let path = args
            .inputs
            .get(1)
            .map(PathBuf::from)
            .unwrap_or_else(|| config::home().join("engramma-data"));
        archive = destination::resolve(&path)?;
        if !free(&archive) {
            return Err(Error::fail(format!(
                "{} exists and is not empty: leaving it alone",
                config::short(&archive)
            )));
        }
        archive_config::check(&archive, style)?;
        if args.dry {
            println!(
                " ◇ would clone {source} into {} and save the path in {}",
                config::short(&archive),
                config::short(&archive_config::path())
            );
            if let Some(agents) = args.agents {
                println!("   requested agents: {agents}");
            }
            if let Some(memory) = args.memory {
                println!("   requested Claude memory: {memory}");
            }
            return Ok(None);
        }
        let parent = archive
            .parent()
            .ok_or_else(|| Error::fail("Cannot determine the clone destination"))?;
        fs::create_dir_all(parent)?;
        let stage = tempfile::Builder::new()
            .prefix(".engramma-clone-")
            .tempdir_in(parent)?;
        let checkout = stage.path().join("checkout");
        let mut git = Command::new("git");
        git.args(["clone", "--quiet", "--", source])
            .arg(&checkout)
            .env(
                "GIT_SSH_COMMAND",
                "ssh -o BatchMode=yes -o ConnectTimeout=10",
            )
            .env("GIT_TERMINAL_PROMPT", "0")
            .stderr(Stdio::null());
        if let Some(socket) = archive_push::agent_socket() {
            git.env("SSH_AUTH_SOCK", socket);
        }
        if !git.status()?.success() {
            return Err(Error::fail(format!(
                "clone of {source} failed (right address? SSH key in the agent?)"
            )));
        }
        if !checkout.join("workspaces").is_dir() {
            return Err(Error::fail(format!(
                "{source} is not an Engramma archive: workspaces/ is missing at the root"
            )));
        }
        if !free(&archive) || fs::rename(&checkout, &archive).is_err() {
            return Err(Error::fail(format!(
                "cannot create {}",
                config::short(&archive)
            )));
        }
        println!(" ✓ archive cloned into {}", config::short(&archive));
    } else {
        return Err(Error::fail(format!(
            "'{source}' is neither a directory nor a Git address"
        )));
    }
    if args.dry {
        println!(
            " ◇ would save {} in {}",
            config::short(&archive),
            config::short(&archive_config::path())
        );
    } else {
        archive_config::remember(&archive, style).map_err(|_| {
            Error::fail(format!(
                "archive available in {}, path not saved. To link it: eng setup {}",
                config::short(&archive),
                shell_path(&archive)
            ))
        })?;
        println!(
            " ✓ path saved in {}",
            config::short(&archive_config::path())
        );
    }
    Ok(Some(archive))
}

fn save_preferences(archive: &Path, profile: &ComputerProfile, args: &Arguments<'_>) -> Result<()> {
    let agents = args
        .agents
        .or(profile.agents.selected.as_deref())
        .unwrap_or("claude");
    let claude = agents.split(',').any(|agent| agent == "claude");
    let memory = args
        .memory
        .unwrap_or(if claude && profile.agents.claude_memory {
            "on"
        } else {
            "off"
        });
    if !claude && (args.memory == Some("on") || args.session.is_some()) {
        return Err(Error::usage(
            "setup",
            "Claude memory and --session-start need Claude Code among the agents of this computer",
        ));
    }
    if let Some(request) = args.integrations {
        let entries = storage::read_optional(&archive.join("global/integrations.txt"))?;
        let known = entries
            .lines()
            .filter_map(|line| line.split('#').next()?.split_whitespace().next())
            .collect::<BTreeSet<_>>();
        let mut seen = BTreeSet::new();
        if !matches!(request, "all" | "none")
            && !request
                .split(',')
                .all(|name| known.contains(name) && seen.insert(name))
        {
            return Err(Error::usage(
                "setup",
                format!("Unknown or repeated integration in '{request}'"),
            ));
        }
    }
    if args.dry || (args.agents.is_none() && args.memory.is_none() && args.integrations.is_none()) {
        return Ok(());
    }
    let root = config::root();
    fs::create_dir_all(&root)?;
    let _guard = storage::lock(fs::File::open(&root)?, 5)?;
    if args.agents.is_some() || args.memory.is_some() {
        let file = root.join("agent-profiles").join(&profile.archive_key);
        storage::Snapshot::read(&file)?.publish(format!("{agents} {memory}\n").as_bytes())?;
    }
    if let Some(request) = args.integrations {
        let file = root.join("integration-profiles").join(&profile.archive_key);
        storage::Snapshot::read(&file)?.publish(format!("{request}\n").as_bytes())?;
    }
    Ok(())
}

pub(crate) fn run(
    explicit: Option<&str>,
    words: &[&str],
    config: &Config,
    style: &Style,
) -> Result<()> {
    let args = Arguments::parse(words)?;
    if args.wizard {
        return Err(Error::fail(
            "The guided setup is not yet available in the Rust build.",
        ));
    }
    let linked = !args.inputs.is_empty() && !args.dry;
    let archive = if args.inputs.is_empty() {
        archive::select(explicit)?
    } else {
        let Some(archive) = attach(&args, style)? else {
            return Ok(());
        };
        archive
    };
    let _guard = if args.dry {
        None
    } else {
        Some(archive::lock(&archive)?)
    };
    let mut log = RunLog::start(config);
    let profile = ComputerProfile::load(&archive, config, style)?;
    save_preferences(&archive, &profile, &args)?;
    if !args.dry {
        let mut memory = MemoryReport::default();
        archive_sync::receive(&archive, config, &mut log, &mut memory)?;
        memory.finish(&mut log);
    }
    let profile = ComputerProfile::load(&archive, config, style)?;
    let mode = if args.dry { Mode::Dry } else { Mode::Apply };
    println!(
        " Engramma · setup{}",
        if args.dry { " · local preview" } else { "" }
    );
    log.line("Engramma · setup");
    let audit = inspect(&archive, config, &profile, mode)?;
    let failed = project_sync::report(&audit, style, &mut log, args.verbose);
    if mode == Mode::Apply && project_destinations::agent(&profile.agents, "claude") {
        if let Some(value) = args.session {
            config.command(&["set", "session_start", value], style)?;
        } else {
            session::apply(&config.get("session_start"), style)?;
        }
    }
    if failed && linked {
        eprintln!("archive linked, configuration to complete. Try again with: eng setup");
    }
    let message = "Workstation configuration is incomplete in the Rust build.";
    log.line(message);
    Err(Error::fail(message))
}

pub(crate) fn inspect(
    archive: &Path,
    config: &Config,
    profile: &ComputerProfile,
    mode: Mode,
) -> Result<Audit> {
    let mut audit = Audit {
        mode,
        review: false,
        name: "configuration".into(),
        directory: archive.to_owned(),
        items: Vec::new(),
        repos: Vec::new(),
    };
    for problem in config.problems() {
        audit.notice(None, "warning", problem);
    }
    let settings = config::root().join("config");
    if mode == Mode::Apply && !settings.exists() {
        match storage::create_if_missing(&settings, config::template().as_bytes()) {
            Ok(()) => audit.notice(
                None,
                "done",
                format!(
                    "settings file with every key commented: {} (eng config edit)",
                    config::short(&settings)
                ),
            ),
            Err(_) => audit.notice(
                None,
                "problem",
                format!(
                    "cannot write the settings file {}",
                    config::short(&settings)
                ),
            ),
        }
    }
    command_links(&mut audit, archive, profile)?;
    let mise = Mise::load();
    if mise.is_none() {
        audit.notice(None, "problem", "mise not installed");
    }
    let global = archive.join("global");
    let entries = storage::read_optional(&global.join("requires.txt"))?;
    let mut seen = BTreeSet::new();
    for line in entries.lines() {
        let mut fields = line
            .split('#')
            .next()
            .unwrap_or_default()
            .split_whitespace();
        let Some(name) = fields.next().filter(|name| seen.insert(*name)) else {
            continue;
        };
        let optional = fields.next() == Some("optional");
        let present = mise.as_ref().map_or_else(
            || program::find(name, std::env::var_os("PATH").as_deref()).is_some(),
            |mise| mise.has_program(name),
        );
        let (status, message) = if present {
            ("fine", name.to_owned())
        } else if optional {
            ("fine", format!("{name} missing, optional"))
        } else {
            ("problem", format!("{name} not installed"))
        };
        audit.notice(None, status, message);
    }
    global_links(&mut audit, archive, profile)?;
    let merge_mode = if mode == Mode::Apply {
        MergeMode::Run
    } else {
        MergeMode::Dry
    };
    for outcome in global_settings::reconcile(archive, profile, merge_mode, mode == Mode::Apply)? {
        let source = outcome.source;
        match outcome.events {
            Err(error) => audit.notice(
                None,
                "problem",
                format!(
                    "{source}: settings merge failed ({}). Try again with eng setup",
                    error.message
                ),
            ),
            Ok(events) => {
                for event in events {
                    let (status, message) = match event.kind {
                        Kind::Applied => (
                            if mode == Mode::Apply {
                                "done"
                            } else if mode == Mode::Dry {
                                "planned"
                            } else {
                                "problem"
                            },
                            format!(
                                "{source} {} ← engramma{}",
                                event.path,
                                if mode == Mode::Apply {
                                    ""
                                } else {
                                    ", to apply"
                                }
                            ),
                        ),
                        Kind::Adopted => (
                            if mode == Mode::Apply {
                                "done"
                            } else if mode == Mode::Dry {
                                "planned"
                            } else {
                                "problem"
                            },
                            format!(
                                "{source} {} → engramma{}",
                                event.path,
                                if mode == Mode::Apply {
                                    ""
                                } else {
                                    ", to adopt"
                                }
                            ),
                        ),
                        Kind::Conflict => (
                            "problem",
                            format!("{source} {}: changed on both sides", event.path),
                        ),
                        Kind::Invalid | Kind::Blocked => {
                            ("problem", format!("{source}: {}", event.detail))
                        }
                    };
                    audit.notice(None, status, message);
                }
            }
        }
    }
    Ok(audit)
}

fn recorded_link(
    audit: &mut Audit,
    archive: &Path,
    profile: &ComputerProfile,
    source: &Path,
    destination: &Path,
    label: &str,
) {
    let fresh = destination
        .symlink_metadata()
        .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound);
    audit.link(archive, source, destination, None, label, false);
    if fresh
        && audit.mode == Mode::Apply
        && fs::read_link(destination).is_ok_and(|path| path == source)
        && installation::record(destination, archive, &profile.archive_key, None).is_err()
    {
        audit.notice(
            None,
            "warning",
            format!(
                "cannot record {} for the uninstall",
                config::short(destination)
            ),
        );
    }
}

fn command_links(audit: &mut Audit, archive: &Path, profile: &ComputerProfile) -> Result<()> {
    let executable = std::env::current_exe()?;
    let bin = config::home().join(".local/bin");
    for name in ["engramma", "eng"] {
        // Command links are removed separately during detach.
        audit.link(
            archive,
            &executable,
            &bin.join(name),
            None,
            &format!("{name} command"),
            false,
        );
    }
    let program = executable
        .ancestors()
        .skip(1)
        .find(|path| path.join("completions/eng.bash").is_file());
    if let Some(program) = program {
        let data = config::directory("XDG_DATA_HOME", ".local/share");
        for (source, target) in [
            ("eng.bash", "bash-completion/completions/eng"),
            ("eng.bash", "bash-completion/completions/engramma"),
            ("_eng", "zsh/site-functions/_eng"),
        ] {
            recorded_link(
                audit,
                archive,
                profile,
                &program.join("completions").join(source),
                &data.join(target),
                target,
            );
        }
    }
    Ok(())
}

fn global_links(audit: &mut Audit, archive: &Path, profile: &ComputerProfile) -> Result<()> {
    let global = archive.join("global");
    let homes = Homes::load();
    for line in storage::read_optional(&global.join("links.txt"))?.lines() {
        let mut fields = line
            .split('#')
            .next()
            .unwrap_or_default()
            .split_whitespace();
        let (Some(source), Some(target)) = (fields.next(), fields.next()) else {
            continue;
        };
        let Some(target) = homes.expand(target).filter(|path| path.is_absolute()) else {
            audit.notice(None, "problem", format!("{source}: placeholder not allowed in the destination (use the documented paths)"));
            continue;
        };
        let tokens = fields.collect::<Vec<_>>();
        if tokens.iter().any(|word| {
            word.strip_prefix('@')
                .is_some_and(|name| !profile.integrations.includes(name))
        }) || (profile.agents.selected.is_some()
            && homes
                .agent(source, &target)
                .is_some_and(|agent| !project_destinations::agent(&profile.agents, agent)))
        {
            continue;
        }
        let source_path = Path::new(source);
        if !source_path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        {
            audit.notice(None, "problem", format!("{source}: invalid global source"));
            continue;
        }
        let file = global.join(source);
        if !file.is_file() {
            audit.notice(
                None,
                "problem",
                format!("{source}: listed in global/links.txt but missing from global/"),
            );
        } else if tokens.first() != Some(&"merge") {
            recorded_link(audit, archive, profile, &file, &target, source);
        }
    }
    if project_destinations::agent(&profile.agents, "claude") {
        let skills = archive.join("skills");
        let home = config::directory("ENGRAMMA_CLAUDE_HOME", ".claude").join("skills");
        if skills.is_dir() {
            let mut entries = fs::read_dir(&skills)?.collect::<std::io::Result<Vec<_>>>()?;
            entries.sort_by_key(fs::DirEntry::file_name);
            for item in entries {
                if item.path().is_dir() && !item.file_name().as_encoded_bytes().starts_with(b".") {
                    let label = format!("skill {}", item.file_name().to_string_lossy());
                    recorded_link(
                        audit,
                        archive,
                        profile,
                        &item.path(),
                        &home.join(item.file_name()),
                        &label,
                    );
                }
            }
        }
    }
    Ok(())
}
