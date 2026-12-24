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
    /// What a save would commit for the area. Set only when the user reviews it.
    contents: Option<Vec<u8>>,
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
        contents: None,
    })
}

/// Archive state with the exact contents shown to the user. Git status alone
/// stays the same when a modified file is edited again.
pub(crate) fn snapshot(dir: &Path, area: &str, agents: &AgentProfile) -> Result<ArchiveChanges> {
    let mut changes = archive_changes(dir, area, agents)?;
    changes.contents = Some(contents(dir, area, agents)?);
    Ok(changes)
}

fn area_paths(area: &str) -> Vec<String> {
    if area == "global" {
        vec!["global".into(), "skills".into()]
    } else {
        vec![format!("workspaces/{area}")]
    }
}

/// Stages the area in a temporary index and lists the resulting files. Git
/// applies the same filters as a real save. The archive repository stays as it is.
fn contents(dir: &Path, area: &str, agents: &AgentProfile) -> Result<Vec<u8>> {
    let git = Repository::new(dir);
    let git_path = |name: &str| -> Result<std::path::PathBuf> {
        use std::os::unix::ffi::OsStrExt;
        let output = git.read(&["rev-parse", "--path-format=absolute", "--git-path", name])?;
        Ok(std::ffi::OsStr::from_bytes(output.strip_suffix(b"\n").unwrap_or(&output)).into())
    };
    // The scratch copy holds private notes, so other local users must not read it.
    let scratch = tempfile::Builder::new()
        .prefix("engramma-review-")
        .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .tempdir()?;
    let index = scratch.path().join("index");
    let original = git_path("index")?;
    if original.exists() {
        std::fs::copy(original, &index)?;
    }
    let objects = scratch.path().join("objects");
    std::fs::create_dir(&objects)?;
    let run = |args: &[&str]| -> Result<Vec<u8>> {
        let output = git
            .command(args)
            .env("GIT_INDEX_FILE", &index)
            .env("GIT_OBJECT_DIRECTORY", &objects)
            .env("GIT_ALTERNATE_OBJECT_DIRECTORIES", git_path("objects")?)
            .output()?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(Error::fail(
                "The files to save could not be read. Run Check for details.",
            ))
        }
    };
    let excluded = format!(":(exclude,literal)workspaces/{area}/memory");
    for path in area_paths(area) {
        // Git rejects a path that matches no file.
        if run(&[
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            &path,
        ])?
        .is_empty()
        {
            continue;
        }
        let mut args = vec!["add", "-A", "--", &path];
        if area != "global" && !agents.claude_memory {
            args.push(&excluded);
        }
        run(&args)?;
    }
    let tree = run(&["write-tree"])?;
    let files = run(&["ls-tree", "-r", "-z", String::from_utf8_lossy(&tree).trim()])?;
    Ok(area_entries(&files, area, agents))
}

fn area_entries(listing: &[u8], area: &str, agents: &AgentProfile) -> Vec<u8> {
    let memory = format!("workspaces/{area}/memory/");
    let roots = area_paths(area)
        .into_iter()
        .map(|path| format!("{path}/"))
        .collect::<Vec<_>>();
    listing
        .split_inclusive(|byte| *byte == 0)
        .filter(|record| {
            let path = record
                .iter()
                .position(|byte| *byte == b'\t')
                .map_or(&[][..], |tab| &record[tab + 1..]);
            roots.iter().any(|root| path.starts_with(root.as_bytes()))
                && (agents.claude_memory || !path.starts_with(memory.as_bytes()))
        })
        .flatten()
        .copied()
        .collect()
}

/// An editor can still write between the last comparison and the commit.
pub(crate) fn committed_as_reviewed(
    dir: &Path,
    area: &str,
    agents: &AgentProfile,
    changes: &ArchiveChanges,
) -> Result<bool> {
    let listing = Repository::new(dir).read(&["ls-tree", "-r", "-z", "HEAD"])?;
    Ok(changes.contents.as_deref() == Some(area_entries(&listing, area, agents).as_slice()))
}

pub(crate) fn diff(
    dir: &Path,
    workspace: &str,
    agents: &AgentProfile,
    patch: bool,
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
    if patch {
        print_differences(dir, workspace, agents, style)?;
    }
    Ok(())
}

/// Files to save, send and receive, with their lines when requested.
pub(crate) fn diff_json(dir: &Path, area: &str, agents: &AgentProfile, patch: bool) -> Result<()> {
    let overview = Overview::load(dir, agents.claude_memory)?;
    let files = transfers(&overview, area)
        .into_iter()
        .map(|(action, side, file)| {
            let lines = patch.then(|| {
                let entry = Entry {
                    side,
                    area: area.into(),
                    path: file.path.clone(),
                };
                difference(dir, &entry)
                    .into_iter()
                    .map(|line| match line {
                        Diff::Same(old, new, text) => serde_json::json!({
                            "kind": "same", "old": old, "new": new, "text": text
                        }),
                        Diff::Removed(old, text) => serde_json::json!({
                            "kind": "removed", "old": old, "new": null, "text": text
                        }),
                        Diff::Added(new, text) => serde_json::json!({
                            "kind": "added", "old": null, "new": new, "text": text
                        }),
                        Diff::Gap => serde_json::json!({"kind": "gap"}),
                        Diff::Note(text) => serde_json::json!({"kind": "note", "text": text}),
                    })
                    .collect::<Vec<_>>()
            });
            serde_json::json!({
                "action": action,
                "path": file.path,
                "change": file.change.name(),
                "lines": lines,
            })
        })
        .collect::<Vec<_>>();
    let branch = overview.branch.as_ref();
    crate::output::report(
        "diff",
        serde_json::json!({
            "area": area,
            "to_send": branch.map(|branch| branch.ahead),
            "to_receive": branch.map(|branch| branch.behind),
            "refreshed": overview.fetched,
            "files": files,
        }),
        Ok(()),
    )
}

/// The files of the area to save. A push or a fast-forward covers the whole archive.
fn transfers<'a>(overview: &'a Overview, area: &str) -> Vec<(&'static str, Side, &'a File)> {
    let mut files: Vec<(&'static str, Side, &File)> = overview
        .area_files(area)
        .iter()
        .map(|file| {
            let side = Side::Local {
                untracked: file.untracked,
            };
            ("save", side, file)
        })
        .collect();
    if let Some(branch) = &overview.branch {
        files.extend(branch.outgoing.iter().map(|f| ("send", Side::Outgoing, f)));
        files.extend(
            branch
                .incoming
                .iter()
                .map(|f| ("receive", Side::Incoming, f)),
        );
    }
    files
}

/// The same differences that the app shows in the archive review.
fn print_differences(dir: &Path, area: &str, agents: &AgentProfile, style: &Style) -> Result<()> {
    let overview = Overview::load(dir, agents.claude_memory)?;
    for (label, side, file) in transfers(&overview, area) {
        let path = crate::log::sanitize(&file.path);
        println!(
            "\n  {} {}",
            style.title(&path),
            style.dim(&format!("({label})"))
        );
        let entry = Entry {
            side,
            area: area.into(),
            path: file.path.clone(),
        };
        for line in difference(dir, &entry) {
            // Notes can hold any bytes. Never let them drive the terminal.
            let clean = |text: &str| {
                text.chars()
                    .filter(|letter| !letter.is_control())
                    .collect::<String>()
            };
            println!(
                "  {}",
                match line {
                    Diff::Same(_, number, text) =>
                        style.text(&format!("{number:>4}   {}", clean(&text))),
                    Diff::Removed(number, text) =>
                        style.error(&format!("{number:>4} - {}", clean(&text))),
                    Diff::Added(number, text) =>
                        style.ok(&format!("{number:>4} + {}", clean(&text))),
                    Diff::Gap => style.rule("     ..."),
                    Diff::Note(text) => style.dim(&clean(&text)),
                }
            );
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Action {
    SaveAndSend,
    Save,
    Send,
    Receive,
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
    /// Log of the operation that just finished.
    Log,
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
        Side::Steps | Side::Log => return Vec::new(),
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
    let mut last: Option<(Line, String)> = None;
    loop {
        let profile = crate::profile::ComputerProfile::load(archive, config, style)?;
        // Take the snapshots before listing the files. Whatever changes from here
        // on makes the save stop, so nothing unseen can be committed.
        let snapshots = Overview::load(archive, profile.agents.claude_memory)?
            .local
            .iter()
            .filter(|(area, files)| {
                area.as_str() != OTHER && files.iter().all(|file| file.change != Change::Unmerged)
            })
            .map(|(area, _)| Ok((area.clone(), snapshot(archive, area, &profile.agents)?)))
            .collect::<Result<std::collections::BTreeMap<_, _>>>()?;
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
        if let Some(((tone, text), _)) = &last {
            items.push(Item {
                group: "Last operation".into(),
                mark: (*tone, style.preview().into()),
                label: "Read the log".into(),
                title: text.clone(),
                note: None,
            });
            entries.push(Entry {
                side: Side::Log,
                area: String::new(),
                path: String::new(),
            });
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

        let branch_snapshot = archive_changes(archive, "global", &profile.agents)?;
        // A diverged branch cannot be sent. Saving still protects the files.
        let host = overview.host();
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
                let area = &entry.area;
                if sends {
                    buttons.push(
                        Button::new("w", format!("Save {area} and send"), Action::SaveAndSend)
                            .suggested("only here for now"),
                    );
                }
                let local = Button::new("l", format!("Save {area} here only"), Action::Save);
                buttons.push(if sends {
                    local
                } else {
                    local.suggested("not saved yet")
                });
            }
            if let Some(branch) = &overview.branch
                && branch.behind > 0
                && !overview.diverged()
            {
                buttons.push(
                    Button::new("g", format!("Receive from {host}"), Action::Receive).suggested(
                        format!("{} waiting", crate::report::plural(branch.behind, "commit")),
                    ),
                );
            }
            if let Some(branch) = can_send {
                let label = format!(
                    "Send {}",
                    crate::report::plural(branch.ahead, "saved commit")
                );
                let send = Button::new("p", label, Action::Send);
                buttons.push(if buttons.is_empty() {
                    send.suggested(format!("not on {host} yet"))
                } else {
                    send
                });
            }
            if overview.branch.is_some() {
                buttons.push(Button::new("f", "Refresh state", Action::Refresh));
            }
            buttons
        };
        let load = |index: usize| match entries[index].side {
            Side::Steps => alignment_steps(archive, &overview),
            Side::Log => last
                .iter()
                .flat_map(|(_, log)| log.lines())
                .map(|line| Diff::Note(line.into()))
                .collect(),
            _ => difference(archive, &entries[index]),
        };
        let view = Review {
            title: "Archive",
            hint: "Compare the files, then choose what to save, send or receive.",
            empty: "Everything is saved and sent",
            sides: ("Before", "Now"),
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
                notice = Some(crate::receive::app(archive, config, host, true, style)?);
                continue;
            }
            Action::Receive => {
                let count = overview.branch.as_ref().map_or(0, |branch| branch.behind);
                let effects = Pane {
                    title: format!(
                        "Receive {} from {host} · fast-forward",
                        crate::report::plural(count, "commit")
                    ),
                    lines: vec![
                        (
                            Style::text,
                            "Updates the whole archive on this computer. A part of it would leave the archive between two versions.".into(),
                        ),
                        (
                            Style::text,
                            "Project code stays as it is. Linked notes and rules change at once.".into(),
                        ),
                    ],
                };
                if !plan::confirm("Receive", &[effects], "Receive the archive", style)? {
                    continue;
                }
                let line = crate::receive::app(archive, config, host, false, style)?;
                last = crate::log::latest().map(|log| (line.clone(), log));
                notice = Some(line);
                continue;
            }
            Action::SaveAndSend | Action::Save => {
                let send = matches!(action, Action::SaveAndSend);
                let area = &entries[index].area;
                let files = overview.area_files(area);
                let mut panes = vec![saving(files)];
                let mut label = format!("Save {area} on this computer only");
                if send {
                    let ahead = overview.branch.as_ref().map_or(0, |branch| branch.ahead);
                    panes.push(sending("2. ", &overview, ahead + 1));
                    label = format!("Save {area} and send to {host}");
                } else {
                    panes.push(Pane {
                        title: format!("Nothing is sent to {host}"),
                        lines: vec![(
                            Style::text,
                            "The commit stays on this computer until you send it.".into(),
                        )],
                    });
                }
                let title = if send { "Save and send" } else { "Save here" };
                if !plan::confirm(title, &panes, &label, style)? {
                    continue;
                }
                let save = if send {
                    crate::save::reviewed_workspace
                } else {
                    crate::save::reviewed_locally
                };
                let screen = progress(title, format!("{area} · {host}"), style)?;
                let outcome = save(archive, area, &snapshots[area.as_str()], config, style);
                drop(screen);
                outcome
            }
            Action::Send => {
                let ahead = overview.branch.as_ref().map_or(0, |branch| branch.ahead);
                if !plan::confirm(
                    "Send commits",
                    &[sending("", &overview, ahead)],
                    &format!("Send to {host}"),
                    style,
                )? {
                    continue;
                }
                let screen = progress("Send commits", host.into(), style)?;
                let outcome = crate::save::retry_push(
                    archive,
                    config,
                    style,
                    Some(("global", &branch_snapshot)),
                );
                drop(screen);
                outcome
            }
        };
        let committed = !matches!(action, Action::Send)
            && Repository::new(archive).probe(&["rev-parse", "HEAD"])? != branch_snapshot.head;
        let line: Line = match outcome {
            Err(error) if error.code == 130 => (
                Style::warn,
                if committed {
                    format!(
                        "{} Interrupted. Saved on this computer. Refresh the state to see whether {host} received it.",
                        style.warning_icon()
                    )
                } else {
                    format!("{} Interrupted", style.warning_icon())
                },
            ),
            Err(error) => {
                let reason = crate::log::sanitize(&error.message);
                let reason = reason.trim().trim_start_matches("✗ ");
                (
                    Style::warn,
                    if committed {
                        format!(
                            "{} Saved on this computer, not sent to {host}. {reason}",
                            style.warning_icon()
                        )
                    } else {
                        format!("{} {reason}", style.warning_icon())
                    },
                )
            }
            Ok(()) => (
                Style::ok,
                match action {
                    Action::SaveAndSend => format!(
                        "{} Saved on this computer and sent to {host}.",
                        style.ok_icon()
                    ),
                    Action::Save => format!(
                        "{} Saved on this computer. Not sent to {host}.",
                        style.ok_icon()
                    ),
                    _ => format!("{} Sent to {host}.", style.ok_icon()),
                },
            ),
        };
        last = crate::log::latest().map(|log| (line.clone(), log));
        notice = Some(line);
    }
}

fn progress(
    title: &'static str,
    scope: String,
    style: &Style,
) -> Result<crate::picker::ScanBrowser> {
    crate::picker::ScanBrowser::open(title, scope, style, true)
}

fn saving(files: &[File]) -> Pane {
    const SHOWN: usize = 8;
    let mut lines = files
        .iter()
        .take(SHOWN)
        .map(|file| {
            (
                file.change.tone(),
                format!("{} {}", file.change.mark(), file.path),
            )
        })
        .collect::<Vec<Line>>();
    if files.len() > SHOWN {
        lines.push((Style::dim, format!("+ {} more", files.len() - SHOWN)));
    }
    Pane {
        title: format!(
            "1. Save on this computer · commit {}",
            crate::report::plural(files.len(), "file")
        ),
        lines,
    }
}

fn sending(step: &str, overview: &Overview, commits: usize) -> Pane {
    Pane {
        title: format!(
            "{step}Send to {} · push {}",
            overview.host(),
            crate::report::plural(commits, "commit")
        ),
        lines: vec![(
            Style::text,
            "A push delivers the whole archive branch, including commits from other workspaces."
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
        add(
            "Save the files listed on the left. They stay on this computer.".into(),
            &mut lines,
        );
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
