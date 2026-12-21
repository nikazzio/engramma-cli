use crate::{
    Result,
    config::{self, ProjectRepository},
    picker::{InspectEntry, InspectView, ScanBrowser, TextStyle},
    style::Style,
    workspace_checks::{Audit, Notice},
};
use std::collections::BTreeMap;

pub(super) const TITLE: &str = "Sync preview";

pub(super) fn scope(workspaces: usize, repositories: usize) -> String {
    let workspace_label = if workspaces == 1 {
        "workspace"
    } else {
        "workspaces"
    };
    let repository_label = if repositories == 1 { "repo" } else { "repos" };
    format!("Local preview · {workspaces} {workspace_label} · {repositories} {repository_label}")
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Action {
    Blocked,
    Skipped,
    Clone,
    Update,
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

    fn label(self) -> &'static str {
        match self {
            Self::Blocked => "Blocked",
            Self::Skipped => "Skip checkout",
            Self::Clone => "Clone",
            Self::Update => "Update checkout",
            Self::RemoteCheck => "Check remote",
        }
    }

    fn tone(self) -> TextStyle {
        match self {
            Self::Blocked => Style::error,
            Self::Skipped => Style::warn,
            Self::Clone | Self::Update => Style::cyan,
            Self::RemoteCheck => Style::dim,
        }
    }
}

#[derive(Default)]
pub(super) struct Preview {
    entries: Vec<(Option<Action>, InspectEntry)>,
    totals: BTreeMap<Action, usize>,
    workspaces: usize,
}

impl Preview {
    pub(super) fn repository(
        &mut self,
        audit: &Audit,
        repo: &ProjectRepository,
        clone: bool,
        git_start: usize,
    ) {
        let git_items = &audit.items[git_start..];
        let action = Action::from_git(clone, git_items);
        *self.totals.entry(action).or_default() += 1;
        let place = format!("{}/{}", audit.name, repo.folder);
        let path = config::short(&audit.directory.join(&repo.folder));
        let tone = action.tone();
        let mut lines: Vec<(TextStyle, String)> = vec![
            (Style::file, format!("Path   {path}")),
            (tone, action.label().into()),
        ];
        let mut attention = action != Action::RemoteCheck;
        if clone {
            lines.push((
                tone,
                "Would clone from the repository's configured origin.".into(),
            ));
        } else {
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
        for item in &audit.items[..git_start] {
            if item.repo.as_deref() == Some(repo.folder.as_str()) {
                attention |= append_notice(&mut lines, item);
            }
        }
        if !clone {
            for item in git_items {
                attention |= append_notice(&mut lines, item);
            }
        }
        self.entries.push((
            Some(action),
            InspectEntry {
                label: format!("{} · {place}", action.label()),
                title: format!("{} › {}", audit.name, repo.folder),
                tone,
                attention,
                lines,
            },
        ));
    }

    pub(super) fn workspace(&mut self, audit: &Audit, has_repositories: bool) {
        self.workspaces += 1;
        let mut lines: Vec<(TextStyle, String)> = vec![(
            Style::file,
            format!("Path   {}", config::short(&audit.directory)),
        )];
        let mut attention = false;
        for item in audit.items.iter().filter(|item| item.repo.is_none()) {
            attention |= append_notice(&mut lines, item);
        }
        if attention || !has_repositories {
            if !attention {
                lines.push((Style::dim, "No local workspace changes indicated.".into()));
            }
            self.entries.push((
                None,
                InspectEntry {
                    label: format!("Workspace · {}", audit.name),
                    title: audit.name.clone(),
                    tone: Style::title,
                    attention,
                    lines,
                },
            ));
        }
    }

    pub(super) fn overview(&self) -> String {
        let count = |action| self.totals.get(&action).copied().unwrap_or_default();
        format!(
            "{} blocked · {} skipped · {} clone · {} update · {} remote check",
            count(Action::Blocked),
            count(Action::Skipped),
            count(Action::Clone),
            count(Action::Update),
            count(Action::RemoteCheck)
        )
    }

    pub(super) fn show(mut self, browser: ScanBrowser, style: &Style) -> Result<()> {
        let overview = self.overview();
        let scope = scope(self.workspaces, self.totals.values().sum());
        self.entries.sort_by_key(|(action, _)| *action);
        let entries = self
            .entries
            .into_iter()
            .map(|(_, entry)| entry)
            .collect::<Vec<_>>();
        browser.inspect(
            InspectView {
                title: TITLE,
                scope: &scope,
                overview: &overview,
                entries: &entries,
            },
            style,
        )
    }
}

fn append_notice(lines: &mut Vec<(TextStyle, String)>, notice: &Notice) -> bool {
    let (heading, tone): (&str, TextStyle) = match notice.status {
        "planned" => ("Planned", Style::cyan),
        "problem" => ("To fix", Style::error),
        "local" | "skipped" => ("Skipped", Style::warn),
        "warning" | "incomplete" => ("Warning", Style::warn),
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
    true
}
