mod display;
mod links;
use crate::{
    Error, Result, archive, archive_config, archive_push, archive_sync,
    cancellation::{Cancellation, SYNC_INTERRUPTED},
    config::{self, Config},
    destination,
    git::Repository,
    global_settings,
    json_merge::{Kind, Mode as MergeMode},
    log::RunLog,
    memory_report::MemoryReport,
    mise::Mise,
    profile::ComputerProfile,
    programs::Inventory,
    project_destinations, session, storage,
    style::{Style, shell_path},
    workspace_checks::{Audit, Mode, Status},
    workstation_checks,
};
use links::{command_links, global_links};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Clone, Default)]
struct Arguments<'a> {
    inputs: Vec<&'a str>,
    agents: Option<&'a str>,
    integrations: Option<&'a str>,
    session: Option<&'a str>,
    memory: Option<&'a str>,
    wizard: bool,
    yes: bool,
    dry: bool,
    verbose: bool,
    /// Archive commit of the plan the user approved. Nothing is applied from another one.
    approved: Option<&'a str>,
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
                "-y" | "--yes" => options.yes = true,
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
        if options.yes && options.dry {
            return Err(Error::usage(
                "setup",
                "--yes and --dry-run cannot be combined",
            ));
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
        remember(&archive, style)?;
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
    }
    Ok(Some(archive))
}

fn remember(archive: &Path, style: &Style) -> Result<()> {
    archive_config::remember(archive, style).map_err(|_| {
        Error::fail(format!(
            "archive available in {}, path not saved. To link it: eng setup {}",
            config::short(archive),
            shell_path(archive)
        ))
    })?;
    println!(
        " ✓ path saved in {}",
        config::short(&archive_config::path())
    );
    Ok(())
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
        let entries = storage::read_optional(&archive.join("shared/integrations.txt"))?;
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
                config::short(&archive.join("shared/integrations.txt"))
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
    unattended: bool,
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
    // Setup is guided when someone can answer. Options, --yes and --dry-run go
    // straight to the plan. --wizard stays valid for the installer.
    let direct = requested || args.yes || args.dry || explicit.is_some();
    if args.wizard || (interactive && !direct) {
        return crate::wizard::run(explicit, config, style, plain, args.dry, args.wizard);
    }
    if !args.dry && !args.yes && !unattended {
        return confirm(
            explicit,
            args,
            config,
            style,
            interactive,
            Operation::Setup,
            "Apply the setup?",
        );
    }
    execute(
        explicit,
        &args,
        config,
        style,
        interactive && !args.yes,
        Operation::Setup,
        &mut Vec::new(),
    )
    .map(|_| ())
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
        scope: crate::workspace_checks::AuditScope::Computer,
        mode,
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
        audit.notice(None, Status::Problem, "mise not installed");
    }
    if crate::agents::installed("git") {
        audit.notice(None, Status::Fine, "git");
    } else {
        audit.notice(None, Status::Problem, "git not installed");
    }
    if setup && mode == Mode::Dry {
        audit.notice(None, Status::Info, "dry run finished");
    }
    Ok(audit)
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Outcome {
    Finished,
    /// The archive is no longer the one of the approved plan. Nothing was applied.
    Changed,
}

#[derive(Clone, Copy)]
pub(crate) enum Operation {
    Setup,
    Preview,
    SyncGlobal,
    SyncTools,
}

pub(crate) fn apply(
    explicit: Option<&str>,
    words: &[&str],
    approved: Option<&str>,
    config: &Config,
    style: &Style,
    interactive: bool,
    operation: Operation,
) -> Result<Outcome> {
    let mut args = Arguments::parse(words)?;
    args.dry |= matches!(operation, Operation::Preview);
    args.approved = approved;
    execute(
        explicit,
        &args,
        config,
        style,
        interactive,
        operation,
        &mut Vec::new(),
    )
}

pub(crate) const NEW_PLAN: &str = "The archive changed after the plan. This is the new plan.";

/// Commit of an archive, empty before the first one.
pub(crate) fn archive_commit(archive: &Path) -> Result<String> {
    let commit = Repository::new(archive).probe(&["rev-parse", "HEAD"])?;
    Ok(String::from_utf8_lossy(&commit.unwrap_or_default())
        .trim_end()
        .to_owned())
}

/// Archive commit a plan is based on. An archive still to clone has none.
fn planned_commit(explicit: Option<&str>, args: &Arguments<'_>) -> Result<Option<String>> {
    let source = match args.inputs.first() {
        Some(source) if Path::new(source).is_dir() => Some(*source),
        Some(_) => return Ok(None),
        None => explicit,
    };
    match archive::select(source) {
        Ok(archive) => archive_commit(&archive).map(Some),
        Err(_) => Ok(Some(String::new())),
    }
}

/// Shows the plan in a terminal, asks and applies it. Asks again when receiving
/// the archive changes the plan.
fn confirm(
    explicit: Option<&str>,
    mut args: Arguments<'_>,
    config: &Config,
    style: &Style,
    interactive: bool,
    operation: Operation,
    question: &str,
) -> Result<()> {
    let run = |args: &Arguments<'_>| {
        execute(
            explicit,
            args,
            config,
            style,
            interactive,
            operation,
            &mut Vec::new(),
        )
    };
    loop {
        let commit = planned_commit(explicit, &args)?;
        let mut planned = false;
        // With nothing to install, the sync only receives the archive. Outside a
        // terminal the plan is always the whole answer.
        if !interactive
            || !matches!(operation, Operation::SyncTools)
            || programs_missing(explicit, config)?
        {
            args.dry = true;
            crate::terminal_prompt::planned(run(&args).map(|_| ()))?;
            if !crate::terminal_prompt::approved(question)? {
                return Ok(());
            }
            planned = true;
        }
        args.dry = false;
        let approved = Arguments {
            approved: commit.as_deref(),
            ..args.clone()
        };
        if run(&approved)? == Outcome::Finished {
            return Ok(());
        }
        if planned {
            println!("\n {NEW_PLAN}");
        }
    }
}

fn programs_missing(explicit: Option<&str>, config: &Config) -> Result<bool> {
    let archive = archive::select(explicit)?;
    let lists = crate::programs::everything(&archive, config)?;
    let inventory = Inventory::new(&archive, lists, Mode::Dry, false);
    Ok(!inventory.missing().is_empty())
}

pub(crate) fn confirm_sync(
    explicit: Option<&str>,
    operation: Operation,
    words: &[&str],
    config: &Config,
    style: &Style,
    interactive: bool,
) -> Result<()> {
    confirm(
        explicit,
        Arguments::parse(words)?,
        config,
        style,
        interactive,
        operation,
        if matches!(operation, Operation::SyncTools) {
            "Install these programs?"
        } else {
            "Apply sync to this computer?"
        },
    )
}

/// Findings on the files linked from the shared configuration.
pub(crate) fn linked_files(archive: &Path, profile: &ComputerProfile) -> Result<Audit> {
    let mut audit = Audit {
        scope: crate::workspace_checks::AuditScope::Computer,
        mode: Mode::Check,
        name: "configuration".into(),
        directory: archive.to_owned(),
        items: Vec::new(),
        repos: Vec::new(),
        memory: Vec::new(),
    };
    global_links(&mut audit, archive, profile, false)?;
    Ok(audit)
}

/// Plans or applies the shared configuration without printing. Used by the app
/// and by the JSON output, which present the findings themselves.
pub(crate) fn sync_silently(
    explicit: Option<&str>,
    operation: Operation,
    dry: bool,
    verbose: bool,
    approved: Option<&str>,
    config: &Config,
    style: &Style,
) -> Result<(Vec<Audit>, Result<Outcome>)> {
    let args = Arguments {
        dry,
        verbose,
        approved,
        ..Arguments::default()
    };
    let mut audits = Vec::new();
    let outcome = {
        // The app and JSON render the collected audits themselves.
        let _silence = crate::output::Silence::everything()?;
        execute(
            explicit,
            &args,
            config,
            style,
            false,
            operation,
            &mut audits,
        )
    };
    Ok((audits, outcome))
}

/// Shows the plan for this computer, asks, applies it and shows the result.
pub(crate) fn app(explicit: Option<&str>, config: &Config, style: &Style) -> Result<bool> {
    let _scope = crate::picker::scope("This computer", None, None);
    let open =
        |title| crate::picker::ScanBrowser::open(title, "Shared configuration".into(), style, true);
    let mut updated = false;
    loop {
        let browser = open("Sync preview")?;
        crate::picker::phase("Comparing the configuration");
        let commit = planned_commit(explicit, &Arguments::default())?;
        let (audits, outcome) = sync_silently(
            explicit,
            Operation::SyncGlobal,
            true,
            false,
            None,
            config,
            style,
        )?;
        crate::terminal_prompt::planned(outcome.map(|_| ()))?;
        let mut plan = crate::report::computer_report(&audits, true, style);
        if updated {
            plan.summary = (
                Style::warn,
                format!(
                    "{} The archive changed. This is the new plan · {}",
                    style.warning_icon(),
                    plan.summary.1
                ),
            );
        }
        if browser.findings(&plan, &mut 0, style)? != Some(true) {
            return Ok(false);
        }
        let browser = open("Sync results")?;
        crate::picker::phase("Applying the configuration");
        let (audits, outcome) = sync_silently(
            explicit,
            Operation::SyncGlobal,
            false,
            false,
            commit.as_deref(),
            config,
            style,
        )?;
        if matches!(outcome, Ok(Outcome::Changed)) {
            updated = true;
            continue;
        }
        // Ctrl+C stops the sync, not the app.
        let interrupted = matches!(&outcome, Err(error) if error.code == 130);
        if !interrupted {
            crate::terminal_prompt::planned(outcome.map(|_| ()))?;
        }
        let mut result = crate::report::computer_report(&audits, false, style);
        result.findings.extend(crate::log::latest_finding(style));
        if interrupted {
            result.summary = (Style::warn, SYNC_INTERRUPTED.into());
            drop(browser);
            crate::picker::findings::open(&result, &mut 0, style)?;
        } else {
            browser.findings(&result, &mut 0, style)?;
        }
        return Ok(true);
    }
}

fn execute(
    explicit: Option<&str>,
    args: &Arguments<'_>,
    config: &Config,
    style: &Style,
    interactive: bool,
    operation: Operation,
    collected: &mut Vec<Audit>,
) -> Result<Outcome> {
    let command = match operation {
        Operation::SyncGlobal => "sync shared",
        Operation::SyncTools => "sync tools",
        Operation::Setup | Operation::Preview => "setup",
    };
    // The plan of a clone cannot list its programs, so they wait for a sync.
    let cloned = args
        .inputs
        .first()
        .is_some_and(|source| !Path::new(source).is_dir());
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
                audit.notice(None, Status::Problem, error.message);
                crate::report::summary(
                    std::slice::from_ref(&audit),
                    style,
                    &mut log,
                    args.dry,
                    args.verbose,
                    true,
                );
                collected.push(audit);
                return Err(Error::fail(""));
            }
        }
    } else {
        let Some(archive) = attach(args, style)? else {
            return Ok(Outcome::Finished);
        };
        archive
    };
    let guard = if args.dry {
        None
    } else {
        Some(archive::lock(&archive)?)
    };
    let mut log = start_log();
    // One registration for the whole run, so a signal also reaches the last step.
    let cancel = if args.dry {
        None
    } else {
        Some(Cancellation::new()?)
    };
    match operation {
        Operation::SyncGlobal => log.record_scope(&["shared"]),
        Operation::SyncTools => log.record_scope(&["tools"]),
        Operation::Setup | Operation::Preview => {}
    }
    if let Some(cancel) = &cancel {
        let mut memory = MemoryReport::default();
        let received = archive_sync::receive(
            &archive,
            config,
            &mut log,
            &mut memory,
            &crate::activity::Activity::new(config, style, false),
            cancel,
            false,
        );
        if received.is_err() {
            interrupted(Some(cancel), command, &mut log)?;
        }
        received?;
        memory.finish(&mut log);
        if let Some(approved) = args.approved
            && archive_commit(&archive)? != approved
        {
            log.line(&format!("Engramma · {command}"));
            log.line("Run outcome · Review required");
            log.line("Run summary · The archive changed after the plan. Nothing was applied.");
            return Ok(Outcome::Changed);
        }
        // attach has already linked a clone.
        if args
            .inputs
            .first()
            .is_some_and(|source| Path::new(source).is_dir())
        {
            remember(&archive, style)?;
        }
    }
    let profile = ComputerProfile::load(&archive, config, style)?;
    if matches!(operation, Operation::SyncTools) {
        drop(guard);
        return tools(
            &archive,
            args,
            &profile,
            config,
            style,
            cancel.as_ref(),
            log,
            started,
            collected,
        );
    }
    let changes = save_preferences(&archive, &profile, args, config, style)?;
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
        scope: crate::workspace_checks::AuditScope::Computer,
        name: "agent selection".into(),
        directory: archive.clone(),
        mode,
        items: changes,
        repos: Vec::new(),
        memory: Vec::new(),
    };
    if args.agents.is_some() || args.memory.is_some() {
        if args.dry {
            selection.notice(
                None,
                Status::Planned,
                "would save the selection for this computer",
            );
        } else {
            selection.notice(None, Status::Done, "selection saved for this computer");
        }
    }
    if let Some(request) = args.integrations {
        if args.dry {
            selection.notice(
                None,
                Status::Planned,
                format!("would save the integration selection for this computer: {request}"),
            );
        } else {
            selection.notice(
                None,
                Status::Done,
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

    let archive_info = crate::check::archive_state(&archive, config, None, true)?;
    crate::report::log_audit(&archive_info, &mut log);
    let mut inspection = inspect(&archive, config, &profile, mode, interactive, &|_| {})?;

    let stopped = || cancel.as_ref().is_some_and(Cancellation::stopped);
    if !stopped() && project_destinations::agent(&profile.agents, "claude") {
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
                    Status::Planned,
                    format!("would set session_start = {value}"),
                );
            } else {
                let settings = config::directory("ENGRAMMA_CLAUDE_HOME", ".claude");
                if matches!(value, "check" | "update") {
                    fs::create_dir_all(&settings)?;
                }
                let message = Config::save_session(value, style)?;
                inspection.audit.notice(None, Status::Done, message);
                let actual = Config::load()?.get("session_start");
                if actual != value {
                    inspection.audit.notice(
                        None,
                        Status::Warning,
                        format!("This shell overrides session_start with {actual}"),
                    );
                }
                if settings.is_dir() && session::change(&actual)? && actual != "manual" {
                    let action = if actual == "off" { "removed" } else { "added" };
                    inspection.audit.notice(
                        None,
                        Status::Done,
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
    // Downloads can take long and need nothing else from the archive.
    drop(guard);
    let lists = vec![crate::programs::List::shared(&archive)];
    let mode = if cloned { Mode::Check } else { mode };
    let mut programs = Inventory::new(&archive, lists, mode, true);
    if cloned {
        programs.postpone();
    } else if let Some(cancel) = &cancel {
        install(&mut programs, cancel, config, style);
    }
    inspection.display(&archive_info, style, width, verbose, true);
    programs.print(style, width, verbose);
    let audit = inspection.audit;
    crate::report::log_audit(&audit, &mut log);
    programs.log(&mut log);
    let audits = [selection, archive_info, audit, programs.audit];
    let failed = audits
        .iter()
        .flat_map(|audit| &audit.items)
        .any(|item| item.status == Status::Problem);
    if !args.dry
        && !stopped()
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
    collected.extend(audits);
    interrupted(cancel.as_ref(), command, &mut log)?;
    if failed {
        Err(Error::fail(""))
    } else {
        Ok(Outcome::Finished)
    }
}

fn install(programs: &mut Inventory, cancel: &Cancellation, config: &Config, style: &Style) {
    crate::activity::Activity::new(config, style, crate::picker::in_app()).during(
        "programs",
        |detail| {
            programs.install(cancel, &|names| {
                detail(&format!("Installing {names}"));
                crate::picker::phase(format!("Programs · {names}"));
            });
        },
    );
}

/// Reports a signal after the results of what was already done.
fn interrupted(cancel: Option<&Cancellation>, command: &str, log: &mut RunLog) -> Result<()> {
    let Some(Err(error)) = cancel.map(Cancellation::check) else {
        return Ok(());
    };
    eprintln!("{SYNC_INTERRUPTED}");
    log.line(SYNC_INTERRUPTED);
    log.line(&format!("Engramma · {command} · result {}", error.code));
    Err(error)
}

#[allow(clippy::too_many_arguments)]
fn tools(
    archive: &Path,
    args: &Arguments<'_>,
    profile: &ComputerProfile,
    config: &Config,
    style: &Style,
    cancel: Option<&Cancellation>,
    mut log: RunLog,
    started: std::time::Instant,
    collected: &mut Vec<Audit>,
) -> Result<Outcome> {
    let verbose = crate::report::verbose(config, args.verbose);
    let width = crate::report::width(config);
    crate::report::header(
        &mut log,
        "sync tools",
        if args.dry {
            "--dry-run local preview"
        } else {
            ""
        },
        Some(archive),
        Some(profile),
        config,
        style,
        args.verbose,
    );
    let mode = if args.dry { Mode::Dry } else { Mode::Apply };
    let lists = crate::programs::everything(archive, config)?;
    let mut programs = Inventory::new(archive, lists, mode, false);
    if let Some(cancel) = cancel {
        install(&mut programs, cancel, config, style);
    }
    programs.print(style, width, verbose);
    programs.log(&mut log);
    let failed = programs.failed();
    let audits = [programs.audit];
    if audits[0]
        .items
        .iter()
        .all(|item| item.status == Status::Fine)
    {
        println!(" {} Every program is installed", style.ok(style.ok_icon()));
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
    collected.extend(audits);
    interrupted(cancel, "sync tools", &mut log)?;
    if failed {
        Err(Error::fail(""))
    } else {
        Ok(Outcome::Finished)
    }
}

pub(crate) struct Inspection {
    pub(crate) audit: Audit,
    claude: bool,
    claude_memory: bool,
    codex: bool,
    copilot: bool,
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
        scope: crate::workspace_checks::AuditScope::Computer,
        mode,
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
                Status::Done,
                format!(
                    "settings file with every key commented: {} (eng config edit)",
                    config::short(&settings)
                ),
            ),
            Err(_) => audit.notice(
                None,
                Status::Problem,
                format!(
                    "cannot write the settings file {}",
                    config::short(&settings)
                ),
            ),
        }
    }
    audit.mark_area(commands_start, "engramma");
    activity("mise and shared program requirements");
    let tools_start = audit.items.len();
    let mise = crate::workstation_tools::mise(&mut audit);
    let shared_dir = archive.join("shared");
    let entries = storage::read_optional(&shared_dir.join("requires.txt"))?;
    crate::workstation_tools::report(
        &mut audit,
        &entries,
        mise.as_ref(),
        profile.agents.selected.is_some(),
    )?;
    if let Some(tool) = &mise {
        audit.notice(
            None,
            Status::Fine,
            format!("mise {}", config::short(tool.executable())),
        );
    }
    activity("Shell configuration and shared links");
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
                    Status::Problem,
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
                                Status::Done
                            } else if mode == Mode::Dry {
                                Status::Planned
                            } else {
                                Status::Problem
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
                                Status::Done
                            } else if mode == Mode::Dry {
                                Status::Planned
                            } else {
                                Status::Problem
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
                                Status::Done
                            } else if mode == Mode::Dry {
                                Status::Planned
                            } else {
                                Status::Problem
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
                            Status::Problem,
                            format!("{source} {}: conflict, changed on both sides", event.path),
                        ),
                        Kind::Invalid | Kind::Blocked => {
                            (Status::Problem, format!("{source}: {}", event.detail))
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
