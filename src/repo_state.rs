use crate::{Result, git::Repository};

fn plural(count: usize, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

pub(crate) fn repo_details(git: &Repository<'_>) -> Result<Vec<String>> {
    let mut details = Vec::new();
    let changed = git.changed_files()?;
    if changed > 0 {
        details.push(plural(changed, "uncommitted file"));
    }
    if let Some(stashes) = git.probe(&["stash", "list", "--format=%gd"])? {
        let count = stashes.iter().filter(|&&byte| byte == b'\n').count();
        if count > 0 {
            details.push(format!("{count} stash only on this computer"));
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
        details.push("detached HEAD: commits without a local or remote branch in the Git references of this computer".into());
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
        if upstream.is_empty() || track == "gone" {
            if git
                .probe(&[
                    "rev-list",
                    "--max-count=1",
                    &format!("refs/heads/{branch}"),
                    "--not",
                    "--remotes",
                ])?
                .is_some_and(|commits| !commits.is_empty())
            {
                if upstream.is_empty() {
                    details.push(format!("branch {branch} is local only, never pushed according to the Git references of this computer"));
                } else {
                    details.push(format!(
                        "branch {branch}: upstream gone; commits only on this computer"
                    ));
                }
            }
        } else if let Some(count) = track
            .split_once("ahead ")
            .and_then(|(_, tail)| tail.split([',', ' ']).next())
            .and_then(|text| text.parse().ok())
        {
            details.push(format!(
                "branch {branch}: {} not pushed according to the Git references of this computer",
                plural(count, "commit")
            ));
        }
    }
    Ok(details)
}
