use crate::{
    Error, Result, archive,
    archive_overview::Overview,
    archive_push,
    config::{self, Config},
    git::Repository,
    hooks,
    log::RunLog,
    memory_report::{MemoryReport, Transfer},
    profile::ComputerProfile,
    style::Style,
};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, IsTerminal},
    os::unix::fs::MetadataExt,
    path::Path,
    time::Duration,
};

struct Arguments<'a> {
    /// A workspace or `shared`. None covers every part of the archive.
    area: Option<&'a str>,
    message: Option<&'a str>,
    require_push: bool,
    /// Commits on this computer and stops there.
    commit_only: bool,
}

fn arguments<'a>(input: &[&'a str]) -> Result<Arguments<'a>> {
    let mut require_push = false;
    let mut commit_only = false;
    let mut positionals = Vec::new();
    for &arg in input {
        match arg {
            "--require-push" => require_push = true,
            "--no-push" => commit_only = true,
            "--" => return Err(Error::usage("save", "Unexpected --")),
            flag if flag.starts_with('-') => {
                return Err(Error::usage(
                    "save",
                    format!("eng save does not accept options: {flag}"),
                ));
            }
            _ => positionals.push(arg),
        }
    }
    if require_push && commit_only {
        return Err(Error::usage(
            "save",
            "--require-push and --no-push cannot be combined",
        ));
    }
    if positionals.len() > 2 {
        return Err(Error::usage(
            "save",
            "Invalid number of arguments for eng save",
        ));
    }
    if positionals.first().is_some_and(|area| area.is_empty()) {
        return Err(Error::usage(
            "save",
            "The name of the workspace is empty. Leave it out to save everything",
        ));
    }
    Ok(Arguments {
        area: positionals.first().copied(),
        message: positionals
            .get(1)
            .copied()
            .filter(|message| !message.is_empty()),
        require_push,
        commit_only,
    })
}

fn failure(style: &Style, message: &str) -> Error {
    Error::fail(format!(" {} {message}", style.error("✗")))
}

pub(crate) fn stale_index_lock(dir: &Path) -> Option<fs::Metadata> {
    let lock = dir.join(".git/index.lock");
    let Ok(meta) = lock.symlink_metadata() else {
        return None;
    };
    if !meta.is_file()
        || meta
            .modified()
            .ok()
            .and_then(|time| time.elapsed().ok())
            .is_none_or(|age| age < Duration::from_secs(120))
    {
        return None;
    }
    let Ok(processes) = fs::read_dir("/proc") else {
        return None;
    };
    for process in processes.flatten() {
        if !process
            .file_name()
            .to_string_lossy()
            .bytes()
            .all(|b| b.is_ascii_digit())
        {
            continue;
        }
        if fs::read(process.path().join("comm")).is_ok_and(|comm| comm == b"git\n")
            && fs::read_link(process.path().join("cwd")).is_ok_and(|cwd| cwd.starts_with(dir))
        {
            return None;
        }
    }
    Some(meta)
}

pub(crate) fn remove_stale_index_lock(dir: &Path) -> bool {
    let lock = dir.join(".git/index.lock");
    let Some(meta) = stale_index_lock(dir) else {
        return false;
    };
    lock.symlink_metadata().is_ok_and(|current| {
        current.dev() == meta.dev()
            && current.ino() == meta.ino()
            && current.modified().ok() == meta.modified().ok()
    }) && fs::remove_file(lock).is_ok()
}

/// What a save would commit and send, without changing the archive.
fn preview(
    explicit: Option<&str>,
    words: &[&str],
    config: &Config,
    style: &Style,
    json: bool,
) -> Result<()> {
    use crate::report::plural;
    let args = match words {
        ["--push-only"] => None,
        ["--push-only", ..] => {
            return Err(Error::usage(
                "save",
                "--dry-run does not work with --run. Use eng log <id> to read the run",
            ));
        }
        words => Some(arguments(words)?),
    };
    let dir = archive::select(explicit)?;
    if let Some(area) = args.as_ref().and_then(|args| args.area)
        && area != "shared"
    {
        crate::review::validate_workspace(&dir, "save", area)?;
    }
    if args.is_some() {
        no_merge(&Repository::new(&dir), style)?;
    }
    let profile = ComputerProfile::load(&dir, config, style)?;
    let overview = Overview::load(&dir, profile.agents.claude_memory)?;
    let files = args.as_ref().map_or_else(Vec::new, |args| {
        let areas = overview.savable();
        areas
            .filter(|(area, _)| args.area.is_none_or(|wanted| wanted == *area))
            .collect::<Vec<_>>()
    });
    let areas = files.len();
    let files = files
        .into_iter()
        .flat_map(|(_, files)| files)
        .collect::<Vec<_>>();
    let sends = args.as_ref().is_none_or(|args| !args.commit_only);
    let commits = overview
        .branch
        .as_ref()
        .filter(|_| sends)
        .map(|branch| branch.ahead + areas);
    if json {
        let files = files
            .iter()
            .map(|file| serde_json::json!({"path": file.path, "change": file.change.name()}))
            .collect::<Vec<_>>();
        return crate::output::report(
            "save-preview",
            serde_json::json!({"files": files, "to_send": commits}),
            Ok(()),
        );
    }
    println!("\n {}", style.title("Save plan"));
    if args.is_some() {
        println!(
            " 1. Save on this computer · {}",
            if files.is_empty() {
                "nothing to commit".into()
            } else {
                let commits = if areas > 1 {
                    format!(" in {}, one for each part", plural(areas, "commit"))
                } else {
                    String::new()
                };
                format!("commit {}{commits}", plural(files.len(), "file"))
            }
        );
        for file in files {
            println!(
                "   {} {}",
                file.change.tone()(style, file.change.mark()),
                crate::log::sanitize(&file.path)
            );
        }
        if args.as_ref().is_some_and(|args| args.area.is_none()) {
            left_out(&overview, style);
        }
    }
    let step = if args.is_some() { "2" } else { "1" };
    match commits {
        Some(0) => println!(" {step}. Send to {} · nothing to push", overview.host()),
        Some(count) => println!(
            " {step}. Send to {} · push {} from the entire archive branch",
            overview.host(),
            plural(count, "commit")
        ),
        None if sends => println!(" {step}. Nothing is sent: no remote configured"),
        None => println!(" {step}. Nothing is sent: the commit stays on this computer"),
    }
    if overview.diverged() && sends {
        println!(
            "   {} Both sides have new commits. The push would be refused.",
            style.warning()
        );
    }
    println!("\n Nothing changed.");
    Ok(())
}

pub(crate) fn run(
    explicit: Option<&str>,
    inputs: &[&str],
    config: &Config,
    style: &Style,
    plain: bool,
    json: bool,
) -> Result<()> {
    let is_dry = |word: &&str| matches!(*word, "-n" | "--dry-run");
    if inputs.iter().any(is_dry) {
        let words = inputs
            .iter()
            .copied()
            .filter(|word| !is_dry(word))
            .collect::<Vec<_>>();
        return preview(explicit, &words, config, style, json);
    }
    if !json {
        return save_words(explicit, inputs, config, style, plain, true);
    }
    let dir = archive::select(explicit)?;
    let git = Repository::new(&dir);
    let head = || -> Result<Option<String>> {
        Ok(git
            .probe(&["rev-parse", "HEAD"])?
            .map(|head| String::from_utf8_lossy(&head).trim().to_owned()))
    };
    let before = head()?;
    let outcome = {
        let _silence = crate::output::Silence::stdout()?;
        save_words(explicit, inputs, config, style, plain, false)
    };
    let commit = head()?.filter(|after| Some(after) != before.as_ref());
    // Without a name each part of the archive has its own commit.
    let range = before.map_or_else(|| "HEAD".into(), |before| format!("{before}..HEAD"));
    let commits = git
        .probe(&["rev-list", "--reverse", &range])?
        .unwrap_or_default();
    let commits = String::from_utf8_lossy(&commits);
    let commits = commits.lines().collect::<Vec<_>>();
    let to_send = if git.has_upstream()? {
        Some(git.commit_count("@{upstream}..HEAD")?)
    } else {
        None
    };
    crate::output::report(
        "save",
        serde_json::json!({"commit": commit, "commits": commits, "to_send": to_send}),
        outcome,
    )
}

fn save_words(
    explicit: Option<&str>,
    inputs: &[&str],
    config: &Config,
    style: &Style,
    plain: bool,
    display_failure: bool,
) -> Result<()> {
    if inputs == ["--push-only"] {
        let dir = archive::select(explicit)?;
        return retry_push(&dir, config, style, None);
    }
    if let ["--push-only", "--run", id] = inputs {
        return crate::log::retry_id(id, explicit, config, style);
    }
    let args = arguments(inputs)?;
    let dir = archive::select(explicit)?;
    let _locked = archive::lock(&dir)?;
    let profile = ComputerProfile::load(&dir, config, style)?;
    let outcome = run_in_archive(
        &dir,
        &args,
        &profile,
        config,
        style,
        plain,
        display_failure,
        None,
    );
    if !display_failure {
        return outcome;
    }
    outcome.map_err(|error| Error {
        message: String::new(),
        code: error.code,
    })
}

pub(crate) fn retry_push(
    dir: &Path,
    config: &Config,
    style: &Style,
    reviewed: Option<(&str, &crate::review::ArchiveChanges)>,
) -> Result<()> {
    let stamp = reviewed.and_then(|(_, changes)| changes.push_stamp.as_deref());
    retry(dir, config, style, reviewed, stamp)
}

pub(crate) fn retry_recorded_push(
    dir: &Path,
    config: &Config,
    style: &Style,
    stamp: &str,
) -> Result<()> {
    retry(dir, config, style, None, Some(stamp))
}

fn retry(
    dir: &Path,
    config: &Config,
    style: &Style,
    reviewed: Option<(&str, &crate::review::ArchiveChanges)>,
    expected: Option<&str>,
) -> Result<()> {
    let _locked = archive::lock(dir)?;
    if let Some((workspace, expected)) = reviewed {
        let profile = ComputerProfile::load(dir, config, style)?;
        let current = crate::review::archive_changes(dir, workspace, &profile.agents)?;
        if expected.push_stamp.is_none() || !current.same_branch(expected) {
            return Err(Error::fail(
                "The archive branch or push destination changed. Review it again before retrying.",
            ));
        }
    }
    crate::picker::phase("Sending the archive branch");
    crate::report::command_title("save --push-only", &config::short(dir), style);
    let mut log = RunLog::start(config);
    log.line("Engramma · save · retry push");
    let mut memory = MemoryReport::default();
    let outcome = archive_push::retry_push(
        dir,
        expected,
        &mut log,
        &mut memory,
        &crate::cancellation::Cancellation::new()?,
    )
    .and_then(|push| {
        if push.success && push.confirmed {
            if !crate::picker::in_app() {
                println!(" {}", style.ok("Archive push confirmed."));
            }
            Ok(())
        } else if push.success {
            Err(Error::fail(
                "Git did not confirm delivery of the archive branch.",
            ))
        } else {
            Err(Error::fail("Archive push failed. Local commits were kept."))
        }
    });
    log.line(&format!(
        "Engramma · save · result {}",
        outcome.as_ref().err().map_or(0, |error| error.code)
    ));
    memory.finish(&mut log);
    outcome
}

pub(crate) fn reviewed_workspace(
    dir: &Path,
    workspace: &str,
    changes: &crate::review::ArchiveChanges,
    config: &Config,
    style: &Style,
) -> Result<()> {
    let args = arguments(&[workspace, "--require-push"])?;
    reviewed(dir, &args, &one(workspace, changes), config, style)
}

/// Saves every reviewed part of the archive, each in its own commit.
pub(crate) fn reviewed_everything(
    dir: &Path,
    changes: &Reviewed<'_>,
    send: bool,
    config: &Config,
    style: &Style,
) -> Result<()> {
    let args = arguments(&[if send { "--require-push" } else { "--no-push" }])?;
    reviewed(dir, &args, changes, config, style)
}

/// What the user has read, by part of the archive.
pub(crate) type Reviewed<'a> = BTreeMap<&'a str, &'a crate::review::ArchiveChanges>;

fn one<'a>(area: &'a str, changes: &'a crate::review::ArchiveChanges) -> Reviewed<'a> {
    BTreeMap::from([(area, changes)])
}

/// For archives without a remote or with a diverged branch: commits the reviewed files and stops there.
pub(crate) fn reviewed_locally(
    dir: &Path,
    workspace: &str,
    changes: &crate::review::ArchiveChanges,
    config: &Config,
    style: &Style,
) -> Result<()> {
    let args = arguments(&[workspace, "--no-push"])?;
    reviewed(dir, &args, &one(workspace, changes), config, style)
}

fn reviewed(
    dir: &Path,
    args: &Arguments<'_>,
    changes: &Reviewed<'_>,
    config: &Config,
    style: &Style,
) -> Result<()> {
    let _locked = archive::lock(dir)?;
    let profile = ComputerProfile::load(dir, config, style)?;
    crate::picker::phase("Comparing the files with the review");
    let changed = || {
        Error::fail(
            "Files changed after you opened the review. Nothing was saved or sent. Check them again below.",
        )
    };
    for (area, reviewed) in changes {
        if &&crate::review::snapshot(dir, area, &profile.agents)? != reviewed {
            return Err(changed());
        }
    }
    // A part with its first change after the review was never read.
    if args.area.is_none() {
        let overview = Overview::load(dir, profile.agents.claude_memory)?;
        if overview
            .savable()
            .any(|(area, _)| !changes.contains_key(area))
        {
            return Err(changed());
        }
    }
    run_in_archive(
        dir,
        args,
        &profile,
        config,
        style,
        true,
        false,
        Some(changes),
    )
}

#[allow(clippy::too_many_arguments)]
fn run_in_archive(
    dir: &Path,
    args: &Arguments<'_>,
    profile: &ComputerProfile,
    config: &Config,
    style: &Style,
    plain: bool,
    display_failure: bool,
    reviewed: Option<&Reviewed<'_>>,
) -> Result<()> {
    let title = args
        .area
        .map_or_else(|| "save".into(), |area| format!("save {area}"));
    crate::report::command_title(&title, &config::short(dir), style);
    let mut log = RunLog::start(config);
    log.line(&format!("Engramma · {}", title.escape_debug()));
    let mut memory = MemoryReport::default();
    let courier = !plain
        && io::stdout().is_terminal()
        && config::variable("NO_COLOR").is_none()
        && config::variable("CI").is_none()
        && config::variable("TERM").is_some_and(|term| term != "dumb")
        && config.get("progress") == "live"
        && config.get("courier") == "true";
    // One for the whole save: Ctrl+C at a commit also leaves out the parts after it
    // and the push.
    let cancel = crate::cancellation::Cancellation::new()?;
    let mut outcome = save(
        dir,
        args,
        profile,
        style,
        &mut log,
        &mut memory,
        courier,
        reviewed,
        &cancel,
    );
    // A Git command ended by the signal can look like a failure or like nothing to send.
    if let Err(mut stopped) = cancel.check() {
        if let Err(error) = outcome {
            stopped.message = error.message;
        }
        outcome = Err(stopped);
    }
    log.line(&format!(
        "Engramma · save · result {}",
        outcome.as_ref().err().map_or(0, |error| error.code)
    ));
    if display_failure
        && let Err(error) = &outcome
        && !error.message.is_empty()
    {
        eprintln!("{}", error.message);
    }
    memory.finish(&mut log);
    outcome
}

#[allow(clippy::too_many_arguments)]
fn save(
    dir: &Path,
    args: &Arguments<'_>,
    profile: &ComputerProfile,
    style: &Style,
    log: &mut RunLog,
    memory: &mut MemoryReport,
    courier: bool,
    reviewed: Option<&Reviewed<'_>>,
    cancel: &crate::cancellation::Cancellation,
) -> Result<()> {
    let app = crate::picker::in_app();
    if let Some(area) = args.area
        && area != "shared"
        && (!archive::valid_workspace(area) || !dir.join("workspaces").join(area).is_dir())
    {
        let names = archive::workspaces(dir)?;
        let available = if names.is_empty() {
            "none".into()
        } else {
            names.join(" ")
        };
        return Err(Error::usage(
            "save",
            format!("Unknown workspace: '{area}' (available: {available}, or shared)"),
        ));
    }
    let git = Repository::new(dir);
    if git.probe(&["rev-parse", "--git-dir"])?.is_none() {
        return Err(failure(
            style,
            &format!("{} is not a git repo", style.file(&config::short(dir))),
        ));
    }
    if remove_stale_index_lock(dir) && !app {
        let lock = style.file(&config::short(&dir.join(".git/index.lock")));
        println!(
            " {} git lock left by an interrupted operation: removed ({lock})",
            style.ok(style.ok_icon())
        );
    }
    no_merge(&git, style)?;
    let areas = match (args.area, reviewed) {
        (Some(area), _) => vec![area.to_owned()],
        // Only what was read, also when another part changes in the meantime.
        (None, Some(reviewed)) => reviewed.keys().map(|area| (*area).to_owned()).collect(),
        (None, None) => everything(dir, profile, style, log)?,
    };
    let mut previous = None;
    let mut changed = 0;
    let mut refused = Vec::new();
    for area in &areas {
        // A part that Git or the secret check refuses does not hold the others.
        let outcome = commit(
            dir,
            area,
            args.message,
            profile,
            style,
            log,
            memory,
            reviewed.and_then(|reviewed| reviewed.get(area.as_str()).copied()),
        )?;
        cancel.check()?;
        let (files, base) = match outcome {
            Ok(saved) => saved,
            Err(reason) => {
                refused.push(reason);
                continue;
            }
        };
        changed += files;
        // The first commit starts from the oldest state.
        previous = previous.or(base);
    }
    let waiting = git.has_upstream()? && git.commit_count("@{upstream}..HEAD")? > 0;
    let sent = deliver(
        dir,
        args,
        style,
        log,
        memory,
        courier,
        changed,
        previous,
        refused.is_empty(),
        cancel,
    );
    if refused.is_empty() {
        return sent;
    }
    // One message for what was refused and for what happened to the rest.
    let refused = refused.join(". ");
    let rest = match sent {
        _ if cancel.stopped() => {
            "Interrupted before the delivery was confirmed: eng save --push-only sends the rest"
                .into()
        }
        Err(error) => error.message.trim().trim_start_matches("✗ ").to_owned(),
        Ok(()) if changed == 0 && waiting && !args.commit_only => {
            "The commits that were waiting are sent.".into()
        }
        Ok(()) if changed == 0 => String::new(),
        Ok(()) if args.commit_only || !git.has_upstream()? => {
            "The other parts are saved on this computer.".into()
        }
        Ok(()) => "The other parts are saved and sent.".into(),
    };
    Err(failure(
        style,
        format!("{refused}. {rest}").trim().trim_end_matches('.'),
    ))
}

/// Sends the commits of a save, and the earlier ones of the same branch.
#[allow(clippy::too_many_arguments)]
fn deliver(
    dir: &Path,
    args: &Arguments<'_>,
    style: &Style,
    log: &mut RunLog,
    memory: &mut MemoryReport,
    courier: bool,
    changed: usize,
    previous: Option<String>,
    complete: bool,
    cancel: &crate::cancellation::Cancellation,
) -> Result<()> {
    let app = crate::picker::in_app();
    let git = Repository::new(dir);
    if changed == 0 {
        if !app && complete {
            let place = args.area.map_or("the archive", |area| area);
            println!(" {}", style.dim(&format!("nothing to save in {place}")));
        }
        if args.commit_only {
            return Ok(());
        }
        if !args.require_push {
            if !git.has_upstream()? {
                return Ok(());
            }
            let ahead = git.commit_count("@{upstream}..HEAD")?;
            if ahead == 0 {
                return Ok(());
            }
            println!(
                " {} commit{} already saved, to push to the remote",
                ahead,
                if ahead == 1 { "" } else { "s" }
            );
        }
    }
    if args.commit_only {
        if !app {
            println!(
                "   not sent · send: {}",
                style.command("eng save --push-only")
            );
        }
        return Ok(());
    }
    if !git.has_upstream()? {
        if let Some(base) = &previous {
            memory.between(
                log,
                dir,
                Transfer::ExcludedPush,
                &[base, "HEAD"],
                "remote branch missing; commits kept locally",
            );
        }
        if args.require_push {
            return Err(failure(
                style,
                "Workspace saved locally. Nothing sent: no upstream branch configured.",
            ));
        }
        return Ok(());
    }
    crate::picker::phase("Sending the archive branch");
    let pushed = archive_push::push(dir, log, memory, cancel)?;
    if courier {
        let message = if pushed.success && pushed.confirmed {
            "  (^v^)  Archive branch confirmed by remote."
        } else {
            "  (.v.)[=]  Delivery unconfirmed. Keep the local copy."
        };
        println!(
            "{}",
            if pushed.success && pushed.confirmed {
                style.ok(message)
            } else {
                style.warn(message)
            }
        );
        log.line(message);
    }
    if pushed.success && (!args.require_push || pushed.confirmed) {
        if !app {
            println!(
                " {} pushed: the other computers receive it with {}",
                style.ok(style.ok_icon()),
                style.command("eng sync")
            );
        }
        return Ok(());
    }
    if pushed.success && !app {
        eprintln!(
            " {} Git did not confirm the push of the current archive branch.",
            style.error("✗")
        );
    }
    Err(failure(
        style,
        if pushed.success {
            "Archive delivery was not confirmed. Check the remote before retrying."
        } else {
            "Archive push failed. Local commits were kept. Retry with eng save --push-only."
        },
    ))
}

fn no_merge(git: &Repository<'_>, style: &Style) -> Result<()> {
    if crate::archive_sync::merging(git)? {
        return Err(failure(
            style,
            "The archive has an unfinished merge. Complete it with Git before saving.",
        ));
    }
    Ok(())
}

/// Parts of the archive with something to save. The files outside them are named,
/// and stay as they are.
fn everything(
    dir: &Path,
    profile: &ComputerProfile,
    style: &Style,
    log: &mut RunLog,
) -> Result<Vec<String>> {
    let overview = Overview::load(dir, profile.agents.claude_memory)?;
    let areas = overview
        .savable()
        .map(|(area, _)| area.to_owned())
        .collect::<Vec<_>>();
    log.record_scope(&areas.iter().map(String::as_str).collect::<Vec<_>>());
    if !crate::picker::in_app() {
        left_out(&overview, style);
    }
    Ok(areas)
}

fn left_out(overview: &Overview, style: &Style) {
    let count = overview.left_out();
    if count > 0 {
        println!(
            " {} {} outside the workspaces and the shared files: commit them with Git",
            style.warning(),
            crate::report::plural(count, "file")
        );
    }
}

/// Commits one part. Returns its changed files and the commit it started from, or
/// why Git refused it.
#[allow(clippy::too_many_arguments)]
fn commit(
    dir: &Path,
    area: &str,
    message: Option<&str>,
    profile: &ComputerProfile,
    style: &Style,
    log: &mut RunLog,
    memory: &mut MemoryReport,
    reviewed: Option<&crate::review::ArchiveChanges>,
) -> Result<std::result::Result<(usize, Option<String>), String>> {
    let app = crate::picker::in_app();
    let git = Repository::new(dir);
    let (paths, default_message) = if area == "shared" {
        (
            archive::shared_paths(dir)?,
            "chore(shared): update shared configuration".to_owned(),
        )
    } else {
        let mut paths = vec![format!("workspaces/{area}")];
        if !profile.agents.claude_memory {
            paths.push(format!(":(exclude,literal)workspaces/{area}/memory"));
        }
        (paths, format!("docs({area}): update notes and memory"))
    };
    let message = message.unwrap_or(&default_message);
    if area != "shared"
        && !profile.agents.claude_memory
        && memory.excluded_worktree(log, dir, area, None)
        && !app
    {
        println!("   Claude memory excluded from the save of {area}");
    }
    let paths = paths.iter().map(String::as_str).collect::<Vec<_>>();
    let mut status = vec!["status", "--porcelain", "--untracked-files=all", "--"];
    status.extend_from_slice(&paths);
    let changed = git
        .read(&status)?
        .iter()
        .filter(|&&byte| byte == b'\n')
        .count();
    let mut previous = None;
    if changed > 0 {
        previous = git
            .probe(&["rev-parse", "--verify", "HEAD"])?
            .map(|value| String::from_utf8_lossy(&value).trim_end().to_owned())
            .or_else(|| archive_push::empty_tree(&git));
        crate::picker::phase(format!("Saving {area} on this computer"));
        // The app has no place for what Git prints: the reason goes in the message.
        let saved = archive::stage(&git, &paths, app)
            .and_then(|()| hooks::commit(&git, message, &paths, app));
        if let Err(error) = saved {
            log.line(&format!("   Git · local archive save of {area} failed"));
            let reason = crate::log::sanitize(error.message.trim());
            return Ok(Err(if app && !reason.is_empty() {
                format!("commit of {area} failed: {reason}")
            } else {
                format!("commit of {area} failed")
            }));
        }
        if let Some(base) = &previous {
            memory.between(log, dir, Transfer::Saved, &[base, "HEAD"], "");
        }
        if !app {
            let head = git.read(&["rev-parse", "--short", "HEAD"])?;
            let head = String::from_utf8_lossy(&head);
            println!(
                " {} {changed} file{} in one commit {} {}",
                style.ok(style.ok_icon()),
                if changed == 1 { "" } else { "s" },
                style.reference(head.trim_end()),
                style.dim(&format!("· {message}"))
            );
        }
    }
    // The commit reads the files again. An edit made in between stays local and
    // is listed for review instead of being sent.
    if let Some(reviewed) = reviewed
        && !crate::review::committed_as_reviewed(dir, area, &profile.agents, reviewed)?
    {
        log.line("   Git · committed files differ from the review; push suspended");
        return Err(Error::fail(
            "A file changed while saving. Review the new commit before sending it.",
        ));
    }
    Ok(Ok((changed, previous)))
}
