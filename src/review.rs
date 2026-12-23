use crate::{
    Error, Result,
    config::{self, AgentProfile},
    git::Repository,
    storage::Snapshot,
    style::Style,
};
use std::{
    io::{self, Write},
    path::Path,
};

pub(crate) fn validate_workspace(dir: &Path, command: &str, name: &str) -> Result<()> {
    if !crate::archive::valid_workspace(name) || !dir.join("workspaces").join(name).is_dir() {
        return Err(Error::usage(
            command,
            crate::archive::unknown_workspace(dir, name, false)?,
        ));
    }
    Ok(())
}

pub(crate) fn changes(dir: &Path, archive_key: &str, workspace: &str, style: &Style) -> Result<()> {
    let git = Repository::new(dir);
    let head = git.read(&["rev-parse", "--verify", "HEAD"])?;
    let checkpoint = config::directory("XDG_STATE_HOME", ".local/state")
        .join("engramma/reviews")
        .join(archive_key)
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
        let changes = git.read(&[
            "diff",
            "--name-status",
            previous,
            head.trim_end(),
            "--",
            &format!("workspaces/{workspace}"),
        ])?;
        io::stdout().lock().write_all(&changes)?;
    } else {
        println!(
            " {} Tracking committed changes in {workspace} from this review",
            style.ok(style.ok_icon())
        );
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

fn show_files(
    lines: &[u8],
    preview: Preview,
    ascii: bool,
    style: &Style,
    mut emit: impl FnMut(String),
) {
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
        emit(format!(
            "  {label} {file}  {}",
            style.dim(&format!("({change})"))
        ));
    }
}

#[derive(PartialEq, Eq)]
pub(crate) struct ArchiveChanges {
    local: Vec<u8>,
    history: Option<ArchiveHistory>,
    head: Option<Vec<u8>>,
}

#[derive(PartialEq, Eq)]
struct ArchiveHistory {
    ahead: u64,
    behind: u64,
    outgoing: Vec<u8>,
    incoming: Vec<u8>,
    upstream: Vec<u8>,
}

impl ArchiveChanges {
    pub(crate) fn same_branch(&self, other: &Self) -> bool {
        self.head == other.head
            && self.history.as_ref().map(|history| &history.upstream)
                == other.history.as_ref().map(|history| &history.upstream)
    }
}

pub(crate) fn archive_changes(
    dir: &Path,
    workspace: &str,
    agents: &AgentProfile,
) -> Result<ArchiveChanges> {
    let workspace_path = format!("workspaces/{workspace}");
    let excluded_memory = format!(":(exclude,literal){workspace_path}/memory");
    let mut args = vec![
        "status",
        "--porcelain",
        "--untracked-files=all",
        "--",
        &workspace_path,
    ];
    if !agents.claude_memory {
        args.push(&excluded_memory);
    }
    let git = Repository::new(dir);
    let local = git.read(&args)?;
    let history = if git.has_upstream()? {
        let count = |range| -> Result<u64> {
            String::from_utf8_lossy(&git.read(&["rev-list", "--count", range])?)
                .trim()
                .parse()
                .map_err(|error| Error::fail(format!("Invalid Git commit count: {error}")))
        };
        Some(ArchiveHistory {
            ahead: count("@{upstream}..HEAD")?,
            behind: count("HEAD..@{upstream}")?,
            outgoing: git.read(&["diff", "--name-status", "@{upstream}...HEAD"])?,
            incoming: git.read(&["diff", "--name-status", "HEAD...@{upstream}"])?,
            upstream: git.read(&["rev-parse", "@{upstream}"])?,
        })
    } else {
        None
    };
    Ok(ArchiveChanges {
        local,
        history,
        head: git.probe(&["rev-parse", "HEAD"])?,
    })
}

pub(crate) fn diff(
    dir: &Path,
    workspace: &str,
    agents: &AgentProfile,
    style: &Style,
) -> Result<()> {
    let ArchiveChanges { local, history, .. } = archive_changes(dir, workspace, agents)?;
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
        show_files(&local, Preview::Local, ascii, style, |line| {
            println!("{line}")
        });
    }
    match history {
        None => println!(
            "  {}  No upstream configured. Sending and receiving cannot be checked.",
            style.warn("!")
        ),
        Some(ArchiveHistory {
            ahead: 0,
            behind: 0,
            ..
        }) => println!(
            "  {ok}  No archive commits to send or receive as of the last known remote state."
        ),
        Some(ArchiveHistory {
            ahead,
            behind,
            outgoing,
            incoming,
            ..
        }) => {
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
            show_files(&outgoing, Preview::Outgoing, ascii, style, |line| {
                println!("{line}")
            });
            show_files(&incoming, Preview::Incoming, ascii, style, |line| {
                println!("{line}")
            });
        }
    }
    Ok(())
}

pub(crate) fn app(
    archive: &Path,
    workspace: &str,
    config: &config::Config,
    style: &Style,
) -> Result<()> {
    use crate::picker::{InspectEntry, InspectView, TextStyle};
    let profile = crate::profile::ComputerProfile::load(archive, config, style)?;
    let changes = archive_changes(archive, workspace, &profile.agents)?;
    let entry = |label: &str, files: &[u8], kind: Preview, empty: &str| {
        let mut lines: Vec<(TextStyle, String)> = Vec::new();
        if files.is_empty() {
            lines.push((Style::dim, empty.into()));
        } else {
            show_files(files, kind, style.ascii_icons(), style, |line| {
                lines.push((Style::text, crate::log::sanitize(&line)));
            });
        }
        InspectEntry {
            label: label.to_owned(),
            title: label.to_owned(),
            tone: Style::title,
            attention: !files.is_empty(),
            lines,
            children: Vec::new(),
        }
    };
    let mut entries = vec![entry(
        "To save · workspace files",
        &changes.local,
        Preview::Local,
        "No workspace files to save.",
    )];
    if let Some(history) = &changes.history {
        entries.push(entry(
            &format!(
                "To send · {} commits · entire archive branch",
                history.ahead
            ),
            &history.outgoing,
            Preview::Outgoing,
            "No file changes to display.",
        ));
        entries.push(entry(
            &format!(
                "Incoming · {} commits · entire archive branch",
                history.behind
            ),
            &history.incoming,
            Preview::Incoming,
            "No file changes to display.",
        ));
    } else {
        entries.push(InspectEntry {
            label: "No upstream configured".into(),
            title: "No upstream configured".into(),
            tone: Style::warn,
            attention: true,
            lines: vec![(
                Style::text,
                "You can save workspace files locally. Set an upstream before sending the archive."
                    .into(),
            )],
            children: Vec::new(),
        });
    }
    let mut add_action = |label: &str| {
        let index = entries.len();
        entries.push(InspectEntry {
            label: label.to_owned(),
            title: label.to_owned(),
            tone: Style::title,
            attention: false,
            lines: Vec::new(),
            children: Vec::new(),
        });
        index
    };
    let save_confirmation = format!("Save {workspace} and push the archive branch");
    let mut actions = Vec::new();
    let save = (!changes.local.is_empty()).then(|| {
        let index = add_action("Save and push");
        actions.push((index, save_confirmation.as_str()));
        index
    });
    if changes
        .history
        .as_ref()
        .is_some_and(|history| history.ahead > 0)
    {
        actions.push((
            add_action("Retry push"),
            "Push existing commits on the archive branch",
        ));
    }
    let view = InspectView {
        title: "Review archive changes",
        scope: workspace,
        overview: "Local preview · incoming and outgoing based on the last fetch",
        entries: &entries,
    };
    let Some(action) = crate::picker::inspect_actions(view, &actions, style)? else {
        return Ok(());
    };
    let result = if Some(action) == save {
        crate::save::reviewed_workspace(archive, workspace, &changes, config, style)
    } else {
        crate::save::retry_push(archive, config, style, Some((workspace, &changes)))
    };
    if result.as_ref().is_err_and(|error| error.code == 130) {
        return result;
    }
    let (label, detail, tone): (&str, String, TextStyle) = match &result {
        Ok(()) => (
            "Archive push confirmed",
            "Use Sync on your other computer to receive the changes.".into(),
            Style::ok,
        ),
        Err(error) => (
            "Archive delivery needs attention",
            crate::log::sanitize(&error.message),
            Style::warn,
        ),
    };
    let result_entry = InspectEntry {
        label: label.into(),
        title: label.into(),
        tone,
        attention: result.is_err(),
        lines: vec![
            (tone, detail),
            (Style::text, "See Run history for the operation log.".into()),
        ],
        children: Vec::new(),
    };
    crate::picker::read_report(
        InspectView {
            entries: &[],
            ..view
        },
        &result_entry,
        style,
    )
}
