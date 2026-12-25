use crate::{
    Error, Result, archive, archive_push,
    config::{self, Config},
    git::Repository,
    hooks,
    log::RunLog,
    memory_report::{MemoryReport, Transfer},
    profile::ComputerProfile,
    style::Style,
};
use std::{
    fs,
    io::{self, IsTerminal},
    os::unix::fs::MetadataExt,
    path::Path,
    time::Duration,
};

struct Arguments<'a> {
    area: &'a str,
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
    let [area, rest @ ..] = positionals.as_slice() else {
        return Err(Error::usage(
            "save",
            "Invalid number of arguments for eng save",
        ));
    };
    if rest.len() > 1 {
        return Err(Error::usage(
            "save",
            "Invalid number of arguments for eng save",
        ));
    }
    Ok(Arguments {
        area,
        message: rest.first().copied().filter(|message| !message.is_empty()),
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
    use crate::{archive_overview::Overview, report::plural};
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
    if let Some(args) = &args
        && args.area != "global"
    {
        crate::review::validate_workspace(&dir, "save", args.area)?;
    }
    let profile = ComputerProfile::load(&dir, config, style)?;
    let overview = Overview::load(&dir, profile.agents.claude_memory)?;
    let files = args
        .as_ref()
        .map_or(&[][..], |args| overview.area_files(args.area));
    let sends = args.as_ref().is_none_or(|args| !args.commit_only);
    let commits = overview
        .branch
        .as_ref()
        .filter(|_| sends)
        .map(|branch| branch.ahead + usize::from(!files.is_empty()));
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
                format!("commit {}", plural(files.len(), "file"))
            }
        );
        for file in files {
            println!(
                "   {} {}",
                file.change.tone()(style, file.change.mark()),
                crate::log::sanitize(&file.path)
            );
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
    let to_send = if git.has_upstream()? {
        Some(git.commit_count("@{upstream}..HEAD")?)
    } else {
        None
    };
    crate::output::report(
        "save",
        serde_json::json!({"commit": commit, "to_send": to_send}),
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
    reviewed(dir, &args, changes, config, style)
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
    reviewed(dir, &args, changes, config, style)
}

fn reviewed(
    dir: &Path,
    args: &Arguments<'_>,
    changes: &crate::review::ArchiveChanges,
    config: &Config,
    style: &Style,
) -> Result<()> {
    let _locked = archive::lock(dir)?;
    let profile = ComputerProfile::load(dir, config, style)?;
    crate::picker::phase("Comparing the files with the review");
    if &crate::review::snapshot(dir, args.area, &profile.agents)? != changes {
        return Err(Error::fail(
            "Files changed after you opened the review. Nothing was saved or sent. Check them again below.",
        ));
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
    reviewed: Option<&crate::review::ArchiveChanges>,
) -> Result<()> {
    crate::report::command_title(&format!("save {}", args.area), &config::short(dir), style);
    let mut log = RunLog::start(config);
    log.line(&format!("Engramma · save {}", args.area.escape_debug()));
    let mut memory = MemoryReport::default();
    let courier = !plain
        && io::stdout().is_terminal()
        && config::variable("NO_COLOR").is_none()
        && config::variable("CI").is_none()
        && config::variable("TERM").is_some_and(|term| term != "dumb")
        && config.get("progress") == "live"
        && config.get("courier") == "true";
    let outcome = save(
        dir,
        args,
        profile,
        style,
        &mut log,
        &mut memory,
        courier,
        reviewed,
    );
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
    reviewed: Option<&crate::review::ArchiveChanges>,
) -> Result<()> {
    let area = args.area;
    let app = crate::picker::in_app();
    if area.is_empty() {
        return Err(Error::usage(
            "save",
            "eng save needs a workspace, or global",
        ));
    }
    let (paths, default_message) = if area == "global" {
        let mut paths = vec!["global".to_owned()];
        // A removed folder still has deletions to save.
        if dir.join("skills").is_dir()
            || Repository::new(dir)
                .probe(&["ls-files", "--", "skills"])?
                .is_some_and(|files| !files.is_empty())
        {
            paths.push("skills".into());
        }
        (
            paths,
            "chore(global): update global configuration".to_owned(),
        )
    } else {
        if !archive::valid_workspace(area) || !dir.join("workspaces").join(area).is_dir() {
            let names = archive::workspaces(dir)?;
            let available = if names.is_empty() {
                "none".into()
            } else {
                names.join(" ")
            };
            return Err(Error::usage(
                "save",
                format!("Unknown workspace: '{area}' (available: {available}, or global)"),
            ));
        }
        let mut paths = vec![format!("workspaces/{area}")];
        if !profile.agents.claude_memory {
            paths.push(format!(":(exclude,literal)workspaces/{area}/memory"));
        }
        (paths, format!("docs({area}): update notes and memory"))
    };
    let message = args.message.unwrap_or(&default_message);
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
    if area != "global"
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
    if changed == 0 {
        if !app {
            println!(" {}", style.dim(&format!("nothing to save in {area}")));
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
    } else {
        previous = git
            .probe(&["rev-parse", "--verify", "HEAD"])?
            .map(|value| String::from_utf8_lossy(&value).trim_end().to_owned())
            .or_else(|| archive_push::empty_tree(&git));
        crate::picker::phase(format!("Saving {area} on this computer"));
        let mut add = vec!["add", "-A", "--"];
        add.extend_from_slice(&paths);
        if git.run(&add).is_err() || hooks::commit(&git, message, &paths).is_err() {
            log.line("   Git · local archive save failed");
            return Err(failure(style, "commit failed"));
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
    let pushed = archive_push::push(dir, log, memory, &crate::cancellation::Cancellation::new()?)?;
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
