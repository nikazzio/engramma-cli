//! Read-only picture of the archive: this computer, its branch and the last known remote.
use crate::{
    Error, Result,
    git::Repository,
    picker::{Line, TextStyle},
    report::plural,
    style::Style,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    Added,
    Modified,
    Deleted,
    Unmerged,
}

impl Change {
    fn from_code(code: &str) -> Self {
        if matches!(code, "UU" | "AA" | "DD" | "AU" | "UA" | "UD" | "DU" | "U") {
            Self::Unmerged
        } else if code.contains('D') {
            Self::Deleted
        } else if code.contains('A') || code == "??" {
            Self::Added
        } else {
            Self::Modified
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Modified => "modified",
            Self::Deleted => "deleted",
            Self::Unmerged => "unmerged",
        }
    }

    pub(crate) fn mark(self) -> &'static str {
        match self {
            Self::Added => "+",
            Self::Modified => "~",
            Self::Deleted => "-",
            Self::Unmerged => "!",
        }
    }

    pub(crate) fn tone(self) -> TextStyle {
        match self {
            Self::Added => Style::ok,
            Self::Modified => Style::warn,
            Self::Deleted | Self::Unmerged => Style::error,
        }
    }
}

pub(crate) struct File {
    pub(crate) change: Change,
    pub(crate) path: String,
    pub(crate) untracked: bool,
}

pub(crate) struct Branch {
    /// GitHub when the remote is hosted there, otherwise a neutral name.
    pub(crate) host: &'static str,
    pub(crate) name: String,
    pub(crate) ahead: usize,
    pub(crate) behind: usize,
    pub(crate) outgoing: Vec<File>,
    pub(crate) incoming: Vec<File>,
}

pub(crate) struct Overview {
    /// Files to save by area: a workspace name, `shared`, or `other`.
    pub(crate) local: BTreeMap<String, Vec<File>>,
    pub(crate) branch: Option<Branch>,
    pub(crate) fetched: Option<String>,
}

/// Files outside workspaces and the shared configuration have no save command.
pub(crate) const OTHER: &str = "other";

pub(crate) fn area(path: &str) -> &str {
    if let Some((name, _)) = path
        .strip_prefix("workspaces/")
        .and_then(|path| path.split_once('/'))
    {
        name
    } else if crate::archive::shared_path(path) {
        "shared"
    } else {
        OTHER
    }
}

pub(crate) fn in_repo(path: &str, workspace: &str, repo: &str) -> bool {
    let Some(path) = path
        .strip_prefix("workspaces/")
        .and_then(|path| path.strip_prefix(workspace))
        .and_then(|path| path.strip_prefix('/'))
    else {
        return false;
    };
    path == format!("repo-notes/{repo}.md")
        || ["repo-files", "skills", "memory"]
            .iter()
            .any(|dir| path.starts_with(&format!("{dir}/{repo}/")))
}

fn name_status(git: &Repository<'_>, range: &str) -> Result<Vec<File>> {
    let output = git.read(&[
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--name-status",
        "--no-renames",
        "-z",
        range,
    ])?;
    let text = String::from_utf8_lossy(&output);
    let mut fields = text.split('\0');
    let mut files = Vec::new();
    while let (Some(code), Some(path)) = (fields.next(), fields.next()) {
        files.push(File {
            change: Change::from_code(code),
            path: path.into(),
            untracked: false,
        });
    }
    Ok(files)
}

/// A name from the archive becomes a Git path: only a valid one can.
fn savable(area: &str) -> bool {
    area != OTHER && (area == "shared" || crate::archive::valid_workspace(area))
}

impl Overview {
    /// Uses local Git data only. Never fetches.
    pub(crate) fn load(dir: &Path, claude_memory: bool) -> Result<Self> {
        let git = Repository::offline(dir);
        // Archives from before Git support have nothing to save or send.
        if git.root()?.is_none() {
            return Ok(Self {
                local: BTreeMap::new(),
                branch: None,
                fetched: None,
            });
        }
        let mut args = vec![
            "status",
            "--porcelain",
            "-z",
            "--no-renames",
            "--untracked-files=all",
            "--",
            ".",
        ];
        if !claude_memory {
            args.push(":(exclude,glob)workspaces/*/memory/**");
        }
        let output = git
            .probe(&args)?
            .ok_or_else(|| Error::fail("Archive status unavailable. Run Check for details."))?;
        let mut local = BTreeMap::<String, Vec<File>>::new();
        for record in String::from_utf8_lossy(&output).split('\0') {
            let (Some(code), Some(path)) = (record.get(..2), record.get(3..)) else {
                continue;
            };
            local.entry(area(path).into()).or_default().push(File {
                change: Change::from_code(code.trim()),
                path: path.into(),
                untracked: code == "??",
            });
        }
        let branch = if git.has_upstream()? {
            let name = git.read(&["rev-parse", "--abbrev-ref", "@{upstream}"])?;
            let name = String::from_utf8_lossy(&name).trim().to_owned();
            let remote = name.split_once('/').map_or("origin", |(remote, _)| remote);
            let url = git
                .probe(&["config", "--get", &format!("remote.{remote}.url")])?
                .unwrap_or_default();
            let ahead = git.commit_count("@{upstream}..HEAD")?;
            let behind = git.commit_count("HEAD..@{upstream}")?;
            let files = |count, range| {
                if count == 0 {
                    Ok(Vec::new())
                } else {
                    name_status(&git, range)
                }
            };
            Some(Branch {
                host: if String::from_utf8_lossy(&url).contains("github.com") {
                    "GitHub"
                } else {
                    "remote"
                },
                ahead,
                behind,
                outgoing: files(ahead, "@{upstream}...HEAD")?,
                incoming: files(behind, "HEAD...@{upstream}")?,
                name,
            })
        } else {
            None
        };
        Ok(Self {
            local,
            branch,
            fetched: crate::status::last_fetch(&git)?,
        })
    }

    pub(crate) fn to_save(&self) -> usize {
        self.local.values().map(Vec::len).sum()
    }

    /// The parts that `eng save` commits, with their files.
    pub(crate) fn savable(&self) -> impl Iterator<Item = (&str, &[File])> {
        self.local
            .iter()
            .filter(|(area, _)| savable(area))
            .map(|(area, files)| (area.as_str(), files.as_slice()))
    }

    /// Files that no `eng save` covers: outside the parts, or in a folder whose name
    /// is not one of a workspace.
    pub(crate) fn left_out(&self) -> usize {
        let areas = self.local.iter().filter(|(area, _)| !savable(area));
        areas.map(|(_, files)| files.len()).sum()
    }

    pub(crate) fn area_files(&self, area: &str) -> &[File] {
        self.local.get(area).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn host(&self) -> &'static str {
        self.branch.as_ref().map_or("remote", |branch| branch.host)
    }

    pub(crate) fn freshness(&self) -> String {
        self.fetched
            .as_ref()
            .map_or_else(|| "never refreshed".into(), |age| format!("as of {age}"))
    }

    pub(crate) fn diverged(&self) -> bool {
        self.branch
            .as_ref()
            .is_some_and(|branch| branch.ahead > 0 && branch.behind > 0)
    }

    /// Incoming files that also changed here, committed or not.
    pub(crate) fn both_sides(&self) -> BTreeSet<&str> {
        let Some(branch) = &self.branch else {
            return BTreeSet::new();
        };
        let here = branch
            .outgoing
            .iter()
            .chain(self.local.values().flatten())
            .map(|file| file.path.as_str())
            .collect::<BTreeSet<_>>();
        branch
            .incoming
            .iter()
            .map(|file| file.path.as_str())
            .filter(|path| here.contains(path))
            .collect()
    }

    pub(crate) fn badges(&self, style: &Style) -> Vec<Line> {
        let mut badges = counters(
            self.to_save(),
            self.branch.as_ref().map_or(0, |branch| branch.ahead),
            self.branch.as_ref().map_or(0, |branch| branch.behind),
            style,
        );
        if self.branch.is_none() {
            badges.push((Style::warn, format!("{} No remote", style.warning_icon())));
        } else if self.diverged() {
            badges.push((Style::warn, format!("{} Diverged", style.warning_icon())));
        } else if badges.is_empty() {
            badges.push((Style::ok, style.ok_icon().into()));
        }
        badges
    }

    /// The same three facts, in the same order, wherever the archive appears.
    pub(crate) fn summary(&self, style: &Style) -> Vec<Line> {
        let line = |count: usize, icon: &str, tone: TextStyle, text: String| {
            if count == 0 {
                (Style::dim as TextStyle, format!("{icon} {text}"))
            } else {
                (tone, format!("{icon} {text}"))
            }
        };
        let save = self.to_save();
        let mut lines = vec![line(
            save,
            style.present(),
            Style::warn,
            format!("{} to save here", plural(save, "file")),
        )];
        match &self.branch {
            Some(branch) => lines.extend([
                line(
                    branch.ahead,
                    style.ahead(),
                    Style::repo,
                    format!("{} to send", plural(branch.ahead, "commit")),
                ),
                line(
                    branch.behind,
                    style.behind(),
                    Style::cyan,
                    format!("{} to receive", plural(branch.behind, "commit")),
                ),
                (
                    Style::dim,
                    format!("  {} {}", branch.host, self.freshness()),
                ),
            ]),
            None => lines.push((
                Style::warn,
                format!("{} No remote configured", style.warning_icon()),
            )),
        }
        lines
    }

    /// Two rows with this computer on the left and the remote on the right.
    pub(crate) fn flow(&self, columns: usize, style: &Style) -> Vec<Vec<Line>> {
        let save = self.to_save();
        let here = format!("This computer  {} {save} to save", style.present());
        let pad = " ".repeat(here.chars().count());
        let tone: TextStyle = if save > 0 { Style::warn } else { Style::text };
        let Some(branch) = &self.branch else {
            return vec![
                vec![(tone, here)],
                vec![(
                    Style::warn,
                    "No remote configured. Changes stay on this computer.".into(),
                )],
            ];
        };
        if columns < 72 {
            return vec![
                vec![(tone, here)],
                vec![(
                    Style::text,
                    format!(
                        "{} {} {} · {} {} · {}",
                        branch.host,
                        style.ahead(),
                        branch.ahead,
                        style.behind(),
                        branch.behind,
                        self.freshness()
                    ),
                )],
            ];
        }
        let (send, receive) = if style.ascii_icons() {
            (
                format!("   --- ^ {:<3} -->   ", branch.ahead),
                format!("   <-- v {:<3} ---   ", branch.behind),
            )
        } else {
            (
                format!("   ─── ↑ {:<3} ──▶   ", branch.ahead),
                format!("   ◀── ↓ {:<3} ───   ", branch.behind),
            )
        };
        let active = |count, tone: TextStyle| if count > 0 { tone } else { Style::rule };
        vec![
            vec![
                (tone, here),
                (active(branch.ahead, Style::warn), send),
                (Style::text, format!("{}  {}", branch.host, branch.name)),
            ],
            vec![
                (Style::text, pad),
                (active(branch.behind, Style::cyan), receive),
                (Style::dim, self.freshness()),
            ],
        ]
    }
}

/// One vocabulary for repositories and the archive: changed, to send, to receive.
pub(crate) fn counters(changed: usize, ahead: usize, behind: usize, style: &Style) -> Vec<Line> {
    [
        (changed, style.present(), Style::warn as TextStyle),
        (ahead, style.ahead(), Style::repo),
        (behind, style.behind(), Style::cyan),
    ]
    .into_iter()
    .filter(|(count, ..)| *count > 0)
    .map(|(count, icon, tone)| (tone, format!("{icon}{count}")))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_map_to_the_area_that_saves_them() {
        assert_eq!(area("workspaces/studio/docs/a.md"), "studio");
        assert_eq!(area("shared/claude/CLAUDE.md"), "shared");
        assert_eq!(area("skills/review/SKILL.md"), "shared");
        assert_eq!(area("engramma.toml"), "shared");
        assert_eq!(area("README.md"), OTHER);
        assert!(in_repo(
            "workspaces/studio/repo-notes/api.md",
            "studio",
            "api"
        ));
        assert!(in_repo(
            "workspaces/studio/memory/api/MEMORY.md",
            "studio",
            "api"
        ));
        assert!(!in_repo(
            "workspaces/studio/repo-notes/api-v2.md",
            "studio",
            "api"
        ));
        assert!(!in_repo(
            "workspaces/studio2/repo-notes/api.md",
            "studio",
            "api"
        ));
    }
}
