use crate::{
    Error, Result, archive, archive_push,
    config::{self, Config},
    git::Repository,
    hooks,
    log::RunLog,
    memory_report::{MemoryReport, Transfer},
    profile::ComputerProfile,
    style::{Style, shell_path},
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
}

fn arguments<'a>(input: &[&'a str]) -> Result<Arguments<'a>> {
    let mut require_push = false;
    let mut positionals = Vec::new();
    for &arg in input {
        match arg {
            "--require-push" => require_push = true,
            "-n" | "--dry-run" => {
                return Err(Error::usage(
                    "save",
                    "--dry-run only works with init, sync, setup and detach",
                ));
            }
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

pub(crate) fn run(
    explicit: Option<&str>,
    inputs: &[&str],
    config: &Config,
    style: &Style,
    plain: bool,
) -> Result<()> {
    let args = arguments(inputs)?;
    let dir = archive::select(explicit)?;
    let _locked = archive::lock(&dir)?;
    let profile = ComputerProfile::load(&dir, config, style)?;
    crate::report::command_title(&format!("save {}", args.area), &config::short(&dir), style);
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
    let outcome = save(&dir, &args, &profile, style, &mut log, &mut memory, courier);
    log.line(&format!(
        "Engramma · save · result {}",
        outcome.as_ref().err().map_or(0, |error| error.code)
    ));
    if let Err(error) = &outcome
        && !error.message.is_empty()
    {
        eprintln!("{}", error.message);
    }
    memory.finish(&mut log);
    outcome.map_err(|error| Error {
        message: String::new(),
        code: error.code,
    })
}

fn save(
    dir: &Path,
    args: &Arguments<'_>,
    profile: &ComputerProfile,
    style: &Style,
    log: &mut RunLog,
    memory: &mut MemoryReport,
    courier: bool,
) -> Result<()> {
    let area = args.area;
    if area.is_empty() {
        return Err(Error::usage(
            "save",
            "eng save needs a workspace, or global",
        ));
    }
    let (paths, default_message) = if area == "global" {
        let mut paths = vec!["global".to_owned()];
        if dir.join("skills").is_dir() {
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
    if remove_stale_index_lock(dir) {
        let lock = style.file(&config::short(&dir.join(".git/index.lock")));
        println!(
            " {} git lock left by an interrupted operation: removed ({lock})",
            style.ok(style.ok_icon())
        );
    }
    if area != "global"
        && !profile.agents.claude_memory
        && memory.excluded_worktree(log, dir, area, None)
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
        println!(" {}", style.dim(&format!("nothing to save in {area}")));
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
        let mut add = vec!["add", "-A", "--"];
        add.extend_from_slice(&paths);
        if git.run(&add).is_err() || hooks::commit(&git, message, &paths).is_err() {
            log.line("   Git · local archive save failed");
            return Err(failure(style, "commit failed"));
        }
        if let Some(base) = &previous {
            memory.between(log, dir, Transfer::Saved, &[base, "HEAD"], "");
        }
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
    let pushed = archive_push::push(
        dir,
        log,
        memory,
        &crate::project_progress::Cancellation::new()?,
    )?;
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
        println!(
            " {} pushed: the other computers receive it with {}",
            style.ok(style.ok_icon()),
            style.command("eng sync")
        );
        return Ok(());
    }
    if pushed.success {
        eprintln!(
            " {} Git did not confirm the push of the current archive branch.",
            style.error("✗")
        );
    }
    let command = style.command(&format!("git -C {} push", shell_path(dir)));
    Err(failure(
        style,
        &format!(
            "push failed {}",
            style.dim(&format!("(SSH key in the agent? then {command})"))
        ),
    ))
}
