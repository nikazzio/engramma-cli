use crate::report::plural;
use crate::{
    Result,
    archive_overview::Overview,
    config::{self, ProjectRepository},
    picker::{
        InspectAction, InspectEntry, InspectView, Line, Pane, ScanBrowser, TextStyle, plan::Plan,
    },
    style::Style,
    workspace_checks::{Audit, Notice},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

pub(super) fn title(dry: bool) -> &'static str {
    if dry { "Sync preview" } else { "Sync results" }
}

pub(super) fn scope(dry: bool, workspaces: usize, repositories: usize) -> String {
    let mode = if dry {
        "Local preview"
    } else {
        "Workspace sync"
    };
    format!(
        "{mode} · {} · {}",
        plural(workspaces, "workspace"),
        plural(repositories, "repo")
    )
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Action {
    Blocked,
    Skipped,
    Clone,
    Update,
    Changed,
    Unchanged,
    RemoteCheck,
}

impl Action {
    fn from_git(clone: bool, notices: &[Notice]) -> Self {
        if notices.iter().any(|item| item.status == "problem") {
            Self::Blocked
        } else if clone {
            Self::Clone
        } else if notices.iter().any(|item| item.status == "planned") {
            Self::Update
        } else if notices
            .iter()
            .any(|item| matches!(item.status, "local" | "skipped"))
        {
            Self::Skipped
        } else {
            Self::RemoteCheck
        }
    }

    fn from_result<'a>(git: &'a [Notice], context: impl Iterator<Item = &'a Notice>) -> Self {
        let (problem, changed) =
            git.iter()
                .chain(context)
                .fold((false, false), |(problem, changed), item| {
                    (
                        problem || item.status == "problem",
                        changed || item.status == "done",
                    )
                });
        if problem {
            Self::Blocked
        } else if git
            .iter()
            .any(|item| matches!(item.status, "local" | "skipped"))
        {
            Self::Skipped
        } else if changed {
            Self::Changed
        } else {
            Self::Unchanged
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Blocked => "Blocked",
            Self::Skipped => "Skip checkout",
            Self::Clone => "Clone",
            Self::Update => "Update checkout",
            Self::Changed => "Changed",
            Self::Unchanged => "Up to date",
            Self::RemoteCheck => "Check remote",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Blocked => "blocked",
            Self::Skipped => "skip_checkout",
            Self::Clone => "clone",
            Self::Update => "update_checkout",
            Self::Changed => "changed",
            Self::Unchanged => "up_to_date",
            Self::RemoteCheck => "check_remote",
        }
    }

    fn tone(self) -> TextStyle {
        match self {
            Self::Blocked => Style::error,
            Self::Skipped => Style::warn,
            Self::Clone | Self::Update => Style::cyan,
            Self::Changed => Style::ok,
            Self::Unchanged | Self::RemoteCheck => Style::dim,
        }
    }
}

pub(super) fn repository_json(
    repo: &ProjectRepository,
    path: &Path,
    clone: bool,
    git_notices: &[Notice],
) -> Value {
    json!({
        "name": repo.folder,
        "directory": path,
        "checkout_action": Action::from_git(clone, git_notices).key(),
    })
}

pub(super) fn repository_result_json(
    repo: &ProjectRepository,
    path: &Path,
    cloned: bool,
    git_notices: &[Notice],
) -> Value {
    let action = Action::from_result(git_notices, std::iter::empty());
    json!({
        "name": repo.folder,
        "directory": path,
        "checkout_outcome": if cloned && action == Action::Changed { "cloned" } else { action.key() },
    })
}

pub(super) fn workspace_json(audit: &Audit, repos: Vec<Value>) -> Value {
    let findings = audit
        .items
        .iter()
        .filter_map(|item| {
            let message = item.safe_message.as_deref().unwrap_or(&item.message);
            if message.is_empty() {
                return None;
            }
            let message = if item.status == "planned" && message.starts_with("git clone ") {
                "Would clone from the repository's configured origin.".into()
            } else {
                crate::log::sanitize(message)
            };
            Some(json!({
                "repo": item.repo,
                "status": item.status,
                "message": message,
                "suggestion": item.suggestion.as_deref().map(crate::log::sanitize),
            }))
        })
        .collect::<Vec<_>>();
    json!({
        "name": audit.name,
        "directory": audit.directory,
        "repos": repos,
        "findings": findings,
    })
}

pub(super) struct Preview {
    dry: bool,
    verbose: bool,
    workspace_repos: Vec<(Action, InspectEntry)>,
    entries: Vec<InspectEntry>,
    totals: BTreeMap<Action, usize>,
    deleted_branches: usize,
}

pub(super) struct Target<'a> {
    pub(super) name: &'a str,
    pub(super) files: Vec<Line>,
    pub(super) overview: &'a Overview,
    pub(super) blocked: bool,
    pub(super) changed: bool,
}

#[derive(PartialEq, Eq)]
pub(super) enum Choice {
    Log,
    Retry,
}

impl Preview {
    pub(super) fn new(dry: bool, verbose: bool) -> Self {
        Self {
            dry,
            verbose,
            workspace_repos: Vec::new(),
            entries: Vec::new(),
            totals: BTreeMap::new(),
            deleted_branches: 0,
        }
    }

    pub(super) fn repository(
        &mut self,
        audit: &Audit,
        repo: &ProjectRepository,
        clone: bool,
        git_start: usize,
    ) {
        let git_items = &audit.items[git_start..];
        let context = || {
            audit.items[..git_start]
                .iter()
                .filter(|item| item.repo.as_deref() == Some(repo.folder.as_str()))
        };
        let action = if self.dry {
            Action::from_git(clone, git_items)
        } else {
            Action::from_result(git_items, context())
        };
        *self.totals.entry(action).or_default() += 1;
        let place = format!("{}/{}", audit.name, repo.folder);
        let path = config::short(&audit.directory.join(&repo.folder));
        let tone = action.tone();
        let mut lines: Vec<(TextStyle, String)> = vec![
            (Style::file, format!("Path   {path}")),
            (tone, action.label().into()),
        ];
        let mut attention = !matches!(action, Action::RemoteCheck | Action::Unchanged);
        if self.dry && clone {
            lines.push((
                tone,
                "Would clone from the repository's configured origin.".into(),
            ));
        } else if self.dry {
            if action == Action::RemoteCheck {
                lines.push((
                    Style::text,
                    "No checkout change indicated by the local references.".into(),
                ));
            }
            lines.push((
                Style::dim,
                "A real sync checks the remote for updates.".into(),
            ));
        }
        for item in context() {
            attention |= append_notice(&mut lines, item, self.verbose);
        }
        if !clone {
            for item in git_items {
                attention |= append_notice(&mut lines, item, self.verbose);
            }
        }
        let entry = InspectEntry {
            label: format!("{} · {place}", action.label()),
            title: repo.folder.clone(),
            tone,
            attention,
            lines,
            children: Vec::new(),
        };
        self.workspace_repos.push((action, entry));
    }

    pub(super) fn workspace(
        &mut self,
        audit: &Audit,
        has_repositories: bool,
        deleted_branches: usize,
    ) {
        self.deleted_branches += deleted_branches;
        let mut lines: Vec<(TextStyle, String)> = vec![(
            Style::file,
            format!("Path   {}", config::short(&audit.directory)),
        )];
        let mut notices = audit
            .items
            .iter()
            .filter(|item| item.repo.is_none())
            .collect::<Vec<_>>();
        notices.sort_by_key(|notice| matches!(notice.status, "fine" | "info"));
        let mut attention = false;
        for item in notices {
            attention |= append_notice(&mut lines, item, self.verbose || item.status == "info");
        }
        let mut repos = std::mem::take(&mut self.workspace_repos);
        repos.sort_by_key(|(action, _)| *action);
        let mut children = repos
            .into_iter()
            .map(|(_, entry)| entry)
            .collect::<Vec<_>>();
        let count = children.len();
        if lines.len() > 1 && !children.is_empty() {
            children.insert(
                0,
                InspectEntry {
                    label: "Workspace details".into(),
                    title: "Workspace details".into(),
                    tone: if attention { Style::warn } else { Style::text },
                    attention,
                    lines: lines.clone(),
                    children: Vec::new(),
                },
            );
        }
        if !has_repositories && !attention {
            lines.push((
                Style::dim,
                "No repository actions for this workspace.".into(),
            ));
        }
        self.entries.push(InspectEntry {
            label: format!("Workspace · {} · {}", audit.name, plural(count, "repo")),
            title: audit.name.clone(),
            tone: Style::title,
            attention: attention || children.iter().any(|entry| entry.attention),
            lines,
            children,
        });
    }

    pub(super) fn archive(
        &mut self,
        push_started: bool,
        push_confirmed: bool,
        messages: &[String],
        audit: Option<&Audit>,
    ) {
        let status = if push_confirmed {
            "Archive push confirmed."
        } else if push_started {
            "Archive push was not confirmed."
        } else {
            "No archive push was started."
        };
        let mut lines: Vec<(TextStyle, String)> = vec![(Style::text, status.into())];
        lines.extend(
            messages
                .iter()
                .map(|message| (Style::text as TextStyle, message.trim().into())),
        );
        let mut attention = push_started && !push_confirmed;
        if let Some(audit) = audit {
            for item in &audit.items {
                attention |= append_notice(&mut lines, item, self.verbose);
            }
        }
        self.entries.push(InspectEntry {
            label: "Archive delivery".into(),
            title: "Archive delivery".into(),
            tone: if attention { Style::warn } else { Style::title },
            attention,
            lines,
            children: Vec::new(),
        });
    }

    pub(super) fn overview(&self) -> String {
        let count = |action| self.totals.get(&action).copied().unwrap_or_default();
        if !self.dry {
            let mut overview = format!(
                "{} blocked · {} skipped · {} · {} up to date",
                count(Action::Blocked),
                count(Action::Skipped),
                plural(count(Action::Changed), "changed repo"),
                count(Action::Unchanged)
            );
            if self.deleted_branches > 0 {
                let noun = if self.deleted_branches == 1 {
                    "branch"
                } else {
                    "branches"
                };
                overview.push_str(&format!(
                    " · {} local {noun} deleted",
                    self.deleted_branches
                ));
            }
            return overview;
        }
        format!(
            "{} blocked · {} skipped · {} clone · {} update · {} remote check",
            count(Action::Blocked),
            count(Action::Skipped),
            count(Action::Clone),
            count(Action::Update),
            count(Action::RemoteCheck)
        )
    }

    /// Code, archive and remote effects on one screen, followed by the buttons.
    pub(super) fn confirm(
        mut self,
        browser: ScanBrowser,
        scope: &str,
        target: &Target<'_>,
        style: &Style,
    ) -> Result<bool> {
        self.entries.sort_by_key(|entry| !entry.attention);
        let overview = self.overview();
        let blocked = self.totals.contains_key(&Action::Blocked) || target.blocked;
        let mut code = Vec::new();
        for entry in &self.entries {
            let repos = entry
                .children
                .iter()
                .filter(|child| child.label != "Workspace details")
                .collect::<Vec<_>>();
            if repos.is_empty() {
                code.push((entry.tone, entry.label.clone()));
            }
            code.extend(repos.iter().map(|repo| (repo.tone, repo.label.clone())));
        }
        const SHOWN: usize = 6;
        let shorten = |lines: &mut Vec<Line>| {
            if lines.len() > SHOWN {
                let more = lines.len() + 1 - SHOWN;
                lines.truncate(SHOWN - 1);
                lines.push((Style::dim, format!("+ {more} more in Details")));
            }
        };
        shorten(&mut code);
        let mut files = target.files.clone();
        let save = files.len();
        shorten(&mut files);
        let host = target.overview.host();
        let (ahead, behind) = target
            .overview
            .branch
            .as_ref()
            .map_or((0, 0), |branch| (branch.ahead, branch.behind));
        let known = if behind > 0 {
            format!("{} known", plural(behind, "commit"))
        } else {
            "nothing new known".into()
        };
        let commits = ahead + usize::from(save > 0);
        let send: Line = if target.overview.diverged() {
            (
                Style::warn,
                format!(
                    "{} Paused: both sides have new commits. Review the archive.",
                    style.warning_icon()
                ),
            )
        } else if commits > 0 {
            (
                Style::warn,
                format!(
                    "{} {} from the entire archive branch",
                    style.ahead(),
                    plural(commits, "commit")
                ),
            )
        } else {
            (Style::dim, "Nothing to send.".into())
        };
        let mut panes = Vec::new();
        if target.changed {
            panes.push(Pane {
                title: "Scope changed".into(),
                lines: vec![(
                    Style::warn,
                    "The archive changed the selected repositories. Review them again.".into(),
                )],
            });
        }
        if blocked {
            panes.push(Pane {
                title: "Blocked".into(),
                lines: vec![(
                    Style::error,
                    "Fix the problems listed in Details, then sync again.".into(),
                )],
            });
        }
        let mut step = 0;
        let mut numbered = |title: String, lines: Vec<Line>| {
            step += 1;
            panes.push(Pane {
                title: format!("{step}. {title}"),
                lines,
            });
        };
        if target.overview.branch.is_some() {
            numbered(
                format!("Receive the archive from {host} · pull"),
                vec![(
                    if behind > 0 { Style::cyan } else { Style::dim },
                    format!("{known} · {}", target.overview.freshness()),
                )],
            );
        }
        numbered("Update code on this computer".into(), code);
        if save == 0 {
            files.push((Style::dim, "No archive files to save.".into()));
        }
        numbered(
            format!(
                "Save the archive on this computer · commit {}",
                plural(save, "file")
            ),
            files,
        );
        if target.overview.branch.is_some() {
            numbered(format!("Send the archive to {host} · push"), vec![send]);
        } else {
            panes.push(Pane {
                title: "Nothing is sent".into(),
                lines: vec![(
                    Style::warn,
                    format!("{} No remote configured", style.warning_icon()),
                )],
            });
        }
        let apply = format!("Apply sync to {}", target.name);
        browser.plan(
            &Plan {
                title: title(true),
                panes: &panes,
                apply: (!blocked).then_some(apply.as_str()),
                details: true,
            },
            InspectView {
                title: title(true),
                scope,
                overview: &overview,
                entries: &self.entries,
            },
            style,
        )
    }

    pub(super) fn show(
        mut self,
        browser: ScanBrowser,
        scope: &str,
        run_id: Option<&str>,
        retry_available: bool,
        style: &Style,
    ) -> Result<Option<Choice>> {
        let overview = self.overview();
        self.entries.sort_by_key(|entry| !entry.attention);
        let mut choices = Vec::new();
        let mut add = |label: String, choice: Choice, confirmation| {
            let lines: Vec<(TextStyle, String)> = match choice {
                Choice::Retry => vec![(
                    Style::text,
                    "Push the recorded commits only. No checkout or new commit.".into(),
                )],
                Choice::Log => Vec::new(),
            };
            choices.push((self.entries.len(), choice, confirmation));
            self.entries.push(InspectEntry {
                title: label.clone(),
                label,
                tone: Style::title,
                attention: false,
                lines,
                children: Vec::new(),
            });
        };
        if let Some(id) = run_id {
            add(format!("Open run log · {id}"), Choice::Log, None);
        }
        if retry_available {
            add(
                "Retry push".into(),
                Choice::Retry,
                Some("Push the existing commits from this run"),
            );
        }
        let actions = choices
            .iter()
            .enumerate()
            .map(|(id, (index, choice, confirmation))| InspectAction {
                primary: match choice {
                    Choice::Retry => Some("Retry push"),
                    Choice::Log if !retry_available => Some("Open log"),
                    _ => None,
                },
                entry: &self.entries[*index],
                id,
                confirmation: *confirmation,
            })
            .collect::<Vec<_>>();
        let selection = browser.inspect_links(
            InspectView {
                title: title(self.dry),
                scope,
                overview: &overview,
                entries: &self.entries,
            },
            "Confirm retry",
            &actions,
            style,
        )?;
        Ok(selection.and_then(|id| choices.into_iter().nth(id).map(|(_, choice, _)| choice)))
    }
}

fn append_notice(lines: &mut Vec<(TextStyle, String)>, notice: &Notice, verbose: bool) -> bool {
    let (heading, tone): (&str, TextStyle) = match notice.status {
        "planned" => ("Planned", Style::cyan),
        "done" => ("Changed", Style::ok),
        "current" => ("Up to date", Style::dim),
        "problem" => ("To fix", Style::error),
        "local" | "skipped" => ("Skipped", Style::warn),
        "warning" | "incomplete" => ("Warning", Style::warn),
        "fine" if verbose => ("Passed", Style::ok),
        "info" if verbose && notice.safe_message.is_none() => ("Info", Style::dim),
        _ => return false,
    };
    lines.extend([
        (Style::text as TextStyle, String::new()),
        (tone, heading.into()),
        (tone, notice.message.clone()),
    ]);
    if let Some(hint) = &notice.suggestion {
        lines.extend([
            (Style::title as TextStyle, "Next step".into()),
            (Style::command, hint.clone()),
        ]);
    }
    !matches!(notice.status, "current" | "fine" | "info")
}
