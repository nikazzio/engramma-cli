use crate::{
    Error, Result, archive, archive_push,
    config::Config,
    git::Repository,
    global_settings,
    json_merge::{Kind, Mode},
    profile::ComputerProfile,
    removed_links,
    style::Style,
};
use std::{
    os::unix::process::CommandExt,
    path::Path,
    process::Stdio,
    time::{Duration, Instant},
};

fn count(number: usize, noun: &str) -> String {
    format!("{number} {noun}{}", if number == 1 { "" } else { "s" })
}

fn fetch(git: &Repository<'_>, seconds: u64) -> bool {
    let mut command = git.command(&["fetch", "--quiet"]);
    command
        .process_group(0)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env(
            "GIT_SSH_COMMAND",
            "ssh -o BatchMode=yes -o ConnectTimeout=10",
        );
    if let Some(socket) = archive_push::agent_socket() {
        command.env("SSH_AUTH_SOCK", socket);
    }
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(40)),
            _ => {
                if let Some(pid) = i32::try_from(child.id())
                    .ok()
                    .and_then(rustix::process::Pid::from_raw)
                {
                    let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
                }
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn merge_report(dir: &Path, profile: &ComputerProfile) -> Result<()> {
    let mut applied = Vec::new();
    let mut adopted = Vec::new();
    let mut conflicts = Vec::new();
    let mut failed = Vec::new();
    for outcome in global_settings::reconcile(dir, profile, Mode::Run, false, false)? {
        match outcome.events {
            Ok(events) => {
                for event in events {
                    match event.kind {
                        Kind::Applied => applied.push(event.path),
                        Kind::Adopted => adopted.push(event.path),
                        Kind::Blocked | Kind::Invalid => println!(
                            "engramma: merge of {} suspended. {}.",
                            outcome.source, event.detail
                        ),
                        Kind::Conflict => conflicts.push(event.path),
                    }
                }
            }
            Err(_) => failed.push(outcome.source),
        }
    }
    if !applied.is_empty() {
        println!(
            "engramma: settings brought from engramma to this computer: {}.",
            applied.join(",")
        );
    }
    if !adopted.is_empty() {
        println!(
            "engramma: settings changed on this computer copied into engramma: {}.",
            adopted.join(",")
        );
    }
    if !conflicts.is_empty() {
        println!(
            "engramma: settings changed both here and in engramma ({}): the user must run eng conflicts shared in a terminal to choose.",
            conflicts.join(",")
        );
    }
    if !failed.is_empty() {
        println!(
            "engramma: settings merge failed ({}). Retry with eng sync shared.",
            failed.join(",")
        );
    }
    Ok(())
}

pub(crate) fn run(dir: &Path, config: &Config, style: &Style) -> Result<()> {
    let setting = config.get("session_start");
    if setting == "off" {
        return Ok(());
    }
    let _locked = archive::lock(dir)?;
    let profile = ComputerProfile::load(dir, config, style)?;
    if profile
        .agents
        .selected
        .as_ref()
        .is_some_and(|agents| !agents.split(',').any(|agent| agent == "claude"))
    {
        return Ok(());
    }
    let git = Repository::new(dir);
    let upstream = git.has_upstream()?;
    let timeout = config
        .get("fetch_timeout")
        .parse::<u64>()
        .unwrap_or(8)
        .min(8);
    if upstream && fetch(&git, timeout) {
        let behind = git.commit_count("HEAD..@{upstream}")?;
        if behind > 0 {
            let incoming = count(behind, "new commit");
            if let Err(error) = crate::archive_format::incoming(&git) {
                println!("engramma: {incoming} not applied. {}", error.message);
                return Ok(());
            }
            if setting == "check" {
                println!(
                    "engramma: {incoming} on the remote, not applied (session_start = check): run eng sync to receive them."
                );
            } else if git
                .command(&[
                    "merge",
                    "--ff-only",
                    "--no-overwrite-ignore",
                    "--quiet",
                    "@{upstream}",
                ])
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
            {
                println!(
                    "engramma: downloaded {} from the other computer.",
                    count(behind, "commit")
                );
            } else {
                println!(
                    "engramma: {incoming} on the remote not downloaded (conflict with local changes or unpushed commits)."
                );
            }
        }
    }
    if setting != "check" {
        // The commits just received can change what the archive declares.
        let profile = match ComputerProfile::load(dir, config, style) {
            Ok(profile) => profile,
            // Claude reads the output only when the hook succeeds.
            Err(error) => {
                println!("engramma: {}", error.message);
                return Ok(());
            }
        };
        merge_report(dir, &profile).map_err(|error| Error::fail(error.message))?;
        removed_links::report(dir, true, true)?;
    }
    let changed = git.changed_files()?;
    let ahead = if upstream {
        git.commit_count("@{upstream}..HEAD")?
    } else {
        0
    };
    if changed > 0 {
        println!(
            "engramma ({}): {} with unsaved changes.",
            dir.display(),
            count(changed, "file")
        );
    }
    if ahead > 0 {
        println!(
            "engramma ({}): {} not pushed.",
            dir.display(),
            count(ahead, "commit")
        );
    }
    Ok(())
}
