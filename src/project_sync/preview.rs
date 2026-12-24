use crate::report::plural;
use crate::{
    Result,
    archive_overview::Overview,
    config::{self, ProjectRepository},
    picker::{Button, Finding, Line, Pane, ScanBrowser, TextStyle, findings::Report, plan::Plan},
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

    fn icon(self, style: &Style) -> &'static str {
        match self {
            Self::Blocked => style.error_icon(),
            Self::Skipped => style.warning_icon(),
            Self::Clone | Self::Update | Self::Changed => style.done_icon(),
            Self::Unchanged => style.ok_icon(),
            Self::RemoteCheck => style.preview(),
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

struct Repo {
    action: Action,
    place: String,
    lines: Vec<Line>,
}

struct Workspace {
    name: String,
    lines: Vec<Line>,
    attention: bool,
    repos: Vec<Repo>,
}

pub(super) struct Preview {
    dry: bool,
    verbose: bool,
    repos: Vec<Repo>,
    workspaces: Vec<Workspace>,
    delivery: Option<(Vec<Line>, bool)>,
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

/// What the user can do after a real sync.
pub(super) struct Outcome {
    pub(super) log: bool,
    pub(super) retry: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    Log,
    Retry,
}

impl Preview {
    pub(super) fn new(dry: bool, verbose: bool) -> Self {
        Self {
            dry,
            verbose,
            repos: Vec::new(),
            workspaces: Vec::new(),
            delivery: None,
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
            append_notice(&mut lines, item, self.verbose);
        }
        if !clone {
            for item in git_items {
                append_notice(&mut lines, item, self.verbose);
            }
        }
        self.repos.push(Repo {
            action,
            place,
            lines,
        });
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
        let mut repos = std::mem::take(&mut self.repos);
        repos.sort_by_key(|repo| repo.action);
        if !has_repositories && !attention {
            lines.push((
                Style::dim,
                "No repository actions for this workspace.".into(),
            ));
        }
        self.workspaces.push(Workspace {
            name: audit.name.clone(),
            lines,
            attention,
            repos,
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
        self.delivery = Some((lines, attention));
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
        &self,
        browser: ScanBrowser,
        scope: &str,
        target: &Target<'_>,
        style: &Style,
    ) -> Result<bool> {
        let blocked = self.totals.contains_key(&Action::Blocked) || target.blocked;
        let mut code = Vec::new();
        for workspace in &self.workspaces {
            if workspace.attention || workspace.repos.is_empty() {
                code.push((
                    if workspace.attention {
                        Style::warn
                    } else {
                        Style::dim as TextStyle
                    },
                    format!("Workspace · {}", workspace.name),
                ));
            }
            code.extend(workspace.repos.iter().map(|repo| {
                (
                    repo.action.tone(),
                    format!(
                        "{} {} · {}",
                        repo.action.icon(style),
                        repo.action.label(),
                        repo.place
                    ),
                )
            }));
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
            &self.report(scope, None, None, style),
            style,
        )
    }

    /// The same rows serve as preview details and as results.
    pub(super) fn report(
        &self,
        scope: &str,
        outcome: Option<&Outcome>,
        notice: Option<Line>,
        style: &Style,
    ) -> Report<'static, Choice> {
        let buttons = || {
            let mut buttons = Vec::new();
            let Some(outcome) = outcome else {
                return buttons;
            };
            if outcome.retry {
                buttons.push(
                    Button::new("p", "Send recorded commits", Choice::Retry)
                        .suggested("the push failed"),
                );
            }
            if outcome.log {
                buttons.push(Button::new("l", "Open run log", Choice::Log));
            }
            buttons
        };
        let mut findings = Vec::new();
        for workspace in &self.workspaces {
            let group = format!(
                "{} · {}",
                workspace.name,
                plural(workspace.repos.len(), "repo")
            );
            for repo in &workspace.repos {
                findings.push(Finding {
                    group: group.clone(),
                    mark: (repo.action.tone(), repo.action.icon(style).into()),
                    label: format!("{} · {}", repo.place, repo.action.label()),
                    attention: !matches!(repo.action, Action::RemoteCheck | Action::Unchanged),
                    panes: vec![Pane {
                        title: repo.place.clone(),
                        lines: repo.lines.clone(),
                    }],
                    buttons: buttons(),
                });
            }
            if workspace.lines.len() > 1 || workspace.repos.is_empty() {
                findings.push(Finding {
                    group,
                    mark: status_mark(workspace.attention, style),
                    label: "Workspace files and links".into(),
                    attention: workspace.attention,
                    panes: vec![Pane {
                        title: workspace.name.clone(),
                        lines: workspace.lines.clone(),
                    }],
                    buttons: buttons(),
                });
            }
        }
        if let Some((lines, attention)) = &self.delivery {
            let delivery = Finding {
                group: "Archive".into(),
                mark: status_mark(*attention, style),
                label: "Archive delivery".into(),
                attention: *attention,
                panes: vec![Pane {
                    title: "Archive delivery".into(),
                    lines: lines.clone(),
                }],
                buttons: buttons(),
            };
            // A failed delivery comes first: it is the one thing left to do.
            if *attention {
                findings.insert(0, delivery);
            } else {
                findings.push(delivery);
            }
        }
        let summary = notice.unwrap_or_else(|| {
            let attention = self.totals.contains_key(&Action::Blocked)
                || self.totals.contains_key(&Action::Skipped)
                || self
                    .delivery
                    .as_ref()
                    .is_some_and(|(_, attention)| *attention);
            let (tone, icon) = status_mark(attention, style);
            (tone, format!("{icon} {}   {scope}", self.overview()))
        });
        Report {
            title: title(self.dry),
            summary,
            findings,
        }
    }
}

fn status_mark(attention: bool, style: &Style) -> Line {
    if attention {
        (Style::warn, style.warning_icon().into())
    } else {
        (Style::ok, style.ok_icon().into())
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
