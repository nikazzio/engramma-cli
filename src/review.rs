use crate::{
    Error, Result,
    archive_overview::{self, Change, File, OTHER, Overview},
    config::{self, AgentProfile},
    git::Repository,
    picker::{
        Button, Line, Pane,
        changes::{self, Diff, Item, Review},
        plan,
    },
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
    pub(crate) push_stamp: Option<String>,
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
        self.push_stamp == other.push_stamp
            && self.head == other.head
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
    let mut args = vec!["status", "--porcelain", "--untracked-files=all", "--"];
    if workspace == "global" {
        args.extend(["global", "skills"]);
    } else {
        args.push(&workspace_path);
    }
    if workspace != "global" && !agents.claude_memory {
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
        push_stamp: history
            .as_ref()
            .and_then(|_| crate::archive_push::retry_stamp(dir).ok()),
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

#[derive(Clone, Copy)]
enum Action {
    Save,
    Send,
    Refresh,
}

#[derive(Clone, Copy)]
enum Side {
    Local {
        untracked: bool,
    },
    Outgoing,
    Incoming,
    /// Guidance shown before the files when both histories moved on.
    Steps,
}

struct Entry {
    side: Side,
    area: String,
    path: String,
}

fn difference(archive: &Path, entry: &Entry) -> Vec<Diff> {
    let git = Repository::new(archive);
    let pathspec = format!(":(top,literal){}", entry.path);
    let mut args = vec![
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-renames",
    ];
    match entry.side {
        Side::Local { untracked: true } => {
            args.extend(["--no-index", "--", "/dev/null", &entry.path]);
        }
        Side::Local { untracked: false } => args.extend(["HEAD", "--", &pathspec]),
        Side::Outgoing => args.extend(["@{upstream}...HEAD", "--", &pathspec]),
        Side::Incoming => args.extend(["HEAD...@{upstream}", "--", &pathspec]),
        Side::Steps => return Vec::new(),
    }
    // With --no-index Git exits with 1 when it finds a difference.
    match git.command(&args).env("GIT_OPTIONAL_LOCKS", "0").output() {
        Ok(output) if output.status.code().is_some_and(|code| code <= 1) => {
            changes::parse(&String::from_utf8_lossy(&output.stdout))
        }
        _ => vec![Diff::Note("Git could not read this difference.".into())],
    }
}

/// Opens the whole archive with the first file of the requested target selected.
pub(crate) fn app(
    archive: &Path,
    focus: Option<(&str, Option<&str>)>,
    config: &config::Config,
    style: &Style,
) -> Result<()> {
    let _scope = crate::picker::scope("Archive", None, None);
    let mut cursor = None;
    let mut notice = None;
    loop {
        let profile = crate::profile::ComputerProfile::load(archive, config, style)?;
        let overview = Overview::load(archive, profile.agents.claude_memory)?;
        let both = overview.both_sides();
        let mut entries = Vec::new();
        let mut items = Vec::new();
        if overview.diverged() {
            items.push(Item {
                group: format!("{} Needs your decision", style.warning_icon()),
                mark: (Style::warn, style.suggestion().into()),
                label: "How to align the archive".into(),
                title: format!("New commits here and on {}", overview.host()),
                note: Some((Style::ok, "Sending is paused. Nothing is lost.".into())),
            });
            entries.push(Entry {
                side: Side::Steps,
                area: String::new(),
                path: String::new(),
            });
        }
        let mut add = |file: &File, side: Side, area: &str, group: String| {
            let inside = file
                .path
                .strip_prefix("workspaces/")
                .and_then(|path| path.strip_prefix(area))
                .and_then(|path| path.strip_prefix('/'));
            items.push(Item {
                group,
                mark: (file.change.tone(), file.change.mark().into()),
                label: match side {
                    Side::Local { .. } => inside.unwrap_or(&file.path).into(),
                    _ => file
                        .path
                        .strip_prefix("workspaces/")
                        .unwrap_or(&file.path)
                        .into(),
                },
                title: file.path.clone(),
                note: if file.change == Change::Unmerged {
                    Some((
                        Style::error,
                        "Unfinished merge. Complete it with Git before saving.".into(),
                    ))
                } else if both.contains(file.path.as_str()) {
                    Some((
                        Style::warn,
                        format!(
                            "{} Changed here and on {}",
                            style.warning_icon(),
                            overview.host()
                        ),
                    ))
                } else {
                    None
                },
            });
            entries.push(Entry {
                side,
                area: area.into(),
                path: file.path.clone(),
            });
        };
        for (area, files) in &overview.local {
            let name = if area == OTHER {
                "other files, commit with Git"
            } else {
                area
            };
            for file in files {
                let side = Side::Local {
                    untracked: file.untracked,
                };
                add(
                    file,
                    side,
                    area,
                    format!("{} To save · {name}", style.present()),
                );
            }
        }
        if let Some(branch) = &overview.branch {
            for file in &branch.outgoing {
                let group = format!("{} To send · {}", style.ahead(), branch.ahead);
                add(file, Side::Outgoing, "", group);
            }
            for file in &branch.incoming {
                let group = format!("{} To receive · {}", style.behind(), branch.behind);
                add(file, Side::Incoming, "", group);
            }
        }
        let mut position = cursor.take().unwrap_or_else(|| {
            focus
                .and_then(|(workspace, repo)| {
                    let matches = |entry: &Entry| match repo {
                        Some(repo) => archive_overview::in_repo(&entry.path, workspace, repo),
                        None => archive_overview::area(&entry.path) == workspace,
                    };
                    entries.iter().position(matches)
                })
                .unwrap_or_default()
        });

        // Keep what is on screen. Saving stops when the archive no longer matches it.
        let snapshots = overview
            .local
            .iter()
            .filter(|(area, files)| {
                area.as_str() != OTHER && files.iter().all(|file| file.change != Change::Unmerged)
            })
            .map(|(area, _)| {
                Ok((
                    area.as_str(),
                    archive_changes(archive, area, &profile.agents)?,
                ))
            })
            .collect::<Result<std::collections::BTreeMap<_, _>>>()?;
        let branch_snapshot = archive_changes(archive, "global", &profile.agents)?;
        // A diverged branch cannot be sent. Saving still protects the files.
        let sends = overview.branch.is_some() && !overview.diverged();
        let can_send = overview
            .branch
            .as_ref()
            .filter(|branch| branch.ahead > 0 && branch.behind == 0)
            .filter(|_| branch_snapshot.push_stamp.is_some());
        let buttons = |index: usize| {
            let mut buttons = Vec::new();
            if let Some(entry) = entries.get(index)
                && snapshots.contains_key(entry.area.as_str())
            {
                let verb = if sends { "Save and send" } else { "Save" };
                let mut button = Button::new("w", format!("{verb} {}", entry.area), Action::Save);
                button.recommended = true;
                buttons.push(button);
            }
            if let Some(branch) = can_send {
                let label = format!("Send {}", crate::report::plural(branch.ahead, "commit"));
                let mut button = Button::new("p", label, Action::Send);
                button.recommended = buttons.is_empty();
                buttons.push(button);
            }
            if overview.branch.is_some() {
                buttons.push(Button::new(
                    "f",
                    format!("Refresh from {}", overview.host()),
                    Action::Refresh,
                ));
            }
            buttons
        };
        let load = |index: usize| match entries[index].side {
            Side::Steps => alignment_steps(archive, &overview),
            _ => difference(archive, &entries[index]),
        };
        let view = Review {
            flow: &|columns| overview.flow(columns, style),
            items: &items,
            buttons: &buttons,
            load: &load,
        };
        let Some((action, index)) = changes::review(&view, &mut position, notice.take(), style)?
        else {
            return Ok(());
        };
        cursor = Some(position);
        let outcome = match action {
            Action::Refresh => {
                notice = Some(refresh(archive, config, overview.host(), style)?);
                continue;
            }
            Action::Save => {
                let area = &entries[index].area;
                let snapshot = &snapshots[area.as_str()];
                let files = overview.area_files(area);
                let mut panes = vec![Pane {
                    title: format!("Save {}", crate::report::plural(files.len(), "file")),
                    lines: files
                        .iter()
                        .map(|file| {
                            (
                                file.change.tone(),
                                format!("{} {}", file.change.mark(), file.path),
                            )
                        })
                        .collect(),
                }];
                let mut label = format!("Save {area}");
                if let Some(branch) = overview.branch.as_ref().filter(|_| sends) {
                    label = format!("Save {area} and send the archive");
                    panes.insert(0, sending(&overview, branch.ahead + 1));
                }
                let title = if sends { "Save and send" } else { "Save" };
                if !plan::confirm(title, &panes, &label, style)? {
                    continue;
                }
                if sends {
                    crate::save::reviewed_workspace(archive, area, snapshot, config, style)
                } else {
                    crate::save::reviewed_locally(archive, area, snapshot, config, style)
                }
            }
            Action::Send => {
                let ahead = overview.branch.as_ref().map_or(0, |branch| branch.ahead);
                if !plan::confirm(
                    "Send commits",
                    &[sending(&overview, ahead)],
                    "Send the archive",
                    style,
                )? {
                    continue;
                }
                crate::save::retry_push(archive, config, style, Some(("global", &branch_snapshot)))
            }
        };
        notice = Some(match outcome {
            Err(error) if error.code == 130 => return Err(error),
            Err(error) => (
                Style::warn,
                format!(
                    "{} {}",
                    style.warning_icon(),
                    crate::log::sanitize(&error.message)
                        .trim()
                        .trim_start_matches("✗ ")
                ),
            ),
            Ok(()) if sends => (
                Style::ok,
                format!(
                    "{} Archive push confirmed. Sync your other computer to receive it.",
                    style.ok_icon()
                ),
            ),
            Ok(()) => (
                Style::ok,
                format!("{} Saved on this computer.", style.ok_icon()),
            ),
        });
    }
}

fn sending(overview: &Overview, commits: usize) -> Pane {
    let host = overview.host();
    Pane {
        title: format!(
            "Send {} to {host}",
            crate::report::plural(commits, "commit")
        ),
        lines: vec![(
            Style::text,
            "Sends the entire archive branch, including earlier commits from other workspaces."
                .into(),
        )],
    }
}

fn alignment_steps(archive: &Path, overview: &Overview) -> Vec<Diff> {
    let command = |words: &str| {
        Diff::Note(format!(
            "   git -C {} {words}",
            crate::style::shell_path(archive)
        ))
    };
    let mut lines = Vec::new();
    let mut step = 0;
    let mut add = |text: String, lines: &mut Vec<Diff>| {
        step += 1;
        lines.push(Diff::Note(String::new()));
        lines.push(Diff::Note(format!("{step}. {text}")));
    };
    if overview.to_save() > 0 {
        add("Save the files listed on the left.".into(), &mut lines);
    }
    add(
        format!("Place your commits after those on {}:", overview.host()),
        &mut lines,
    );
    lines.push(command("pull --rebase"));
    let both = overview.both_sides();
    if !both.is_empty() {
        add(
            "Git may ask you to choose the text for the files changed on both sides:".into(),
            &mut lines,
        );
        lines.extend(both.iter().map(|path| Diff::Note(format!("   {path}"))));
        lines.push(Diff::Note("   To go back to where you started:".into()));
        lines.push(command("rebase --abort"));
    }
    add("Return here and send the archive.".into(), &mut lines);
    lines
}

/// Updates the last known remote state. Files and commits on this computer stay as they are.
pub(crate) fn refresh(
    archive: &Path,
    config: &config::Config,
    host: &str,
    style: &Style,
) -> Result<Line> {
    let git = Repository::new(archive);
    if !git.has_upstream()? {
        return Ok((
            Style::warn,
            format!("{} No remote configured", style.warning_icon()),
        ));
    }
    let cancel = crate::cancellation::Cancellation::new()?;
    let screen = crate::picker::ScanBrowser::open(
        "Refresh",
        "Reads the archive remote. Your files stay as they are.".into(),
        style,
        true,
    )?;
    screen.progress().phase(format!("Contacting {host}"));
    let outcome = crate::archive::lock(archive).and_then(|_lock| {
        git.fetch_archive(config.get("fetch_timeout").parse().unwrap_or(30), &cancel)
    });
    drop(screen);
    Ok(match outcome {
        Ok(true) => (
            Style::ok,
            format!("{} Refreshed from {host}", style.ok_icon()),
        ),
        Err(error) if error.code == 130 => (Style::warn, "Refresh canceled".into()),
        Err(error) if !error.message.is_empty() => (
            Style::warn,
            format!("{} {}", style.warning_icon(), error.message),
        ),
        _ => (
            Style::warn,
            format!(
                "{} Refresh failed. Check network and SSH key. Showing the previous state.",
                style.warning_icon()
            ),
        ),
    })
}
