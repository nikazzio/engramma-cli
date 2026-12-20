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
    project_destinations, session, storage,
    style::{Style, shell_path},
    workspace_checks::{Audit, Mode},
    workstation_checks,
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
                        "--integrations"
                            if value.split(',').all(|name| {
                                !name.is_empty()
                                    && name.bytes().enumerate().all(|(index, byte)| {
                                        byte.is_ascii_lowercase()
                                            || byte.is_ascii_digit()
                                            || (index > 0 && byte == b'-')
                                    })
                            }) =>
                        {
                            options.integrations = Some(value)
                        }
                        "--session-start"
                            if matches!(value, "manual" | "off" | "check" | "update") =>
                        {
                            options.session = Some(value)
                        }
                        _ => {
                            return Err(Error::usage(
                                "setup",
                                if word == "--session-start" {
                                    "--session-start needs manual, off, check or update".into()
                                } else {
                                    format!("Invalid value for {word}: {value}")
                                },
                            ));
                        }
                    }
                }
                "--jobs" | "-j" | "--prune" => {
                    return Err(Error::usage(
                        "setup",
                        "--jobs and --prune only work with sync",
                    ));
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
        if options.memory == Some("on")
            && options
                .agents
                .is_some_and(|agents| !agents.split(',').any(|agent| agent == "claude"))
        {
            return Err(Error::usage("setup", "To sync memory, also select Claude"));
        }
        Ok(options)
    }
}

pub(crate) fn git_address(source: &str) -> bool {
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

pub(crate) fn free(path: &Path) -> bool {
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
            " {} would save {} in {}",
            style.preview(),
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

fn selected_agents(profile: &ComputerProfile, args: &Arguments<'_>) -> config::AgentProfile {
    let agents = args
        .agents
        .or(profile.agents.selected.as_deref())
        .unwrap_or("claude");
    let claude = agents.split(',').any(|agent| agent == "claude");
    let memory = claude
        && args
            .memory
            .map_or(profile.agents.claude_memory, |mode| mode == "on");
    config::AgentProfile {
        selected: Some(agents.to_owned()),
        claude_memory: memory,
    }
}

fn save_preferences(
    archive: &Path,
    profile: &ComputerProfile,
    args: &Arguments<'_>,
    config: &Config,
    style: &Style,
) -> Result<Vec<crate::workspace_checks::Notice>> {
    let planned = selected_agents(profile, args);
    let agents = planned.selected.as_deref().unwrap_or("claude");
    let claude = agents.split(',').any(|agent| agent == "claude");
    let memory = if planned.claude_memory { "on" } else { "off" };
    if !claude && args.memory == Some("on") {
        return Err(Error::usage("setup", "To sync memory, also select Claude"));
    }
    if !claude && args.session.is_some() {
        return Err(Error::fail(
            "--session-start needs Claude Code among the agents of this computer",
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
            let unknown = request
                .split(',')
                .find(|name| !known.contains(name))
                .unwrap_or(request);
            return Err(Error::fail(format!(
                "{unknown}: not in {}",
                config::short(&archive.join("global/integrations.txt"))
            )));
        }
    }
    let changes = if args.agents.is_some() || args.memory.is_some() {
        let mode = if args.dry { Mode::Dry } else { Mode::Apply };
        crate::detach::profile_transition(
            archive,
            config,
            style,
            &profile.agents,
            agents,
            memory == "on",
            mode,
        )?
    } else {
        Vec::new()
    };
    if args.dry || (args.agents.is_none() && args.memory.is_none() && args.integrations.is_none()) {
        return Ok(changes);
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
    Ok(changes)
}

pub(crate) fn run(
    explicit: Option<&str>,
    words: &[&str],
    config: &Config,
    style: &Style,
    plain: bool,
    non_interactive: bool,
) -> Result<()> {
    let args = Arguments::parse(words)?;
    let interactive = crate::terminal_prompt::interactive(non_interactive);
    let requested = !args.inputs.is_empty()
        || args.agents.is_some()
        || args.memory.is_some()
        || args.integrations.is_some()
        || args.session.is_some();
    if args.wizard && (!interactive || requested) {
        return Err(Error::usage(
            "setup",
            "the guided setup needs an interactive terminal and no archive or agent options",
        ));
    }
    let explicit_archive = explicit.is_some() || config::variable("ENGRAMMA_DATA_DIR").is_some();
    let first = match archive::select(explicit) {
        Ok(dir) => {
            let path = storage::path_hash(&dir)
                .ok()
                .map(|key| config::root().join("agent-profiles").join(key));
            dir.join("global/agents-defaults.txt").is_file()
                && path.is_none_or(|path| !path.exists())
        }
        Err(_) => {
            !explicit_archive
                && archive_config::saved()?.is_none()
                && config::variable("ENGRAMMA_DIR").is_none()
        }
    };
    if args.wizard || (!requested && first && interactive && !args.dry && !explicit_archive) {
        return crate::wizard::run(explicit, config, style, plain, args.dry, args.wizard);
    }
    execute(
        explicit,
        &args,
        config,
        style,
        interactive,
        Operation::Setup,
    )
}

pub(crate) fn unavailable(
    reason: &str,
    config: &Config,
    style: &Style,
    setup: bool,
    mode: Mode,
) -> Result<Audit> {
    let path = std::env::current_exe()?;
    let program = path.parent().unwrap_or(Path::new("/"));
    let mut audit = Audit {
        mode,
        review: None,
        name: "program".into(),
        directory: program.to_owned(),
        items: Vec::new(),
        repos: Vec::new(),
        memory: Vec::new(),
    };
    let placeholder = config::home().join("engramma-data");
    println!(" ARCHIVE");
    eprintln!(
        "   {} archive: not available · {reason}",
        style.error(style.error_icon())
    );
    println!(" THIS COMPUTER");
    command_links(&mut audit, &placeholder, None)?;
    workstation_checks::commands(&mut audit, config)?;
    if Mise::load().is_none() {
        audit.notice(None, "problem", "mise not installed");
    }
    if crate::agents::installed("git") {
        audit.notice(None, "fine", "git");
    } else {
        audit.notice(None, "problem", "git not installed");
    }
    if setup && mode == Mode::Dry {
        audit.notice(None, "info", "dry run finished");
    }
    Ok(audit)
}

#[derive(Clone, Copy)]
pub(crate) enum Operation {
    Setup,
    Preview,
    SyncGlobal,
}

pub(crate) fn apply(
    explicit: Option<&str>,
    words: &[&str],
    config: &Config,
    style: &Style,
    interactive: bool,
    operation: Operation,
) -> Result<()> {
    let mut args = Arguments::parse(words)?;
    args.dry |= matches!(operation, Operation::Preview);
    execute(explicit, &args, config, style, interactive, operation)
}

fn execute(
    explicit: Option<&str>,
    args: &Arguments<'_>,
    config: &Config,
    style: &Style,
    interactive: bool,
    operation: Operation,
) -> Result<()> {
    let command = if matches!(operation, Operation::SyncGlobal) {
        "sync global"
    } else {
        "setup"
    };
    let start_log = || {
        if matches!(operation, Operation::Preview) {
            RunLog::disabled()
        } else {
            RunLog::start(config)
        }
    };
    let started = std::time::Instant::now();
    let linked = !args.inputs.is_empty() && !args.dry;
    let archive = if args.inputs.is_empty() {
        match archive::select(explicit) {
            Ok(dir) => dir,
            Err(error) => {
                let mode = if args.dry { Mode::Dry } else { Mode::Apply };
                let mut log = start_log();
                crate::report::header(
                    &mut log,
                    command,
                    if args.dry { "local preview" } else { "" },
                    None,
                    None,
                    config,
                    style,
                    args.verbose,
                );
                let mut audit = unavailable(&error.message, config, style, true, mode)?;
                crate::report::audit(&audit, style, &mut log, args.verbose);
                audit.notice(None, "problem", error.message);
                crate::report::summary(&[audit], style, &mut log, args.dry, args.verbose, true);
                return Err(Error::fail(""));
            }
        }
    } else {
        let Some(archive) = attach(args, style)? else {
            return Ok(());
        };
        archive
    };
    let _guard = if args.dry {
        None
    } else {
        Some(archive::lock(&archive)?)
    };
    let mut log = start_log();
    let profile = ComputerProfile::load(&archive, config, style)?;
    let changes = save_preferences(&archive, &profile, args, config, style)?;
    if !args.dry {
        let mut memory = MemoryReport::default();
        archive_sync::receive(
            &archive,
            config,
            &mut log,
            &mut memory,
            &crate::activity::Activity::new(config, style, false),
            &crate::project_progress::Cancellation::new()?,
        )?;
        memory.finish(&mut log);
    }
    crate::removed_links::report(&archive, !args.dry, false)?;
    let mode = if args.dry { Mode::Dry } else { Mode::Apply };
    crate::report::header(
        &mut log,
        command,
        if args.dry {
            "--dry-run local preview"
        } else {
            ""
        },
        Some(&archive),
        Some(&profile),
        config,
        style,
        args.verbose,
    );
    let mut profile = ComputerProfile::load(&archive, config, style)?;
    if args.dry {
        if args.agents.is_some() || args.memory.is_some() {
            profile.agents = selected_agents(&profile, args);
        }
        if let Some(request) = args.integrations {
            profile.integrations = crate::integrations::Selection::requested(request);
        }
    }
    let verbose = crate::report::verbose(config, args.verbose);
    let width = crate::report::width(config);
    let mut selection = Audit {
        name: "agent selection".into(),
        directory: archive.clone(),
        mode,
        review: None,
        items: changes,
        repos: Vec::new(),
        memory: Vec::new(),
    };
    if args.agents.is_some() || args.memory.is_some() {
        if args.dry {
            selection.notice(
                None,
                "planned",
                "would save the selection for this computer",
            );
        } else {
            selection.notice(None, "done", "selection saved for this computer");
        }
    }
    if let Some(request) = args.integrations {
        if args.dry {
            selection.notice(
                None,
                "planned",
                format!("would save the integration selection for this computer: {request}"),
            );
        } else {
            selection.notice(
                None,
                "done",
                format!("selection saved for this computer: {request}"),
            );
        }
    }
    if !selection.items.is_empty() {
        crate::report::block(
            &selection.name,
            "this computer",
            &selection.items,
            style,
            width,
            verbose,
            true,
        );
        crate::report::log_audit(&selection, &mut log);
    }
    crate::report::section("THIS COMPUTER", style, width);

    let archive_info = crate::check::archive_state(&archive, config, false, true)?;
    crate::report::log_audit(&archive_info, &mut log);
    let mut inspection = inspect(&archive, config, &profile, mode, interactive, &|_| {})?;

    if project_destinations::agent(&profile.agents, "claude") {
        let start = inspection.audit.items.len();
        let setting = config.get("session_start");
        session::inspect(
            &mut inspection.audit,
            &archive,
            args.session.unwrap_or(&setting),
        )?;
        if let Some(value) = args.session {
            if args.dry {
                inspection.audit.notice(
                    None,
                    "planned",
                    format!("would set session_start = {value}"),
                );
            } else {
                let settings = config::directory("ENGRAMMA_CLAUDE_HOME", ".claude");
                if matches!(value, "check" | "update") {
                    fs::create_dir_all(&settings)?;
                }
                let message = Config::save_session(value, style)?;
                inspection.audit.notice(None, "done", message);
                let actual = Config::load()?.get("session_start");
                if actual != value {
                    inspection.audit.notice(
                        None,
                        "warning",
                        format!("This shell overrides session_start with {actual}"),
                    );
                }
                if settings.is_dir() && session::change(&actual)? && actual != "manual" {
                    let action = if actual == "off" { "removed" } else { "added" };
                    inspection.audit.notice(
                        None,
                        "done",
                        format!(
                            "{action} the session-start hook in {} (session_start = {actual})",
                            config::short(&settings.join("settings.json"))
                        ),
                    );
                }
            }
        }
        inspection.audit.mark_area(start, "claude code");
        for item in &mut inspection.audit.items[start..] {
            item.section = Some("session start");
        }
    }
    inspection.display(&archive_info, style, width, verbose, true);
    let audit = inspection.audit;
    crate::report::log_audit(&audit, &mut log);
    let audits = [selection, archive_info, audit];
    let failed = audits
        .iter()
        .flat_map(|audit| &audit.items)
        .any(|item| item.status == "problem");
    if mode == Mode::Apply
        && args.session.is_none()
        && project_destinations::agent(&profile.agents, "claude")
    {
        session::apply(&config.get("session_start"), style)?;
    }
    if failed && linked {
        eprintln!("archive linked, configuration to complete. Try again with: eng setup");
    }
    crate::report::summary_details(&audits, style, verbose, width, &mut log);
    crate::report::summary_outcome(
        &audits,
        style,
        &mut log,
        args.dry,
        failed,
        Some(started.elapsed()),
        verbose,
        width,
    );
    if failed { Err(Error::fail("")) } else { Ok(()) }
}

pub(crate) struct Inspection {
    pub(crate) audit: Audit,
    claude: bool,
    claude_memory: bool,
    codex: bool,
    copilot: bool,
}

impl Inspection {
    pub(crate) fn display(
        &self,
        archive: &Audit,
        style: &Style,
        width: usize,
        verbose: bool,
        expanded: bool,
    ) {
        let by_area = |area| {
            self.audit
                .items
                .iter()
                .filter(|item| {
                    item.area == area
                        && item.section != Some(crate::workstation_tools::OTHER_COMMANDS)
                })
                .cloned()
                .collect::<Vec<_>>()
        };
        let display = |area: &str, detail: &str, notices: &[crate::workspace_checks::Notice]| {
            crate::report::block_heading(area, detail, notices, style, width, verbose, false);
            let mut section = None;
            for item in notices {
                let session = area == "claude code"
                    && item.status == "info"
                    && item.message.contains("session");
                let visible = expanded && matches!(item.status, "done" | "planned" | "warning");
                if !verbose && !session && !visible && !item.missing_upstream() {
                    continue;
                }
                let group = item.section.or(if session {
                    Some("session start")
                } else if area == "configuration" {
                    Some("global files")
                } else {
                    None
                });
                if group != section {
                    if let Some(title) = group {
                        println!("   {}", style.dim(title));
                    }
                    section = group;
                }
                crate::report::status_line(
                    "     ",
                    &item.message,
                    item.status,
                    style,
                    width,
                    verbose,
                );
            }
        };
        let mut archive_items = archive.items.clone();
        archive_items.extend(by_area(Some("engramma")));
        display(
            "engramma",
            &config::short(&archive.directory),
            &archive_items,
        );
        let tools = by_area(Some("tools"));
        let configuration = by_area(None);
        display("tools", "mise · global/requires.txt", &tools);
        display("configuration", "global/ · skills/", &configuration);
        crate::report::section("AGENTS", style, width);
        let mut found = false;
        for (area, enabled, detail) in [
            (
                "claude code",
                self.claude,
                if self.claude_memory {
                    "memory: on"
                } else {
                    "memory: off"
                },
            ),
            ("codex", self.codex, "~/.codex · ~/.agents"),
            ("copilot", self.copilot, "~/.copilot · memory on GitHub"),
        ] {
            let notices = by_area(Some(area));
            if enabled || !notices.is_empty() {
                found = true;
                display(area, detail, &notices);
            }
        }
        if !found {
            let choice = crate::workspace_checks::Notice::new(
                None,
                "info",
                "Choose with eng setup --agents claude,codex,copilot",
            );
            crate::report::block(
                "agents",
                "none selected",
                &[choice],
                style,
                width,
                verbose,
                true,
            );
        }
    }
}

pub(crate) fn inspect(
    archive: &Path,
    config: &Config,
    profile: &ComputerProfile,
    mode: Mode,
    interactive: bool,
    activity: &dyn Fn(&str),
) -> Result<Inspection> {
    let mut audit = Audit {
        mode,
        review: None,
        name: "configuration".into(),
        directory: archive.to_owned(),
        items: Vec::new(),
        repos: Vec::new(),
        memory: Vec::new(),
    };
    let commands_start = audit.items.len();
    activity("Engramma commands and completions");
    command_links(&mut audit, archive, Some(profile))?;
    workstation_checks::commands(&mut audit, config)?;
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
    audit.mark_area(commands_start, "engramma");
    activity("mise and global program requirements");
    let tools_start = audit.items.len();
    let mise = crate::workstation_tools::ensure_mise(&mut audit, interactive)?;
    let global = archive.join("global");
    let entries = storage::read_optional(&global.join("requires.txt"))?;
    crate::workstation_tools::report(
        &mut audit,
        &entries,
        mise.as_ref(),
        profile.agents.selected.is_some(),
        interactive,
    )?;
    if let Some(tool) = &mise {
        audit.notice(
            None,
            "fine",
            format!("mise {}", config::short(tool.executable())),
        );
    }
    activity("Shell configuration and global links");
    workstation_checks::shell(&mut audit, mise.as_ref(), &entries)?;
    audit.mark_area(tools_start, "tools");
    global_links(&mut audit, archive, profile, interactive)?;
    let merge_mode = if mode == Mode::Apply {
        MergeMode::Run
    } else {
        MergeMode::Dry
    };
    let mut merge_ok = true;
    for outcome in global_settings::reconcile(archive, profile, merge_mode, true, interactive)? {
        let source = outcome.source;
        match outcome.events {
            Err(error) => {
                merge_ok = false;
                audit.notice(
                    None,
                    "problem",
                    format!(
                        "{source}: settings merge failed ({}). Try again with eng setup",
                        error.message
                    ),
                );
            }
            Ok(events) => {
                for event in events {
                    if event.path.is_empty() && event.detail.starts_with("symlink → copy") {
                        audit.notice(
                            None,
                            if mode == Mode::Apply {
                                "done"
                            } else if mode == Mode::Dry {
                                "planned"
                            } else {
                                "problem"
                            },
                            if mode == Mode::Check {
                            format!("{source} is still a symlink: Claude Code rewrites it and breaks it (eng setup switches to the 3-way merge)")
                        } else { format!("{source}: {}", event.detail) },
                        );
                        continue;
                    }
                    merge_ok &=
                        !matches!(event.kind, Kind::Conflict | Kind::Invalid | Kind::Blocked);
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
                            format!("{source} {}: conflict, changed on both sides", event.path),
                        ),
                        Kind::Invalid | Kind::Blocked => {
                            ("problem", format!("{source}: {}", event.detail))
                        }
                    };
                    audit.notice(None, status, message);
                    if event.kind == Kind::Conflict {
                        audit.suggest(format!("eng setup in an interactive terminal: resolve the conflicts in {source}"));
                    }
                }
            }
        }
    }
    workstation_checks::claude_settings(&mut audit, archive, profile, merge_ok)?;

    crate::workstation_agents::run(&mut audit, archive, profile, interactive, activity)?;
    Ok(Inspection {
        audit,
        claude: project_destinations::agent(&profile.agents, "claude"),
        claude_memory: profile.agents.claude_memory,
        codex: profile.agents.selected.is_none()
            || project_destinations::agent(&profile.agents, "codex")
            || crate::agents::implicit_codex(archive, &profile.agents)?,
        copilot: project_destinations::agent(&profile.agents, "copilot"),
    })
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

fn command_links(
    audit: &mut Audit,
    archive: &Path,
    profile: Option<&ComputerProfile>,
) -> Result<()> {
    let executable = std::env::current_exe()?;
    let bin = config::home().join(".local/bin");
    let mut elsewhere = Vec::new();
    for name in ["engramma", "eng"] {
        let link = bin.join(name);
        let label = format!("{name} command");
        if let Ok(old) = fs::read_link(&link)
            && old != executable
        {
            if link.exists() {
                elsewhere.push((link, old, executable.clone()));
            } else {
                let previous = config::short(&old);
                match audit.mode {
                    Mode::Check => audit.notice(
                        None,
                        "problem",
                        format!("{label}: points to {previous}, which no longer exists"),
                    ),
                    Mode::Dry => audit.notice(
                        None,
                        "planned",
                        format!(
                            "{label}: {previous} no longer exists, would point to {}",
                            config::short(&executable)
                        ),
                    ),
                    Mode::Apply => {
                        if crate::link_install::relink_broken(&executable, &link, &old).is_ok() {
                            audit.notice(
                                None,
                                "done",
                                format!(
                                    "{label}: {previous} no longer exists, now points to {}",
                                    config::short(&executable)
                                ),
                            );
                        } else {
                            audit.notice(
                                None,
                                "problem",
                                format!(
                                    "{label}: cannot point it to {}",
                                    config::short(&executable)
                                ),
                            );
                        }
                    }
                }
            }
        } else {
            audit.link(archive, &executable, &link, None, &label, false);
        }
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
            let source = program.join("completions").join(source);
            let destination = data.join(target);
            if let Ok(old) = fs::read_link(&destination)
                && old != source
                && !destination.exists()
            {
                let message = format!(
                    "{target}: points to {}, which no longer exists",
                    config::short(&old)
                );
                match audit.mode {
                    Mode::Check => audit.notice(None, "problem", message),
                    Mode::Dry => audit.notice(
                        None,
                        "planned",
                        format!("{message}; would point to {}", config::short(&source)),
                    ),
                    Mode::Apply => {
                        match crate::link_install::relink_broken(&source, &destination, &old) {
                            Ok(()) => audit.notice(
                                None,
                                "done",
                                format!("{target}: now points to {}", config::short(&source)),
                            ),
                            Err(error) => audit.notice(
                                None,
                                "problem",
                                format!("{target}: cannot replace the broken link ({error})"),
                            ),
                        }
                    }
                }
                continue;
            }
            if let Ok(old) = fs::read_link(&destination)
                && old != source
            {
                elsewhere.push((destination, old, source));
                continue;
            }
            let label = format!(
                "completion {}",
                destination
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            );
            if let Some(profile) = profile {
                recorded_link(audit, archive, profile, &source, &destination, &label);
            } else {
                audit.link(archive, &source, &destination, None, &label, false);
            }
        }
    }
    if let Some((_, first, _)) = elsewhere.first() {
        let place = first.parent().and_then(Path::parent).unwrap_or(first);
        audit.notice(
            None,
            "problem",
            format!(
                "eng and engramma point to another copy of the program: {} (left untouched)",
                config::short(place)
            ),
        );
        audit.suggest(
            elsewhere
                .iter()
                .map(|(link, _, target)| {
                    format!("ln -sfn {} {}", shell_path(target), shell_path(link))
                })
                .collect::<Vec<_>>()
                .join(" && "),
        );
    }
    Ok(())
}

fn global_links(
    audit: &mut Audit,
    archive: &Path,
    profile: &ComputerProfile,
    interactive: bool,
) -> Result<()> {
    let global = archive.join("global");
    let homes = Homes::load();
    let mut skipped = BTreeSet::new();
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
        let inactive_integration = tokens
            .iter()
            .filter_map(|word| word.strip_prefix('@'))
            .find(|name| !profile.integration_active(name));
        let disabled = inactive_integration.is_some()
            || (profile.agents.selected.is_some()
                && homes
                    .agent(source, &target)
                    .is_some_and(|agent| !project_destinations::agent(&profile.agents, agent)));
        let source_path = Path::new(source);
        if !source_path
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
        {
            audit.notice(None, "problem", format!("{source}: invalid global source"));
            continue;
        }
        let file = global.join(source);
        if disabled {
            skipped.insert(file.clone());
            crate::detach::release_integration(
                audit,
                archive,
                &target,
                &file,
                source,
                inactive_integration,
            )?;
            continue;
        }
        if !file.is_file() {
            audit.notice(
                None,
                "problem",
                format!("{source}: listed in global/links.txt but missing from global/"),
            );
        } else if tokens.first() != Some(&"merge") {
            if target.is_file() && !target.is_symlink() && !crate::links::same_bytes(&target, &file)
            {
                crate::global_conflict::report(audit, &target, &file, source, interactive)?;
            } else {
                recorded_link(audit, archive, profile, &file, &target, source);
            }
        } else {
            skipped.insert(file);
        }
    }
    crate::portability::report(audit, archive, &[global, archive.join("skills")], &skipped)?;
    Ok(())
}
