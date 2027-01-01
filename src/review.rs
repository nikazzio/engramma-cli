mod screen;
use crate::{
    Error, Result,
    archive_overview::{self, Change, File, Overview},
    config::{self, AgentProfile},
    git::Repository,
    picker::{
        Line, Pane,
        changes::{self, Diff},
        findings::{self, Report},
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
    /// Resolve the exact commit approved by the user, even if a later fetch moves the ref.
    pub(crate) fn receive_target(&self, git: &Repository<'_>) -> Result<String> {
        let changed =
            || Error::fail("Archive changed. Nothing received. Review the updated preview.");
        let history = self.history.as_ref().ok_or_else(changed)?;
        if self.head.as_ref() != Some(&git.read(&["rev-parse", "HEAD"])?)
            || history.upstream != git.read(&["rev-parse", "@{upstream}"])?
        {
            return Err(changed());
        }
        Ok(String::from_utf8_lossy(&history.upstream).trim().to_owned())
    }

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
    if workspace == "shared" {
        args.extend(crate::archive::SHARED_PATHS);
    } else {
        args.push(&workspace_path);
    }
    if workspace != "shared" && !agents.claude_memory {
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
    changes.contents = Some(contents(dir, area, agents.claude_memory)?);
    Ok(changes)
}

/// The shared files as a sync would save them now. Empty without a Git archive.
pub(crate) fn shared_contents(dir: &Path) -> Result<Vec<u8>> {
    if Repository::new(dir).root()?.as_deref() != Some(dir) {
        return Ok(Vec::new());
    }
    contents(dir, "shared", true)
}

fn area_paths(area: &str) -> Vec<String> {
    if area == "shared" {
        crate::archive::SHARED_PATHS.map(str::to_owned).to_vec()
    } else {
        vec![format!("workspaces/{area}")]
    }
}

/// Stages the area in a temporary index and lists the resulting files. Git
/// applies the same filters as a real save. The archive repository stays as it is.
fn contents(dir: &Path, area: &str, claude_memory: bool) -> Result<Vec<u8>> {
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
        if area != "shared" && !claude_memory {
            args.push(&excluded);
        }
        run(&args)?;
    }
    let tree = run(&["write-tree"])?;
    let files = run(&["ls-tree", "-r", "-z", String::from_utf8_lossy(&tree).trim()])?;
    Ok(area_entries(&files, area, claude_memory))
}

fn area_entries(listing: &[u8], area: &str, claude_memory: bool) -> Vec<u8> {
    let memory = format!("workspaces/{area}/memory/");
    let roots = area_paths(area);
    listing
        .split_inclusive(|byte| *byte == 0)
        .filter(|record| {
            let path = record
                .iter()
                .position(|byte| *byte == b'\t')
                .map_or(&[][..], |tab| &record[tab + 1..]);
            roots.iter().any(|root| {
                path.strip_prefix(root.as_bytes())
                    .is_some_and(|rest| matches!(rest.first(), None | Some(b'/' | 0)))
            }) && (claude_memory || !path.starts_with(memory.as_bytes()))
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
    Ok(changes.contents.as_deref()
        == Some(area_entries(&listing, area, agents.claude_memory).as_slice()))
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
    WholeArchive,
    SaveAndSend,
    Save,
    /// Every part of the archive, each in its own commit.
    SaveEverything,
    Send,
    Receive,
    Refresh,
}

#[derive(Clone, Copy)]
enum Side {
    Local { untracked: bool },
    Outgoing,
    Incoming,
}

struct Entry {
    side: Side,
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
    }
    // With --no-index Git exits with 1 when it finds a difference.
    match git.command(&args).env("GIT_OPTIONAL_LOCKS", "0").output() {
        Ok(output) if output.status.code().is_some_and(|code| code <= 1) => {
            changes::parse(&String::from_utf8_lossy(&output.stdout))
        }
        _ => vec![Diff::Note("Git could not read this difference.".into())],
    }
}

/// Offer actions for the selected group. Whole-branch operations need an explicit archive view.
pub(crate) fn app(
    archive: &Path,
    focus: Option<(&str, Option<&str>)>,
    tree: &crate::picker::board::Tree,
    config: &config::Config,
    style: &Style,
) -> Result<()> {
    let _scope = crate::picker::scope("Archive actions", None, None);
    let mut current_tree = tree.clone();
    let mut focus = focus.filter(|(name, _)| !name.is_empty());
    let mut cursor = 0;
    let mut notice: Option<Line> = None;
    let mut last: Option<(Line, String)> = None;
    loop {
        if notice.is_some() {
            crate::app::refresh_tree(
                &mut current_tree,
                archive,
                config,
                style,
                &Default::default(),
            );
        }
        let tree = &current_tree;
        let profile = crate::profile::ComputerProfile::load(archive, config, style)?;
        // Take the snapshots before listing the files. Whatever changes from here
        // on makes the save stop, so nothing unseen can be committed.
        let snapshots = Overview::load(archive, profile.agents.claude_memory)?
            .savable()
            .filter(|(_, files)| files.iter().all(|file| file.change != Change::Unmerged))
            .map(|(area, _)| Ok((area.to_owned(), snapshot(archive, area, &profile.agents)?)))
            .collect::<Result<std::collections::BTreeMap<_, _>>>()?;
        let branch_snapshot = archive_changes(archive, "shared", &profile.agents)?;
        let overview = Overview::load(archive, profile.agents.claude_memory)?;
        let matches = |path: &str| match focus {
            Some((workspace, Some(repo))) => archive_overview::in_repo(path, workspace, repo),
            Some((workspace, None)) => archive_overview::area(path) == workspace,
            None => true,
        };
        // A save commits an entire area. Never offer it over a partial review.
        let partial = focus.is_some_and(|(workspace, _)| {
            overview
                .area_files(workspace)
                .iter()
                .any(|file| !matches(&file.path))
        });
        let host = overview.host();
        use crate::picker::board::ArchiveSelection;
        use crate::report::plural;
        // A branch finding must not default to the first unsaved area.
        let area = focus
            .map(|(name, _)| name)
            .or_else(|| match &tree.archive_selection {
                Some(ArchiveSelection::Branch) => None,
                Some(ArchiveSelection::Area(name)) => Some(name.as_str()),
                None => snapshots.keys().next().map(String::as_str),
            });
        let mut rows = Vec::new();
        let branch = overview.branch.as_ref();
        let can_push = branch_snapshot.push_stamp.is_some();
        let send_all = can_push && branch.is_some_and(|b| b.behind == 0);
        let selected = area.filter(|name| !partial && snapshots.contains_key(*name));
        if let Some(name) = selected {
            rows.push(screen::save(&overview, Some(name), false, style));
        }
        if let Some((workspace, repo)) = focus {
            let target = repo.map_or_else(
                || workspace.to_owned(),
                |repo| format!("{workspace}/{repo}"),
            );
            let has_files = overview
                .area_files(workspace)
                .iter()
                .any(|file| matches(&file.path));
            let reason = if partial && has_files {
                "A save would include other files in this workspace."
            } else if selected.is_none() {
                "No files available to save for this selection."
            } else {
                "Sending and receiving affect the entire archive."
            };
            rows.push(screen::row(
                Action::WholeArchive,
                "Open whole archive".into(),
                vec![Pane {
                    title: target,
                    lines: vec![
                        (Style::text, reason.into()),
                        (
                            Style::dim,
                            "Opens all archive actions without changing files.".into(),
                        ),
                    ],
                }],
                style,
            ));
        } else {
            if let Some(b) = branch
                && !overview.diverged()
                && selected.is_none()
            {
                if b.ahead > 0 && can_push {
                    rows.push(screen::row(
                        Action::Send,
                        format!("Send {}", plural(b.ahead, "saved commit")),
                        vec![sending("", &overview, b.ahead)],
                        style,
                    ));
                } else if b.behind > 0
                    && branch_snapshot.history.as_ref().is_some_and(|history| {
                        history.behind == b.behind as u64 && history.ahead == 0
                    })
                {
                    let effects = Pane {
                        title: format!("Receive from {host}"),
                        lines: vec![(Style::text, "Updates the whole archive, including linked notes and rules. Project code stays unchanged.".into())],
                    };
                    rows.push(screen::row(
                        Action::Receive,
                        format!("Receive {}", plural(b.behind, "commit")),
                        vec![effects],
                        style,
                    ));
                }
            }
            if !snapshots.is_empty()
                && snapshots.len() == overview.savable().count()
                && (send_all || snapshots.len() > 1 || selected.is_none())
            {
                let single = selected.filter(|_| snapshots.len() == 1);
                rows.push(screen::save(&overview, single, send_all, style));
            }
        }
        if branch.is_some() {
            rows.push(screen::row(
                Action::Refresh,
                "Refresh".into(),
                vec![Pane {
                    title: format!("Check {host} for new commits"),
                    lines: vec![(
                        Style::text,
                        "Updates remote counts. Leaves local files unchanged.".into(),
                    )],
                }],
                style,
            ));
        }
        if overview.diverged() && focus.is_none() {
            let lines = alignment_steps(archive, &overview);
            for row in &mut rows {
                row.panes.push(Pane {
                    title: "Sending paused · Both sides have new commits".into(),
                    lines: lines.clone(),
                });
            }
        }
        if let Some((line, log)) = &last {
            rows.push(crate::picker::Finding {
                group: "Last operation".into(),
                mark: (Style::dim, style.preview().into()),
                label: "Read the log".into(),
                attention: false,
                panes: vec![Pane {
                    title: line.1.clone(),
                    lines: log
                        .lines()
                        .map(|text| (Style::text as crate::picker::TextStyle, text.into()))
                        .collect(),
                }],
                buttons: Vec::new(),
                choices: Vec::new(),
            });
        }
        let summary = notice.take().unwrap_or_else(|| {
            if overview.diverged() {
                (Style::warn, "Diverged · Sending is paused.".into())
            } else if rows.is_empty() {
                (
                    Style::dim,
                    "No available actions. No remote configured.".into(),
                )
            } else if overview.to_save() == 0 && branch.is_some_and(|b| b.ahead + b.behind == 0) {
                (Style::ok, "Everything is saved and sent.".into())
            } else {
                (
                    Style::dim,
                    "Preview · Select an action to see its effects.".into(),
                )
            }
        });
        let report = Report {
            title: "Archive actions",
            summary,
            findings: rows,
            decision: Vec::new(),
            choosing: false,
        };
        let Some(action) = findings::reopen(&report, &mut cursor, style, tree)? else {
            return Ok(());
        };
        let row = &report.findings[cursor];
        match action {
            Action::WholeArchive => {
                focus = None;
                cursor = 0;
                continue;
            }
            Action::Refresh => {
                notice = Some(crate::receive::app(archive, config, host, None, style)?);
                continue;
            }
            _ if !plan::archive(tree, &row.label, &row.panes, style)? => continue,
            _ => {}
        }
        if matches!(action, Action::Receive) {
            let line = crate::receive::app(archive, config, host, Some(&branch_snapshot), style)?;
            last = crate::log::latest().map(|log| (line.clone(), log));
            notice = Some(line);
            continue;
        }
        let screen = crate::picker::ScanBrowser::with_tree(
            "Archive actions",
            row.label.clone(),
            style,
            true,
            Some(tree.clone()),
        )?;
        let outcome = match action {
            Action::SaveAndSend | Action::Save => {
                let area = selected.expect("a scoped save has a reviewed group");
                let save = if matches!(action, Action::SaveAndSend) {
                    crate::save::reviewed_workspace
                } else {
                    crate::save::reviewed_locally
                };
                save(archive, area, &snapshots[area], config, style)
            }
            Action::SaveEverything => {
                let reviewed = snapshots
                    .iter()
                    .map(|(area, changes)| (area.as_str(), changes))
                    .collect();
                crate::save::reviewed_everything(archive, &reviewed, send_all, config, style)
            }
            Action::Send => {
                crate::save::retry_push(archive, config, style, Some(("shared", &branch_snapshot)))
            }
            _ => unreachable!(),
        };
        drop(screen);
        let committed = !matches!(action, Action::Send)
            && Repository::new(archive).probe(&["rev-parse", "HEAD"])? != branch_snapshot.head;
        let sent = send_all;
        let line = screen::result(action, outcome, committed, sent, host, style);
        last = crate::log::latest().map(|log| (line.clone(), log));
        notice = Some(line);
    }
}

fn saving(files: &[&File]) -> Pane {
    let lines = files
        .iter()
        .map(|file| {
            (
                file.change.tone(),
                format!(
                    "{} {}",
                    file.change.mark(),
                    crate::log::sanitize(&file.path)
                ),
            )
        })
        .collect::<Vec<Line>>();
    Pane {
        title: format!(
            "Save on this computer · {}",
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
            "This sends all pending archive commits across workspaces. Project code stays local."
                .into(),
        )],
    }
}

fn alignment_steps(archive: &Path, overview: &Overview) -> Vec<Line> {
    let note = |text| (Style::text as crate::picker::TextStyle, text);
    let command = |words: &str| {
        note(format!(
            "   git -C {} {words}",
            crate::style::shell_path(archive)
        ))
    };
    let mut lines = Vec::new();
    let mut step = 0;
    let mut add = |text: String, lines: &mut Vec<Line>| {
        step += 1;
        lines.push(note(String::new()));
        lines.push(note(format!("{step}. {text}")));
    };
    if overview.to_save() > 0 {
        add(
            "Save pending files locally. They stay on this computer.".into(),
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
        lines.extend(both.iter().map(|path| note(format!("   {path}"))));
        lines.push(note("   To go back to where you started:".into()));
        lines.push(command("rebase --abort"));
    }
    add("Return here and send the archive.".into(), &mut lines);
    lines
}
