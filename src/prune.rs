use crate::{
    Result,
    config::Config,
    git::Repository,
    repository_sync::{finished, git_text},
    style::{Style, shell_path, shell_quote},
    workspace_checks::{Audit, AuditScope, Status},
};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, BufRead, IsTerminal, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// A local branch whose work is finished.
pub(crate) struct Branch {
    /// `workspace/repository`, for a question that covers more than one.
    place: String,
    repo: String,
    path: PathBuf,
    name: String,
    changed: SystemTime,
    reason: String,
    shown: String,
    pushed: bool,
}

pub(crate) fn collect(
    audit: &mut Audit,
    repo: &str,
    path: &Path,
    default: &str,
) -> Result<Vec<Branch>> {
    let git = Repository::new(path);
    let remote_head = git_text(
        &git,
        &["symbolic-ref", "-q", "--short", "refs/remotes/origin/HEAD"],
    )?;
    let names = git_text(
        &git,
        &[
            "for-each-ref",
            // Git never deletes a branch that is open in a folder.
            "--format=%(if)%(worktreepath)%(then)%(else)%(refname:lstrip=2)%(end)",
            "refs/heads/",
        ],
    )?
    .unwrap_or_default();
    let mut list = Vec::new();
    for branch in names.lines().filter(|name| !name.is_empty()) {
        if matches!(branch, "main" | "master" | "develop")
            || branch == default
            || remote_head
                .as_deref()
                .and_then(|head| head.strip_prefix("origin/"))
                == Some(branch)
            || !finished(&git, branch, default)?
        {
            continue;
        }
        let local = format!("refs/heads/{branch}");
        let merged = git
            .probe(&[
                "merge-base",
                "--is-ancestor",
                &local,
                &format!("refs/remotes/origin/{default}"),
            ])?
            .is_some();
        let reason = if merged {
            format!("merged into {default}")
        } else {
            "removed from the remote".into()
        };
        let details = git_text(
            &git,
            &["log", "-1", "--format=%ad %s", "--date=short", &local],
        )?
        .unwrap_or_default();
        let pushed = published(&git, &local)?;
        let suffix = if pushed {
            ""
        } else {
            " · commits not on the remote"
        };
        audit.notice(
            Some(repo),
            Status::Fine,
            format!("{branch} {details} · {reason}{suffix}"),
        );
        let changed = git_text(&git, &["log", "-1", "--format=%ct", &local])?
            .and_then(|seconds| seconds.parse().ok())
            .map_or(UNIX_EPOCH, |seconds| {
                UNIX_EPOCH + Duration::from_secs(seconds)
            });
        list.push(Branch {
            place: format!("{}/{repo}", audit.name),
            changed,
            reason: reason.clone(),
            repo: repo.into(),
            path: path.to_owned(),
            name: branch.into(),
            shown: format!("{branch} {details} · {reason}{suffix}"),
            pushed,
        });
    }
    Ok(list)
}

fn published(git: &Repository<'_>, name: &str) -> Result<bool> {
    Ok(git_text(
        git,
        &[
            "for-each-ref",
            "--count=1",
            "--contains",
            name,
            "refs/remotes/origin/",
        ],
    )?
    .is_some_and(|text| !text.is_empty()))
}

fn can_prompt(config: &Config, non_interactive: bool) -> bool {
    !non_interactive
        && config.get("prune") != "never"
        && io::stdin().is_terminal()
        && io::stdout().is_terminal()
}

/// Deletes the branches of one workspace when `--prune` asks for it. Returns how
/// many are gone and those to ask about when every workspace is done.
pub(crate) fn settle(
    audit: &mut Audit,
    branches: Vec<Branch>,
    config: &Config,
    requested: bool,
    non_interactive: bool,
) -> Result<(usize, Vec<Branch>)> {
    let (candidates, unpushed): (Vec<_>, Vec<_>) =
        branches.into_iter().partition(|branch| branch.pushed);
    if audit.stopped() {
        return Ok((0, Vec::new()));
    }
    for branch in &unpushed {
        let name = &branch.name;
        let path = shell_path(&branch.path);
        let quoted = shell_quote(name);
        audit.notice(None, Status::Warning, format!("{} left {name}: commits not on the remote · git -C {path} log --oneline {quoted} --not --remotes=origin lists the commits of {name} that are on no branch of origin", branch.repo));
        audit.notice(Some(&branch.repo), Status::Info, &branch.shown);
    }
    if candidates.is_empty() || audit.stopped() {
        return Ok((0, Vec::new()));
    }
    if requested {
        let chosen = candidates.iter().collect::<Vec<_>>();
        return Ok((delete(audit, &chosen)?, Vec::new()));
    }
    if can_prompt(config, non_interactive) {
        return Ok((0, candidates));
    }
    let (count, pronoun) = (
        count(candidates.len()),
        if candidates.len() == 1 { "it" } else { "them" },
    );
    let message = format!(
        "{count} left: eng sync {} --prune deletes {pronoun}",
        audit.name
    );
    audit.notice(None, Status::Info, message);
    Ok((0, Vec::new()))
}

fn count(branches: usize) -> String {
    format!(
        "{branches} {}",
        if branches == 1 { "branch" } else { "branches" }
    )
}

const SAFE: &str = "Their commits are on the remote: deleting them here loses nothing.";

/// One question for the whole run. A screen lists the branches to choose; the shell
/// first lists them and accepts one answer for all.
pub(crate) fn ask<'a>(
    branches: &'a [Branch],
    screen: bool,
    style: &Style,
    width: usize,
) -> Result<Vec<&'a Branch>> {
    if screen {
        return choose(branches, style);
    }
    crate::report::section("FINISHED BRANCHES", style, width);
    for line in listed(branches, style) {
        println!("{line}");
    }
    println!("\n   {}", style.dim(SAFE));
    let mut tty = io::BufReader::new(
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/tty")?,
    );
    let these = if branches.len() == 1 {
        "this branch".into()
    } else {
        format!("these {}", count(branches.len()))
    };
    let question = style.title(&format!("Delete {these}?"));
    // A narrow window has no room for the question and its answers.
    let gap = if width < 64 { "\n   " } else { "  " };
    let prompt = format!(
        "{question}{gap}{} yes · {} no · {} choose",
        style.command("[y]"),
        style.command("[n]"),
        style.command("[c]")
    );
    Ok(match answer(&mut tty, &prompt)?.as_str() {
        "y" | "yes" => branches.iter().collect(),
        "c" => {
            drop(tty);
            choose(branches, style)?
        }
        _ => Vec::new(),
    })
}

/// The branches by repository, each with the age of its last commit.
fn listed(branches: &[Branch], style: &Style) -> Vec<String> {
    let mut groups: BTreeMap<(&str, &str), Vec<&Branch>> = BTreeMap::new();
    for branch in branches {
        groups
            .entry((&branch.place, &branch.reason))
            .or_default()
            .push(branch);
    }
    let longest = longest_name(branches);
    let (middle, last) = if style.ascii_icons() {
        ("|-", "`-")
    } else {
        ("├─", "└─")
    };
    let mut lines = Vec::new();
    for ((place, reason), group) in groups {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(format!(
            "   {}  {}",
            style.repo(place),
            style.text(&format!("{} {reason}", count(group.len())))
        ));
        for (index, branch) in group.iter().enumerate() {
            let mark = if index + 1 == group.len() {
                last
            } else {
                middle
            };
            let name = format!("{:<longest$}", branch.name);
            lines.push(format!(
                "   {} {}  {}",
                style.rule(mark),
                style.text(&name),
                style.dim(&crate::status::age(branch.changed))
            ));
        }
    }
    lines
}

/// Column of the names. One very long name does not push the others away.
fn longest_name(branches: &[Branch]) -> usize {
    let lengths = branches.iter().map(|branch| branch.name.chars().count());
    lengths.max().unwrap_or_default().min(32)
}

/// Every branch starts selected. Nothing goes away before the confirmation, and
/// Cancel there goes back to the selection.
fn choose<'a>(branches: &'a [Branch], style: &Style) -> Result<Vec<&'a Branch>> {
    let place = branches.iter().map(|branch| branch.place.chars().count());
    let (place, name) = (place.max().unwrap_or_default(), longest_name(branches));
    let row = |branch: &Branch| {
        format!(
            "{:<place$}  {:<name$}  {} · {}",
            branch.place,
            branch.name,
            crate::status::age(branch.changed),
            branch.reason
        )
    };
    let labels = branches.iter().map(row).collect::<Vec<_>>();
    let mut marked = (0..branches.len()).collect::<Vec<_>>();
    loop {
        let Some(indices) =
            crate::picker::choose_many("Finished branches", SAFE, &labels, &marked, style)?
        else {
            return Ok(Vec::new());
        };
        if indices.is_empty() {
            return Ok(Vec::new());
        }
        marked = indices;
        let lines = marked.iter().map(|&index| {
            (
                Style::text as crate::picker::TextStyle,
                labels[index].clone(),
            )
        });
        let effects = [crate::picker::Pane {
            title: format!("Delete {} from this computer", count(marked.len())),
            lines: lines.collect(),
        }];
        if crate::picker::plan::confirm(
            "Confirm branch cleanup",
            &effects,
            "Delete local branches",
            style,
        )? {
            return Ok(marked.iter().map(|&index| &branches[index]).collect());
        }
    }
}

/// Section of the findings about the branches that a sync deletes.
pub(crate) const SECTION: &str = "finished branches";

/// Deletes only what is still on the remote at this moment.
pub(crate) fn delete(audit: &mut Audit, branches: &[&Branch]) -> Result<usize> {
    // The findings of a workspace already carry its name.
    let whole = audit.scope == AuditScope::Workspace;
    let place = |branch: &Branch| {
        if whole {
            branch.repo.clone()
        } else {
            branch.place.clone()
        }
    };
    let start = audit.items.len();
    let mut deleted = 0;
    for choice in branches {
        if audit.stopped() {
            break;
        }
        let git = Repository::new(&choice.path);
        let reference = format!("refs/heads/{}", choice.name);
        if !published(&git, &reference)? {
            audit.notice(
                None,
                Status::Warning,
                format!(
                    "{}: branch {} left, its commits are not on the remote",
                    place(choice),
                    choice.name
                ),
            );
        } else if audit.stopped() {
            break;
        } else if git
            .command(&["branch", "-D", "--", &choice.name])
            .process_group(0)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
        {
            deleted += 1;
            audit.notice(
                None,
                Status::Done,
                format!("{}: local branch {} deleted", place(choice), choice.name),
            );
        } else {
            audit.notice(
                None,
                Status::Warning,
                format!(
                    "{} git branch -D {} failed (checked out in another worktree?)",
                    place(choice),
                    choice.name
                ),
            );
        }
    }
    for item in &mut audit.items[start..] {
        item.section = Some(SECTION);
    }
    Ok(deleted)
}

fn answer(tty: &mut io::BufReader<fs::File>, prompt: &str) -> io::Result<String> {
    write!(tty.get_mut(), "   {prompt} ")?;
    tty.get_mut().flush()?;
    let _timer = crate::timing::input();
    while tty.buffer().is_empty() {
        if crate::cancellation::interrupted() {
            writeln!(tty.get_mut())?;
            return Ok(String::new());
        }
        let mut fds = [PollFd::new(tty.get_ref(), PollFlags::IN)];
        let timeout = Timespec {
            tv_sec: 0,
            tv_nsec: 100_000_000,
        };
        match poll(&mut fds, Some(&timeout)) {
            Ok(0) | Err(rustix::io::Errno::INTR) => continue,
            Ok(_) => break,
            Err(error) => return Err(error.into()),
        }
    }
    let mut response = String::new();
    tty.read_line(&mut response)?;
    Ok(response.trim().to_ascii_lowercase())
}
