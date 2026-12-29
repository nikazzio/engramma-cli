mod brief;

use super::Unreadable;
use crate::report::plural;
use crate::{
    Result,
    archive_overview::Overview,
    config::{self, ProjectRepository},
    picker::{Button, Finding, Line, Pane, ScanBrowser, TextStyle, findings::Report},
    style::Style,
    workspace_checks::{Audit, Notice, Status},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

pub(super) fn title(dry: bool) -> &'static str {
    if dry { "Sync preview" } else { "Sync results" }
}

pub(super) fn scope(workspaces: usize, repositories: usize) -> String {
    format!(
        "{} · {}",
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
    Unverified,
}

impl Action {
    fn from_git(clone: bool, notices: &[Notice]) -> Self {
        if notices.iter().any(|item| item.status == Status::Problem) {
            Self::Blocked
        } else if clone {
            Self::Clone
        } else if notices.iter().any(|item| item.status == Status::Planned) {
            Self::Update
        } else if notices
            .iter()
            .any(|item| matches!(item.status, Status::Local | Status::Skipped))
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
                        problem || item.status == Status::Problem,
                        changed || item.status == Status::Done,
                    )
                });
        if problem {
            Self::Blocked
        } else if git
            .iter()
            .any(|item| matches!(item.status, Status::Local | Status::Skipped))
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
            Self::RemoteCheck => "No new commits",
            Self::Unverified => "Remote not verified",
        }
    }

    fn icon(self, style: &Style) -> &'static str {
        match self {
            Self::Blocked => style.error_icon(),
            Self::Skipped | Self::Unverified => style.warning_icon(),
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
            Self::RemoteCheck | Self::Unverified => "check_remote",
        }
    }

    fn tone(self) -> TextStyle {
        match self {
            Self::Blocked => Style::error,
            Self::Skipped | Self::Unverified => Style::warn,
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
            let message = item.public_message()?;
            let message = if item.status == Status::Planned && message.starts_with("git clone ") {
                "Would clone from the repository's configured origin.".into()
            } else {
                crate::log::sanitize(message)
            };
            Some(json!({
                "repo": item.repo,
                "status": item.status.as_str(),
                "message": message,
                "suggestion": item.public_suggestion().map(crate::log::sanitize),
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
    files: Vec<String>,
    checkout_note: Option<String>,
    place: String,
    lines: Vec<Line>,
    cloned: bool,
    /// Its commits or its branch change, not only the files beside it.
    moved: bool,
    switched: Option<String>,
    problems: Vec<Notice>,
}

struct Workspace {
    name: String,
    lines: Vec<Line>,
    attention: bool,
    repos: Vec<Repo>,
    /// Findings about files and links, also those of a repository.
    notices: Vec<Notice>,
}

pub(super) use brief::{Brief, Delivered};

pub(super) struct Preview {
    repo_only: bool,
    dry: bool,
    pub(super) verified_current: bool,
    verbose: bool,
    repos: Vec<Repo>,
    workspaces: Vec<Workspace>,
    delivery: Option<(Vec<Line>, bool)>,
    /// Findings of the shared files, when they are part of the sync.
    shared: Option<Vec<Notice>>,
    programs: Vec<Notice>,
    /// Finished branches deleted after the last workspace.
    branches: Vec<Notice>,
    /// What happened to links and workspaces outside the other rows.
    archive_notes: Vec<String>,
    archive_problems: Vec<Notice>,
    /// The one of them that sending the commits solves.
    unsent: Option<String>,
    unreadable: Vec<Unreadable>,
    context: Vec<Notice>,
    delivered: Delivered,
    totals: BTreeMap<Action, usize>,
    deleted_branches: usize,
}

const MERGING: &str = "unfinished merge: complete it with Git, or nothing is saved and sent";

/// Incoming files named in the plan.
const INCOMING: usize = 12;

pub(super) struct Target<'a> {
    pub(super) archive: &'a Path,
    pub(super) name: &'a str,
    pub(super) files: Vec<(TextStyle, &'static str, String)>,
    pub(super) overview: &'a Overview,
    /// Other changes on this computer, such as links to removed files.
    pub(super) notes: Vec<String>,
    /// Workspaces of the archive without a folder on this computer.
    pub(super) absent: Vec<String>,
    /// The user asked to leave the remotes alone.
    pub(super) local: bool,
    /// The archive remote was contacted for this plan.
    pub(super) refreshed: bool,
    /// Nothing in the selection can be synced.
    pub(super) blocked: bool,
    /// First checkout whose address can be corrected from here.
    pub(super) repair: Option<&'a str>,
    pub(super) changed: bool,
    /// Git waits for a merge of the archive: nothing can be saved or sent.
    pub(super) merging: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    Retry,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Decision {
    Cancel,
    Apply,
    Repair,
}

impl Target<'_> {
    fn commits(&self) -> usize {
        let ahead = self
            .overview
            .branch
            .as_ref()
            .map_or(0, |branch| branch.ahead);
        ahead + usize::from(!self.files.is_empty())
    }

    /// Both sides have commits, or will have them after saving.
    fn paused(&self) -> bool {
        self.overview.branch.as_ref().is_some_and(|branch| {
            branch.behind > 0 && (branch.ahead > 0 || !self.overview.both_sides().is_empty())
        })
    }
}

impl Preview {
    pub(super) fn new(args: &super::Arguments<'_>, verbose: bool) -> Self {
        Self {
            dry: args.dry(),
            repo_only: !args.syncs_archive(),
            verified_current: false,
            verbose,
            repos: Vec::new(),
            workspaces: Vec::new(),
            delivery: None,
            shared: None,
            programs: Vec::new(),
            branches: Vec::new(),
            archive_notes: Vec::new(),
            archive_problems: Vec::new(),
            unsent: None,
            unreadable: Vec::new(),
            context: Vec::new(),
            delivered: Delivered::default(),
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
        unreachable: bool,
    ) {
        let git_items = &audit.items[git_start..];
        let context = || {
            audit.items[..git_start]
                .iter()
                .filter(|item| item.repo.as_deref() == Some(repo.folder.as_str()))
        };
        let action = if self.dry {
            match Action::from_git(clone, git_items) {
                Action::RemoteCheck if unreachable => Action::Unverified,
                action => action,
            }
        } else {
            Action::from_result(git_items, context())
        };
        *self.totals.entry(action).or_default() += 1;
        let place = format!("{}/{}", audit.name, repo.folder);
        let path = config::short(&audit.directory.join(&repo.folder));
        let tone = action.tone();
        let mut lines: Vec<(TextStyle, String)> = vec![(Style::file, format!("{PATH}{path}"))];
        if self.dry || action != Action::Changed {
            lines.push((tone, action.label().into()));
        }
        if self.dry && clone {
            lines.push((
                tone,
                format!("clones from {}", crate::checkout::display_url(&repo.url)),
            ));
        } else if self.dry && action == Action::RemoteCheck {
            lines.push((Style::text, "No new commits for this checkout.".into()));
        }
        for item in context() {
            append_notice(&mut lines, item, self.verbose);
        }
        if !clone {
            for item in git_items {
                if !self.dry && item.status == Status::Done && item.message.starts_with("cloned ·")
                {
                    lines.push((Style::ok, item.message.clone()));
                } else {
                    append_notice(&mut lines, item, self.verbose);
                }
            }
        }
        let mut files = Vec::new();
        if let Some((from, to)) = git_items.iter().find_map(|item| item.comparison.as_ref()) {
            let root = audit.directory.join(&repo.folder);
            if let Ok(Some(data)) = crate::git::Repository::offline(&root).probe(&[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--name-only",
                "--no-renames",
                "-z",
                from,
                to,
                "--",
            ]) {
                files = String::from_utf8_lossy(&data)
                    .split_terminator('\0')
                    .map(|path| crate::log::sanitize(path).replace(['\n', '\t'], " "))
                    .collect();
                lines.extend(
                    files
                        .iter()
                        .map(|file| (Style::file as TextStyle, file.clone())),
                );
            }
        }
        self.context.extend(context().cloned());
        self.repos.push(Repo {
            action,
            files,
            checkout_note: git_items
                .iter()
                .find(|notice| {
                    matches!(
                        notice.status,
                        Status::Local | Status::Skipped | Status::Warning
                    )
                })
                .and_then(Notice::public_message)
                .map(crate::log::sanitize),
            place,
            lines,
            cloned: clone,
            moved: git_items
                .iter()
                .any(|item| matches!(item.status, Status::Planned | Status::Done)),
            switched: git_items.iter().find_map(|item| item.switched.clone()),
            problems: git_items
                .iter()
                .filter(|item| item.status == Status::Problem)
                .cloned()
                .collect(),
        });
    }

    /// The last repository is new on this computer.
    pub(super) fn cloned(&mut self) {
        if let Some(repo) = self.repos.last_mut() {
            repo.cloned = true;
        }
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
            format!("{PATH}{}", config::short(&audit.directory)),
        )];
        let mut notices = audit
            .items
            .iter()
            .filter(|item| item.repo.is_none())
            .collect::<Vec<_>>();
        notices.sort_by_key(|notice| matches!(notice.status, Status::Fine | Status::Info));
        let mut attention = false;
        for item in notices {
            attention |= append_notice(
                &mut lines,
                item,
                self.verbose || item.status == Status::Info,
            );
        }
        let mut repos = std::mem::take(&mut self.repos);
        let mut found = std::mem::take(&mut self.context);
        found.extend(
            audit
                .items
                .iter()
                .filter(|item| item.repo.is_none())
                .cloned(),
        );
        repos.sort_by_key(|repo| repo.action);
        if !has_repositories && !attention {
            lines.push((
                Style::dim,
                "No repository actions for this workspace.".into(),
            ));
        }
        self.workspaces.push(Workspace {
            name: if self.repo_only {
                repos
                    .first()
                    .map_or_else(|| audit.name.clone(), |repo| repo.place.clone())
            } else {
                audit.name.clone()
            },
            lines,
            attention,
            repos,
            notices: found,
        });
    }

    pub(super) fn unreadable(&mut self, workspaces: &[Unreadable]) {
        self.unreadable = workspaces.to_vec();
    }

    /// The recorded commits have reached the remote after the sync.
    pub(super) fn sent(&mut self) {
        self.delivered.failed = false;
        self.delivered.sent = true;
        // What was refused is still to save.
        let unsent = self.unsent.take();
        self.archive_problems
            .retain(|item| Some(&item.message) != unsent.as_ref());
        let mut lines: Vec<(TextStyle, String)> =
            vec![(Style::text, "Archive push confirmed.".into())];
        let mut attention = false;
        for item in &self.archive_problems {
            attention |= append_notice(&mut lines, item, self.verbose);
        }
        self.delivery = Some((lines, attention));
    }

    /// What the archive did in a real sync, for the rows and the summary.
    pub(super) fn outcome(
        &mut self,
        delivered: Delivered,
        notes: &[String],
        unsent: Option<&String>,
    ) {
        self.delivered = delivered;
        self.unsent = unsent.cloned();
        self.archive_notes = notes.to_vec();
    }

    /// The results in the shell. The screen opens with the same rows.
    pub(super) fn results(&self, style: &Style) -> Brief {
        self.brief(None, self.delivered, false, style)
    }

    pub(super) fn plan(&self, target: &Target<'_>, style: &Style) -> Brief {
        self.brief(Some(target), Delivered::default(), false, style)
    }

    pub(super) fn programs(&mut self, audit: &Audit) {
        self.programs = self.relevant(audit);
    }

    pub(super) fn branches(&mut self, audit: &Audit, deleted: usize) {
        self.branches = self.relevant(audit);
        self.deleted_branches += deleted;
    }

    pub(super) fn shared(&mut self, audit: &Audit) {
        self.shared = Some(self.relevant(audit));
    }

    /// What a person has to read: changes and problems, not what is in place.
    fn relevant(&self, audit: &Audit) -> Vec<Notice> {
        audit
            .items
            .iter()
            .filter(|item| {
                self.verbose
                    || !matches!(item.status, Status::Fine | Status::Info | Status::Current)
            })
            .cloned()
            .collect()
    }

    fn shared_rows<A>(&self, group: &str, style: &Style) -> Vec<Finding<A>> {
        let Some(shared) = &self.shared else {
            return Vec::new();
        };
        let mut rows = notice_rows(shared, group, "settings", style).collect::<Vec<_>>();
        if rows.is_empty() {
            let text = if self.dry {
                "Nothing to change"
            } else {
                "Shared files up to date"
            };
            rows.push(Finding {
                group: group.to_owned(),
                mark: (Style::dim, style.ok_icon().into()),
                label: text.into(),
                attention: false,
                panes: vec![Pane {
                    title: "Shared files".into(),
                    lines: vec![(
                        Style::text,
                        "Files, agents, plugins and commands match.".into(),
                    )],
                }],
                buttons: Vec::new(),
                choices: Vec::new(),
            });
        }
        rows
    }

    fn program_rows<A>(&self, group: &str, style: &Style) -> impl Iterator<Item = Finding<A>> {
        notice_rows(&self.programs, group, "mise", style)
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
            let problems = audit.items.iter();
            let problems = problems.filter(|item| item.status == Status::Problem);
            self.archive_problems = problems.cloned().collect();
        }
        self.delivery = Some((lines, attention));
    }

    pub(super) fn overview(&self) -> String {
        let shared = self.shared.as_ref().map(|items| {
            let count = |status| items.iter().filter(|item| item.status == status).count();
            let (changed, word) = if self.dry {
                (count(Status::Planned), "to change")
            } else {
                (count(Status::Done), "changed")
            };
            let problems = match count(Status::Problem) {
                0 => String::new(),
                problems => format!(" · {problems} to fix"),
            };
            format!("shared files: {changed} {word}{problems}")
        });
        match shared {
            Some(shared) if self.workspaces.is_empty() => shared,
            Some(shared) => format!("{shared} · {}", self.repositories()),
            None => self.repositories(),
        }
    }

    fn repositories(&self) -> String {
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
        let mut overview = format!(
            "{} blocked · {} skipped · {} clone · {} update · {} unchanged",
            count(Action::Blocked),
            count(Action::Skipped),
            count(Action::Clone),
            count(Action::Update),
            count(Action::RemoteCheck)
        );
        let unverified = count(Action::Unverified);
        if unverified > 0 {
            overview.push_str(&format!(" · {unverified} unverified"));
        }
        overview
    }

    pub(super) fn confirm(
        &self,
        browser: ScanBrowser,
        scope: &str,
        target: &Target<'_>,
        style: &Style,
    ) -> Result<Decision> {
        let mut report = self.steps(scope, target, style, true);
        let quiet = self.verified_current
            && !target.local
            && self.repo_only
            && !target.blocked
            && !target.changed
            && target.notes.is_empty()
            && self.branches.is_empty()
            && self.shared.is_none()
            && self.programs.is_empty()
            && self.totals.get(&Action::RemoteCheck) == Some(&1)
            && self.totals.len() == 1
            && self.unreadable.is_empty()
            && target.absent.is_empty()
            && self.workspaces.iter().all(|w| !w.attention)
            && !self.plan(target, style).notable;
        if quiet {
            report.summary = (Style::ok, format!("{} · Already up to date", target.name));
            report.decision = vec![Button::new("Esc", "Back", Decision::Cancel)];
            report.findings.truncate(1);
            let first = &mut report.findings[0];
            first.label = target.name.into();
            first.panes[0].title = "Already up to date".into();
            first.panes[0].lines =
                vec![(Style::text, "Code and local context are up to date.".into())];
        }
        // Start from the row that needs a decision.
        let mut cursor = report
            .findings
            .iter()
            .position(|finding| finding.attention && self.totals.contains_key(&Action::Blocked))
            .unwrap_or_default();
        Ok(browser
            .findings(&report, &mut cursor, style)?
            .unwrap_or(Decision::Cancel))
    }

    /// The plan in the shell: the same steps and words as the screen of the app.
    pub(super) fn print(&self, scope: &str, target: &Target<'_>, style: &Style, width: usize) {
        let report = self.steps(scope, target, style, false);
        println!("\n {}", style.title("Sync plan"));
        println!(" {}", (report.summary.0)(style, &report.summary.1));
        Self::print_details(&report, style, width, self.verbose);
    }

    pub(super) fn print_details<A>(
        report: &Report<'_, A>,
        style: &Style,
        width: usize,
        verbose: bool,
    ) {
        let mut group = "";
        // The full text has every step: it does not need the short one.
        for finding in &report.findings[1..] {
            if finding.group != group {
                group = &finding.group;
                println!("\n {}", style.title(group));
            }
            let (tone, mark) = &finding.mark;
            println!("   {} {}", tone(style, mark), style.text(&finding.label));
            if !finding.attention && !verbose {
                continue;
            }
            for (tone, text) in finding.panes.iter().flat_map(|pane| &pane.lines) {
                let known = text.is_empty()
                    || HEADINGS.contains(&text.as_str())
                    || finding.label.ends_with(text.as_str())
                    || (text.starts_with(PATH) && !verbose);
                if !known {
                    for line in crate::report::wrap_words(text, width.saturating_sub(7)) {
                        println!("       {}", tone(style, &line));
                    }
                }
            }
        }
        println!();
    }

    /// The effects in the order they happen. The decision covers all of them.
    pub(super) fn steps(
        &self,
        scope: &str,
        target: &Target<'_>,
        style: &Style,
        concise: bool,
    ) -> Report<'static, Decision> {
        let host = target.overview.host();
        let behind = target
            .overview
            .branch
            .as_ref()
            .map_or(0, |branch| branch.behind);
        let remote = target.overview.branch.is_some();
        let save = target.files.len();
        let paused = target.paused();
        let mut step = 0;
        let mut group = |title: String| {
            if concise {
                return title;
            }
            step += 1;
            format!("{step}. {title}")
        };
        let row = |group: String, mark: Line, label: String, lines: Vec<Line>| Finding {
            group,
            mark,
            label: label.clone(),
            attention: false,
            panes: vec![Pane {
                title: label,
                lines,
            }],
            buttons: Vec::new(),
            choices: Vec::new(),
        };
        let mut glance = self.plan(target, style).finding(style, true);
        if self.repo_only {
            glance.panes[0].title = "Checkout and local context".into();
        }
        let lines = &mut glance.panes[0].lines;
        if let Some(branch) = &target.overview.branch {
            if branch.ahead > 0 && !paused && !target.merging {
                lines.push((
                    Style::warn,
                    format!(
                        "{} Archive push includes all pending commits across workspaces.",
                        style.ahead()
                    ),
                ));
            }
            for (files, icon, direction) in [
                (&branch.incoming, style.behind(), "Incoming archive files"),
                (&branch.outgoing, style.ahead(), "Outgoing archive files"),
            ] {
                if !files.is_empty() {
                    lines.push((Style::repo, format!("{icon} {direction}")));
                    for file in files {
                        lines.push((
                            Style::file,
                            format!("  {}", crate::log::sanitize(&file.path)),
                        ));
                    }
                }
            }
        }
        for (_, mark, file) in &target.files {
            lines.push((
                Style::file,
                format!("{mark} Save to archive · {}", crate::log::sanitize(file)),
            ));
        }
        self.code_files(lines, style);
        let mut findings = vec![glance];
        if remote && (!concise || !target.refreshed || behind > 0) {
            let (tone, label, detail): (TextStyle, String, String) = if !target.refreshed {
                (
                    Style::warn,
                    format!(
                        "{host} not contacted, state {}",
                        target.overview.freshness()
                    ),
                    "The sync contacts it before changing anything.".into(),
                )
            } else if behind > 0 {
                (
                    Style::cyan,
                    plural(behind, "commit"),
                    "If they change what this sync covers, the plan is shown again before applying it.".into(),
                )
            } else {
                (
                    Style::dim,
                    "Nothing new".into(),
                    format!("Compared with {host} just now."),
                )
            };
            let mut receive = row(
                group(if concise {
                    format!("Receive archive from {host}")
                } else {
                    format!("Receive the archive from {host} · pull")
                }),
                (tone, style.behind().into()),
                label,
                vec![(Style::text, detail)],
            );
            receive.attention = !target.refreshed;
            let place = receive.group.clone();
            findings.push(receive);
            if paused {
                let files = target.overview.both_sides().into_iter().collect::<Vec<_>>();
                let mut item = row(
                    place.clone(),
                    (Style::warn, style.warning_icon().into()),
                    "Changed on both sides: your version is saved here, nothing is sent".into(),
                    files
                        .iter()
                        .map(|file| (Style::file as TextStyle, crate::log::sanitize(file)))
                        .chain([(
                            Style::command as TextStyle,
                            crate::check::archive::align(target.archive),
                        )])
                        .collect(),
                );
                item.attention = true;
                findings.push(item);
            }
            let incoming = target
                .overview
                .branch
                .as_ref()
                .map_or(&[][..], |branch| &branch.incoming);
            for file in incoming.iter().take(INCOMING) {
                findings.push(row(
                    place.clone(),
                    (file.change.tone(), file.change.mark().into()),
                    crate::log::sanitize(&file.path),
                    vec![(Style::text, "Arrives with the archive.".into())],
                ));
            }
            if incoming.len() > INCOMING {
                findings.push(row(
                    place,
                    (Style::dim, style.behind().into()),
                    format!("{} more", plural(incoming.len() - INCOMING, "file")),
                    Vec::new(),
                ));
            }
        }
        if self.shared.is_some() {
            let place = group("Apply the shared files to this computer".into());
            findings.extend(self.shared_rows(&place, style));
            let arriving = target
                .overview
                .branch
                .iter()
                .flat_map(|branch| &branch.incoming);
            if arriving
                .clone()
                .any(|file| crate::archive::shared_path(&file.path))
            {
                let mut item = row(
                    place,
                    (Style::cyan, style.preview().into()),
                    "New shared files arrive with the archive and are applied too".into(),
                    vec![(
                        Style::text,
                        "They are listed in the first step. A sync that asks shows its plan again once they are here.".into(),
                    )],
                );
                item.attention = true;
                findings.push(item);
            }
        }
        let code =
            if self.workspaces.is_empty() && target.notes.is_empty() && target.absent.is_empty() {
                String::new()
            } else {
                group(
                    if concise {
                        "Code and links"
                    } else {
                        "Update code and links on this computer"
                    }
                    .into(),
                )
            };
        for mut finding in self.rows(&Vec::new, style) {
            finding.group.clone_from(&code);
            findings.push(finding);
        }
        for note in &target.notes {
            let mut item = row(
                code.clone(),
                (Style::cyan, style.preview().into()),
                note.trim().to_owned(),
                Vec::new(),
            );
            item.attention = true;
            findings.push(item);
        }
        if !target.absent.is_empty() {
            findings.push(row(
                code.clone(),
                (Style::dim, style.absent().into()),
                format!(
                    "Not on this computer, left out: {}",
                    target.absent.join(", ")
                ),
                vec![(Style::command, "eng sync <workspace>".into())],
            ));
        }
        if !self.repo_only {
            let archive = if concise {
                group(format!("Save to archive · {}", plural(save, "file")))
            } else {
                group(format!(
                    "Save the archive on this computer · {}",
                    if save == 0 {
                        "no files".into()
                    } else {
                        format!("commit {}", plural(save, "file"))
                    }
                ))
            };
            if target.merging {
                let mut item = row(
                    archive.clone(),
                    (Style::error, style.error_icon().into()),
                    MERGING.into(),
                    Vec::new(),
                );
                item.attention = true;
                findings.push(item);
            }
            for (tone, mark, path) in &target.files {
                findings.push(row(
                    archive.clone(),
                    (*tone, (*mark).into()),
                    if concise {
                        path.strip_prefix("workspaces/").unwrap_or(path).into()
                    } else {
                        path.clone()
                    },
                    vec![
                        (Style::file, path.clone()),
                        (
                            Style::text,
                            "Compare it in Archive before syncing to read the difference.".into(),
                        ),
                    ],
                ));
            }
            if save == 0 && !concise {
                findings.push(row(
                    archive,
                    (Style::dim, style.ok_icon().into()),
                    "Nothing to save".into(),
                    Vec::new(),
                ));
            }
            let commits = target.commits();
            let send_title = format!("Push private archive to {host}");
            let (send, mark, label, detail): (String, TextStyle, String, &str) = if !remote {
                (
                    group("Nothing is sent".into()),
                    Style::warn,
                    "No remote configured".into(),
                    "The archive stays on this computer.",
                )
            } else if paused {
                (
                    group(send_title),
                    Style::warn,
                    "Paused: both sides have new commits".into(),
                    "Open Archive to read how to align them.",
                )
            } else if commits > 0 {
                (
                    group(send_title),
                    Style::repo,
                    plural(commits, "commit"),
                    "All pending archive commits go to the remote, including those from other workspaces. Project code stays local.",
                )
            } else {
                (group(send_title), Style::dim, "Nothing to send".into(), "")
            };
            if !concise || commits > 0 || paused || !remote {
                findings.push(row(
                    send,
                    (mark, style.ahead().into()),
                    label,
                    vec![(Style::text, detail.into())],
                ));
            }
        }
        if !self.programs.is_empty() {
            findings.extend(self.program_rows(&group("Install programs with mise".into()), style));
        }

        let skipped = self
            .totals
            .get(&Action::Blocked)
            .copied()
            .unwrap_or_default();
        let summary: Line = if target.changed {
            (
                Style::warn as TextStyle,
                format!(
                    "{} The archive changed. This is the new plan.",
                    style.warning_icon()
                ),
            )
        } else if target.blocked {
            (
                Style::error,
                format!("{} Sync cannot start. {scope}", style.error_icon()),
            )
        } else if skipped > 0 {
            (
                Style::warn,
                format!(
                    "{} {} skipped, the rest goes on. {scope}",
                    style.warning_icon(),
                    plural(skipped, "repo")
                ),
            )
        } else if self.repo_only && !target.local {
            (
                Style::text,
                format!("{} · No archive pull, commit or push.", target.name),
            )
        } else {
            (
                Style::text,
                format!(
                    "Review before applying{}. {scope}",
                    if target.local {
                        ". Last known state of the remotes"
                    } else {
                        ""
                    }
                ),
            )
        };
        let mut decision = vec![Button::new("Esc", "Cancel", Decision::Cancel)];
        if !target.blocked {
            decision.push(Button::new(
                "",
                format!("Apply sync to {}", target.name),
                Decision::Apply,
            ));
        }
        if let Some(name) = target.repair {
            decision.push(
                Button::new("o", format!("Fix address of {name}"), Decision::Repair)
                    .suggested("this repo points to another address"),
            );
        }
        Report {
            title: title(true),
            summary,
            findings,
            decision,
            choosing: false,
        }
    }

    fn code_files(&self, lines: &mut Vec<Line>, style: &Style) {
        for repo in self.workspaces.iter().flat_map(|w| &w.repos) {
            if let Some(reason) = &repo.checkout_note {
                lines.push((Style::warn, format!("{} · {reason}", repo.place)));
            }
            if repo.files.is_empty() {
                continue;
            }
            lines.push((
                Style::cyan,
                format!("{} Code · {}", style.behind(), repo.place),
            ));
            lines.extend(
                repo.files
                    .iter()
                    .map(|file| (Style::file as TextStyle, format!("  {file}"))),
            );
        }
    }

    /// One row per repository, then the files and links of its workspace.
    fn rows<A>(&self, buttons: &dyn Fn() -> Vec<Button<A>>, style: &Style) -> Vec<Finding<A>> {
        let mut findings = Vec::new();
        for workspace in &self.workspaces {
            let group = format!(
                "{} · {}",
                workspace.name,
                plural(workspace.repos.len(), "repo")
            );
            for repo in &workspace.repos {
                let cloned = repo.cloned && repo.action == Action::Changed;
                let label = if cloned {
                    "Cloned"
                } else {
                    repo.action.label()
                };
                findings.push(Finding {
                    group: group.clone(),
                    mark: (repo.action.tone(), repo.action.icon(style).into()),
                    label: format!("{} · {label}", repo.place),
                    attention: matches!(
                        repo.action,
                        Action::Blocked | Action::Skipped | Action::Unverified
                    ) || self.dry
                        && matches!(repo.action, Action::Clone | Action::Update),
                    panes: vec![Pane {
                        title: repo.place.clone(),
                        lines: repo.lines.clone(),
                    }],
                    buttons: buttons(),
                    choices: Vec::new(),
                });
            }
            if workspace.lines.len() > 1 || workspace.repos.is_empty() {
                findings.push(Finding {
                    group,
                    mark: status_mark(workspace.attention, style),
                    label: format!("{} · files and links", workspace.name),
                    attention: workspace.attention,
                    panes: vec![Pane {
                        title: workspace.name.clone(),
                        lines: workspace.lines.clone(),
                    }],
                    buttons: buttons(),
                    choices: Vec::new(),
                });
            }
        }
        findings
    }

    pub(super) fn affected(&self) -> std::collections::BTreeSet<&str> {
        self.workspaces
            .iter()
            .flat_map(|workspace| {
                workspace
                    .repos
                    .iter()
                    .map(|repo| repo.place.as_str())
                    .chain(std::iter::once(workspace.name.as_str()))
            })
            .collect()
    }
    pub(super) fn is_preview(&self) -> bool {
        self.dry
    }

    /// Results of a real sync, or the static preview opened from the CLI.
    pub(super) fn report(
        &self,
        scope: &str,
        retry: bool,
        notice: Option<Line>,
        style: &Style,
    ) -> Report<'static, Choice> {
        let buttons = || {
            if retry {
                vec![Button::new("p", "Send recorded commits", Choice::Retry)]
            } else {
                Vec::new()
            }
        };
        let mut findings = self.shared_rows("Shared files", style);
        findings.extend(self.rows(&buttons, style));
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
                choices: Vec::new(),
            };
            // A failed delivery comes first: it is the one thing left to do.
            if *attention {
                findings.insert(0, delivery);
            } else {
                findings.push(delivery);
            }
        }
        findings.extend(self.program_rows("Programs", style));
        findings.extend(notice_rows(
            &self.branches,
            "Finished branches",
            "git",
            style,
        ));
        let summary = notice.unwrap_or_else(|| {
            let attention = self
                .programs
                .iter()
                .chain(self.shared.iter().flatten())
                .any(|item| item.status == Status::Problem)
                || self.totals.contains_key(&Action::Blocked)
                || self.totals.contains_key(&Action::Skipped)
                || self
                    .delivery
                    .as_ref()
                    .is_some_and(|(_, attention)| *attention);
            let (tone, icon) = status_mark(attention, style);
            let outcome = if self.delivered.failed && retry {
                "Archive push failed · Commits kept locally"
            } else if self.delivered.failed {
                "Archive push unconfirmed"
            } else if attention {
                "Needs attention"
            } else {
                "Sync complete"
            };
            let cleanup = if self.deleted_branches == 0 {
                String::new()
            } else {
                let noun = if self.deleted_branches == 1 {
                    "branch"
                } else {
                    "branches"
                };
                format!(" · {} local {noun} deleted", self.deleted_branches)
            };
            (tone, format!("{icon} {outcome}{cleanup} · {scope}"))
        });
        Report {
            title: title(self.dry),
            summary,
            findings: {
                let mut glance = self
                    .brief(None, self.delivered, retry, style)
                    .finding(style, false);
                self.code_files(&mut glance.panes[0].lines, style);
                glance.buttons = buttons();
                if !self.dry && self.repo_only && findings.len() == 1 {
                    findings[0].group = "Results".into();
                    if self.deleted_branches > 0 || !self.archive_notes.is_empty() {
                        findings[0].panes.extend(glance.panes);
                    }
                } else {
                    findings.insert(0, glance);
                }
                findings
            },
            decision: Vec::new(),
            choosing: false,
        }
    }
}

fn notice_rows<A>(
    items: &[Notice],
    group: &str,
    place: &'static str,
    style: &Style,
) -> impl Iterator<Item = Finding<A>> {
    items.iter().map(move |item| {
        let mut item = item.clone();
        item.message = style.message(&item.message);
        let mut lines = Vec::new();
        append_notice(&mut lines, &item, true);
        let area = item.area.map(crate::workspace_checks::Area::label);
        let place = item.owner.as_deref().or(area).unwrap_or(place);
        let (tone, attention): (TextStyle, bool) = match item.status {
            Status::Problem => (Style::error, true),
            Status::Warning | Status::Local | Status::Skipped => (Style::warn, true),
            Status::Planned => (Style::cyan, true),
            _ => (Style::ok, false),
        };
        Finding {
            group: group.to_owned(),
            mark: (tone, notice_icon(item.status, style).into()),
            label: format!("{place} · {}", item.message),
            attention,
            panes: vec![Pane {
                title: place.to_owned(),
                lines,
            }],
            buttons: Vec::new(),
            choices: Vec::new(),
        }
    })
}

fn status_mark(attention: bool, style: &Style) -> Line {
    if attention {
        (Style::warn, style.warning_icon().into())
    } else {
        (Style::ok, style.ok_icon().into())
    }
}

fn notice_icon(status: Status, style: &Style) -> &'static str {
    match status {
        Status::Problem => style.error_icon(),
        Status::Warning | Status::Local | Status::Skipped => style.warning_icon(),
        Status::Planned | Status::Done => style.done_icon(),
        _ => style.ok_icon(),
    }
}

/// Starts the line with the folder of a step.
const PATH: &str = "Path   ";

const HEADINGS: [&str; 9] = [
    "Planned",
    "Changed",
    "Up to date",
    "To fix",
    "Skipped",
    "Warning",
    "Next step",
    "Passed",
    "Info",
];

fn append_notice(lines: &mut Vec<(TextStyle, String)>, notice: &Notice, verbose: bool) -> bool {
    let (heading, tone): (&str, TextStyle) = match notice.status {
        Status::Planned => ("Planned", Style::cyan),
        Status::Done => ("Changed", Style::ok),
        Status::Current => ("Up to date", Style::dim),
        Status::Problem => ("To fix", Style::error),
        Status::Local | Status::Skipped => ("Skipped", Style::warn),
        Status::Warning => ("Warning", Style::warn),
        Status::Fine if verbose => ("Passed", Style::ok),
        Status::Info if verbose && notice.is_public() => ("Info", Style::dim),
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
    !matches!(notice.status, Status::Current | Status::Fine | Status::Info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plan_of_the_shell_knows_every_heading_of_a_finding() {
        for status in [
            Status::Planned,
            Status::Done,
            Status::Current,
            Status::Problem,
            Status::Local,
            Status::Skipped,
            Status::Warning,
            Status::Fine,
            Status::Info,
        ] {
            let mut notice = Notice::new(None, status, "message");
            notice.suggestion = Some("command".into());
            let mut lines = Vec::new();
            append_notice(&mut lines, &notice, true);
            let shown = lines
                .iter()
                .map(|(_, text)| text.as_str())
                .filter(|text| !text.is_empty() && !HEADINGS.contains(text))
                .collect::<Vec<_>>();
            assert_eq!(shown, ["message", "command"]);
        }
    }
}
