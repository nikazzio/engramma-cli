use crate::{
    Error, Result,
    config::{self, Config},
    storage::{Snapshot, path_hash},
    style::Style,
};
use std::{
    io::{self, Write},
    path::Path,
    process::{Command, Stdio},
};

pub(crate) fn validate_workspace(dir: &Path, command: &str, name: &str) -> Result<()> {
    if name.is_empty()
        || !name.bytes().enumerate().all(|(index, byte)| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || (index > 0 && b"._-".contains(&byte))
        })
        || !dir.join("workspaces").join(name).is_dir()
    {
        return Err(Error::usage(command, format!("Unknown workspace: {name}")));
    }
    Ok(())
}

fn git(dir: &Path) -> Command {
    let mut git = Command::new("git");
    git.arg("-C").arg(dir).env("GIT_OPTIONAL_LOCKS", "0");
    git
}

fn output(dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let result = git(dir).args(args).stderr(Stdio::inherit()).output()?;
    if !result.status.success() {
        return Err(Error::fail(""));
    }
    Ok(result.stdout)
}

pub(crate) fn changes(dir: &Path, workspace: &str) -> Result<()> {
    let head = output(dir, &["rev-parse", "--verify", "HEAD"])?;
    let checkpoint = config::directory("XDG_STATE_HOME", ".local/state")
        .join("engramma/reviews")
        .join(path_hash(dir)?)
        .join(workspace);
    let original = Snapshot::read(&checkpoint)?;
    if let Some(text) = original.text()? {
        let previous = text
            .split_once('\n')
            .map(|(line, _)| line.trim())
            .filter(|line| {
                (40..=64).contains(&line.len())
                    && line
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
            .ok_or_else(|| Error::fail(""))?;
        let head = std::str::from_utf8(&head).map_err(|error| Error::fail(error.to_string()))?;
        let changes = output(
            dir,
            &[
                "diff",
                "--name-status",
                previous,
                head.trim_end(),
                "--",
                &format!("workspaces/{workspace}"),
            ],
        )?;
        io::stdout().lock().write_all(&changes)?;
    } else {
        println!("Tracking committed changes in {workspace} from this review.");
    }
    if let Some(parent) = checkpoint.parent() {
        use std::{fs::DirBuilder, os::unix::fs::DirBuilderExt};
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
    }
    original.publish(&head)?;
    Ok(())
}

enum Preview {
    Local,
    Outgoing,
    Incoming,
}

fn show_files(lines: &[u8], preview: Preview, ascii: bool, style: &Style) {
    for line in String::from_utf8_lossy(lines).lines() {
        let (code, file) = match preview {
            Preview::Local => match (line.get(..2), line.get(3..)) {
                (Some(code), Some(file)) => (code, file),
                _ => continue,
            },
            _ => match line.split_once('\t') {
                Some(record) => record,
                None => continue,
            },
        };
        let (mut symbol, mut label) = match preview {
            Preview::Local => (style.done_icon(), "Save"),
            Preview::Outgoing => (if ascii { "->" } else { "↑" }, "Send"),
            Preview::Incoming => (if ascii { "<-" } else { "↓" }, "Receive"),
        };
        let unmerged = matches!(code, "UU" | "AA" | "DD" | "AU" | "UA" | "UD" | "DU");
        let change = if unmerged {
            symbol = "!";
            label = "Compare";
            "unmerged"
        } else if code.contains('R') {
            "renamed"
        } else if code.contains('C') {
            "copied"
        } else if code.contains('D') {
            "deleted"
        } else if code.contains('A') || code == "??" {
            "added"
        } else if code.contains('T') {
            "type changed"
        } else {
            "modified"
        };
        let label = format!("{symbol} {label:<8}");
        let label = if !unmerged && matches!(preview, Preview::Incoming) {
            style.cyan(&label)
        } else {
            style.warn(&label)
        };
        println!("  {label} {file}  {}", style.dim(&format!("({change})")));
    }
}

pub(crate) fn diff(dir: &Path, workspace: &str, config: &Config, style: &Style) -> Result<()> {
    let workspace_path = format!("workspaces/{workspace}");
    let excluded_memory = format!(":(exclude,literal){workspace_path}/memory");
    let mut args = vec![
        "status",
        "--porcelain",
        "--untracked-files=all",
        "--",
        &workspace_path,
    ];
    if !config.agent_profile(dir, style)?.claude_memory {
        args.push(&excluded_memory);
    }
    let local = output(dir, &args)?;
    let upstream = git(dir)
        .args(["rev-parse", "--abbrev-ref", "@{upstream}"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success();
    let history = if upstream {
        let count = |range| -> Result<u64> {
            String::from_utf8_lossy(&output(dir, &["rev-list", "--count", range])?)
                .trim()
                .parse()
                .map_err(|error| Error::fail(format!("Invalid Git commit count: {error}")))
        };
        Some((
            count("@{upstream}..HEAD")?,
            count("HEAD..@{upstream}")?,
            output(dir, &["diff", "--name-status", "@{upstream}...HEAD"])?,
            output(dir, &["diff", "--name-status", "HEAD...@{upstream}"])?,
        ))
    } else {
        None
    };
    println!(
        "\n  {}  {}",
        style.repo(workspace),
        style.title("Archive preview")
    );
    println!(
        "  {}\n",
        style.dim("Preview only. Remote status is based on the last fetch.")
    );
    let ascii = style.ascii_icons();
    let ok = style.ok(style.ok_icon());
    if local.is_empty() {
        println!("  {ok}  No workspace files to save.");
    } else {
        println!(
            "  {} · files to save on this computer",
            style.title("Workspace changes")
        );
        show_files(&local, Preview::Local, ascii, style);
    }
    match history {
        None => println!(
            "  {}  No upstream configured. Sending and receiving cannot be checked.",
            style.warn("!")
        ),
        Some((0, 0, _, _)) => println!(
            "  {ok}  No archive commits to send or receive as of the last known remote state."
        ),
        Some((ahead, behind, outgoing, incoming)) => {
            let count = |n| format!("{n} commit{}", if n == 1 { "" } else { "s" });
            println!(
                "\n  {} · includes all workspaces",
                style.title("Archive branch")
            );
            println!(
                "  {} · {}",
                style.warn(&format!("{} to send", count(ahead))),
                style.cyan(&format!("{} to receive", count(behind)))
            );
            show_files(&outgoing, Preview::Outgoing, ascii, style);
            show_files(&incoming, Preview::Incoming, ascii, style);
        }
    }
    Ok(())
}
