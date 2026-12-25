use crate::{
    Result,
    config::Config,
    git::Repository,
    repository_sync::{finished, git_text},
    style::{shell_path, shell_quote},
    workspace_checks::{Audit, Status},
};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, BufRead, IsTerminal, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::Stdio,
};

pub(crate) struct Branch {
    repo: String,
    path: PathBuf,
    name: String,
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
            "--format=%(refname:lstrip=2)",
            "refs/heads/",
        ],
    )?
    .unwrap_or_default();
    let mut list = Vec::new();
    for branch in names.lines() {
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
        list.push(Branch {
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

pub(crate) fn needs_prompt(
    branches: &[Branch],
    config: &Config,
    requested: bool,
    non_interactive: bool,
) -> bool {
    !requested && can_prompt(config, non_interactive) && branches.iter().any(|branch| branch.pushed)
}

pub(crate) fn apply(
    audit: &mut Audit,
    branches: &[Branch],
    config: &Config,
    requested: bool,
    non_interactive: bool,
    style: &crate::style::Style,
) -> Result<usize> {
    if audit.stopped() {
        return Ok(0);
    }
    let mut candidates: BTreeMap<&str, Vec<&Branch>> = BTreeMap::new();
    for branch in branches {
        if branch.pushed {
            candidates.entry(&branch.repo).or_default().push(branch);
        } else {
            let name = &branch.name;
            let path = shell_path(&branch.path);
            let quoted = shell_quote(name);
            audit.notice(None, Status::Warning, format!("{} left {name}: commits not on the remote · git -C {path} log --oneline {quoted} --not --remotes=origin lists the commits of {name} that are on no branch of origin", branch.repo));
            audit.notice(Some(&branch.repo), Status::Info, &branch.shown);
        }
    }
    if candidates.is_empty() || audit.stopped() {
        return Ok(0);
    }
    let interactive = can_prompt(config, non_interactive);
    let choices = if requested {
        candidates.values().flatten().copied().collect::<Vec<_>>()
    } else if interactive && crate::picker::in_app() {
        let mut selected = Vec::new();
        for (repo, branches) in candidates {
            if audit.stopped() {
                return Ok(0);
            }
            let labels = branches
                .iter()
                .map(|branch| branch.shown.clone())
                .collect::<Vec<_>>();
            let chosen = crate::picker::choose_many(
                &format!("Local branches › {repo}"),
                "Finished branches, their commits are on the remote",
                &labels,
                &[],
                style,
            )?;
            if let Some(indices) = chosen
                && !indices.is_empty()
            {
                let targets = indices
                    .iter()
                    .map(|index| branches[*index])
                    .collect::<Vec<_>>();
                let effects = [crate::picker::Pane {
                    title: format!("Delete from {repo} on this computer"),
                    lines: targets
                        .iter()
                        .map(|branch| {
                            (
                                crate::style::Style::text as crate::picker::TextStyle,
                                branch.shown.clone(),
                            )
                        })
                        .collect(),
                }];
                if crate::picker::plan::confirm(
                    "Confirm branch cleanup",
                    &effects,
                    "Delete local branches",
                    style,
                )? {
                    selected.extend(targets);
                }
            }
        }
        selected
    } else if interactive {
        for branch in candidates.values().flatten() {
            println!("   {}: {}", branch.repo, branch.shown);
        }
        let list = candidates
            .iter()
            .map(|(repo, branches)| format!("{repo}: {}", names(branches)))
            .collect::<Vec<_>>()
            .join(" · ");
        let mut tty = io::BufReader::new(
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open("/dev/tty")?,
        );
        match answer(&mut tty, &format!("Delete these local branches, their commits are on the remote: {list}? [y] yes · [n] no · [c] choose per repo"))?.as_str() {
            "y" | "yes" => candidates.values().flatten().copied().collect(),
            "c" => {
                let mut selected = Vec::new();
                for (repo, branches) in candidates {
                    if audit.stopped() {
                        return Ok(0);
                    }
                    if matches!(answer(&mut tty, &format!("{repo}: delete the local branches {}? [y/N]", names(&branches)))?.as_str(), "y" | "yes") {
                        selected.extend(branches);
                    }
                }
                selected
            }
            _ => Vec::new(),
        }
    } else {
        let count: usize = candidates.values().map(Vec::len).sum();
        let (noun, pronoun) = if count == 1 {
            ("branch", "it")
        } else {
            ("branches", "them")
        };
        audit.notice(
            None,
            Status::Info,
            format!(
                "{count} {noun} left: eng sync {} --prune deletes {pronoun}",
                audit.name
            ),
        );
        return Ok(0);
    };
    let mut deleted = 0;
    for choice in choices {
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
                    choice.repo, choice.name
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
                format!("{}: local branch {} deleted", choice.repo, choice.name),
            );
        } else {
            audit.notice(
                None,
                Status::Warning,
                format!(
                    "{} git branch -D {} failed (checked out in another worktree?)",
                    choice.repo, choice.name
                ),
            );
        }
    }
    Ok(deleted)
}

fn names(branches: &[&Branch]) -> String {
    branches
        .iter()
        .map(|branch| branch.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn answer(tty: &mut io::BufReader<fs::File>, prompt: &str) -> io::Result<String> {
    write!(tty.get_mut(), "   {prompt} ")?;
    tty.get_mut().flush()?;
    while tty.buffer().is_empty() {
        if crate::cancellation::interrupted() {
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
