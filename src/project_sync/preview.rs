use crate::{
    Result,
    config::{self, ProjectRepository},
    picker::{InspectAction, InspectEntry, InspectView, ScanBrowser, TextStyle},
    style::Style,
    workspace_checks::{Audit, Notice},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

pub(super) fn title(dry: bool) -> &'static str {
    if dry { "Sync preview" } else { "Sync results" }
}

pub(super) fn scope(dry: bool, workspaces: usize, repositories: usize) -> String {
    let workspace_label = if workspaces == 1 {
        "workspace"
    } else {
        "workspaces"
    };
    let repository_label = if repositories == 1 { "repo" } else { "repos" };
    let mode = if dry {
        "Local preview"
    } else {
        "Workspace sync"
    };
    format!("{mode} · {workspaces} {workspace_label} · {repositories} {repository_label}")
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
    workspaces: usize,
    deleted_branches: usize,
}

#[derive(PartialEq, Eq)]
pub(super) enum Choice {
    Apply,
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
            workspaces: 0,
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
        self.workspaces += 1;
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
            label: format!("Workspace · {} · {count} repos", audit.name),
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
                "{} blocked · {} skipped · {} changed repos · {} up to date",
                count(Action::Blocked),
                count(Action::Skipped),
                count(Action::Changed),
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

    pub(super) fn local_archive(&mut self, has_upstream: bool) {
        let mut lines = vec![
            (
                Style::text as TextStyle,
                "A sync can save archive changes for the selected scope.".into(),
            ),
            (
                Style::text,
                "Receiving and sending use the archive branch. A push can include earlier commits from other workspaces.".into(),
            ),
        ];
        if !has_upstream {
            lines.push((
                Style::warn,
                "No upstream is configured for the archive.".into(),
            ));
        }
        self.entries.push(InspectEntry {
            label: "Archive effects · receive and send".into(),
            title: "Archive effects".into(),
            tone: Style::title,
            attention: !has_upstream,
            lines,
            children: Vec::new(),
        });
    }

    pub(super) fn scope_changed(&mut self) {
        self.entries.insert(
            0,
            InspectEntry {
                label: "Scope changed · review the updated preview".into(),
                title: "Scope changed".into(),
                tone: Style::warn,
                attention: true,
                lines: vec![(
                    Style::text,
                    "The selection changed after the first preview. Review the current repositories and destinations before applying.".into(),
                )],
                children: Vec::new(),
            },
        );
    }

    pub(super) fn show(
        mut self,
        browser: ScanBrowser,
        target: Option<&str>,
        confirmation: Option<&str>,
        run_id: Option<&str>,
        retry_available: bool,
        style: &Style,
    ) -> Result<Option<Choice>> {
        let overview = self.overview();
        let details = scope(self.dry, self.workspaces, self.totals.values().sum());
        let scope = match target {
            Some(target) => format!("{target} · {details}"),
            None => details,
        };
        self.entries.sort_by_key(|entry| !entry.attention);
        let mut choices = Vec::new();
        let mut add = |label: String, choice: Choice, confirmation| {
            choices.push((self.entries.len(), choice, confirmation));
            self.entries.push(InspectEntry {
                title: label.clone(),
                label,
                tone: Style::title,
                attention: false,
                lines: Vec::new(),
                children: Vec::new(),
            });
        };
        if let Some(label) = confirmation {
            add("Review and apply sync".into(), Choice::Apply, Some(label));
        }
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
            .map(|(id, (index, _, confirmation))| InspectAction {
                entry: &self.entries[*index],
                id,
                confirmation: *confirmation,
            })
            .collect::<Vec<_>>();
        let selection = browser.inspect_links(
            InspectView {
                title: title(self.dry),
                scope: &scope,
                overview: &overview,
                entries: &self.entries,
            },
            "Review sync selection",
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
