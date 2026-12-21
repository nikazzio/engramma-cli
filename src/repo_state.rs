use crate::{Result, git::Repository};

fn plural(count: usize, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

pub(crate) struct RepoDetail {
    pub(crate) message: String,
    pub(crate) git_command: String,
}

pub(crate) fn repo_details(git: &Repository<'_>) -> Result<Vec<RepoDetail>> {
    let mut details = Vec::new();
    let changed = git.changed_files()?;
    if changed > 0 {
        details.push(RepoDetail {
            message: plural(changed, "uncommitted file"),
            git_command: "status --short".into(),
        });
    }
    if let Some(stashes) = git.probe(&["stash", "list", "--format=%gd"])? {
        let count = stashes.iter().filter(|&&byte| byte == b'\n').count();
        if count > 0 {
            details.push(RepoDetail {
                message: format!("{count} stash only on this computer"),
                git_command: "stash list".into(),
            });
        }
    }
    if git.probe(&["symbolic-ref", "-q", "HEAD"])?.is_none()
        && git
            .probe(&[
                "rev-list",
                "--max-count=1",
                "HEAD",
                "--not",
                "--branches",
                "--remotes",
            ])?
            .is_some_and(|commits| !commits.is_empty())
    {
        details.push(RepoDetail {
            message: "detached HEAD: commits without a local or remote branch in the Git references of this computer".into(),
            git_command: "log --oneline HEAD --not --branches --remotes".into(),
        });
    }
    let refs = git
        .probe(&[
            "for-each-ref",
            "--format=%(refname:lstrip=2)|%(upstream)|%(upstream:track,nobracket)",
            "refs/heads/",
        ])?
        .unwrap_or_default();
    for line in String::from_utf8_lossy(&refs).lines() {
        let mut fields = line.splitn(3, '|');
        let (Some(branch), Some(upstream), Some(track)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let reference = format!("refs/heads/{branch}");
        let git_command = || {
            format!(
                "log --oneline {} --not --remotes",
                crate::style::shell_quote(&reference)
            )
        };
        if upstream.is_empty() || track == "gone" {
            if git
                .probe(&[
                    "rev-list",
                    "--max-count=1",
                    &reference,
                    "--not",
                    "--remotes",
                ])?
                .is_some_and(|commits| !commits.is_empty())
            {
                let message = if upstream.is_empty() {
                    format!(
                        "branch {branch} is local only, never pushed according to the Git references of this computer"
                    )
                } else {
                    format!("branch {branch}: upstream gone; commits only on this computer")
                };
                details.push(RepoDetail {
                    message,
                    git_command: git_command(),
                });
            }
        } else if let Some(count) = track
            .split_once("ahead ")
            .and_then(|(_, tail)| tail.split([',', ' ']).next())
            .and_then(|text| text.parse().ok())
        {
            details.push(RepoDetail {
                message: format!(
                    "branch {branch}: {} not pushed according to the Git references of this computer",
                    plural(count, "commit")
                ),
                git_command: git_command(),
            });
        }
    }
    Ok(details)
}
