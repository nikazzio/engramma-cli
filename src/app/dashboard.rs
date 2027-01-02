use super::{Next, workspace};
use crate::report::plural;
use crate::workspace_checks::{Audit, AuditScope};
use crate::{
    Error, Result, archive,
    archive_overview::{File, Overview, in_repo},
    check, checkout,
    config::{self, Config, ProjectRepository, Workspace},
    git::Repository,
    mise::Mise,
    picker::{
        AppSession, Button, Line, Pane, TextStyle,
        board::{
            self, Action, Kind, Row, State, fact,
            overview::{Cause, Issue},
        },
    },
    programs::List,
    project_sync, review,
    style::Style,
    workspace_picker::{CheckoutState, repo_status},
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Target {
    Overview,
    Archive,
    Local,
    Workspace(String),
    Repo(String, String),
    Shared,
    Section(&'static str),
    Setup,
    Problem(String),
}

struct CheckFinding {
    address_owner: Option<Target>,
    lines: Vec<Line>,
}

/// Keep the summary on the checked row and copy repository findings to their
/// owners. A broader check supersedes older findings for the repos it inspected.
fn remember_check(
    checks: &mut BTreeMap<Target, Vec<CheckFinding>>,
    scope: &Target,
    audits: &[Audit],
    style: &Style,
) {
    checks.remove(scope);
    for audit in audits {
        match audit.scope {
            AuditScope::Archive => {
                checks.remove(&Target::Archive);
            }
            AuditScope::Workspace if !matches!(scope, Target::Repo(..)) => {
                checks.retain(
                    |target, _| !matches!(target, Target::Repo(name, _) if *name == audit.name),
                );
            }
            _ => {}
        }
    }
    crate::report::check_lines(audits, style, |audit, item, lines| {
        let address_owner = match (item.fix, &item.repo) {
            (Some(crate::workspace_checks::Fix::Repair), Some(repo)) => {
                Some(Target::Repo(audit.name.clone(), repo.clone()))
            }
            _ => None,
        };
        let mut append = |target| {
            checks.entry(target).or_default().push(CheckFinding {
                address_owner: address_owner.clone(),
                lines: lines.to_vec(),
            });
        };
        // Ahead/behind and fetch failures concern the archive branch as a whole.
        if audit.scope == AuditScope::Archive && item.owner.is_none() {
            append(Target::Archive);
            return;
        }
        append(scope.clone());
        if audit.scope == AuditScope::Workspace
            && let Some(repo) = &item.repo
            && !matches!(scope, Target::Repo(..))
        {
            append(Target::Repo(audit.name.clone(), repo.clone()));
        }
    });
}

type Catalog = Vec<(String, Workspace)>;

fn catalog(dir: &Path, config: &Config) -> Result<(Catalog, Vec<Row<Target>>)> {
    let _timer = crate::timing::phase("Filesystem catalog");
    let paths = config::workspace_paths()?;
    let mut valid = Vec::new();
    let mut problems = Vec::new();
    for name in archive::workspaces(dir)? {
        let read = || {
            if !archive::valid_workspace(&name) || name == "shared" {
                return Err(Error::fail("Invalid workspace name"));
            }
            Workspace::read(&dir.join("workspaces").join(&name), &name, config, &paths)
        };
        match read() {
            Ok(work) => valid.push((name, work)),
            Err(error) => problems.push(tool(
                &format!("{name} · Needs attention"),
                Target::Problem(format!("{name} · {}", error.message)),
                &error.message,
            )),
        }
    }
    Ok((valid, problems))
}

// Resolve once, before the first frame. Back must never trigger detection again.
fn current(catalog: &Catalog) -> Option<(usize, usize)> {
    let cwd = std::env::current_dir().ok()?;
    let root = Repository::new(&cwd).root().ok()??;
    let mut matched = None;
    for (i, (_, work)) in catalog.iter().enumerate() {
        for (j, repo) in work.repos.iter().enumerate() {
            let path = work.directory.join(&repo.folder);
            if path.canonicalize().ok().as_ref() != Some(&root) {
                continue;
            }
            if matched.is_some()
                || !repo.checkout_present(&work.directory)
                || checkout::validate(&path, &repo.url).ok()?.is_some()
            {
                return None;
            }
            matched = Some((i, j));
        }
    }
    matched
}

fn row(label: &str, target: Target, kind: Kind, title: &str, lines: Vec<Line>) -> Row<Target> {
    Row {
        issues: Vec::new(),
        location: match &target {
            Target::Workspace(name) => Some((name.clone(), None)),
            Target::Repo(name, repo) => Some((name.clone(), Some(repo.clone()))),
            _ => None,
        },
        label: label.into(),
        badges: Vec::new(),
        panes: vec![Pane {
            title: title.into(),
            lines,
        }],
        optional: Vec::new(),
        actions: Vec::new(),
        in_header: false,
        suggestion: None,
        target,
        kind,
    }
}

fn tool(label: &str, target: Target, hint: &str) -> Row<Target> {
    row(
        label,
        target,
        Kind::Tool,
        label,
        vec![(Style::text, hint.into())],
    )
}

impl Row<Target> {
    fn with_actions(
        mut self,
        actions: Vec<Button<Action>>,
        suggestion: Option<(Action, String)>,
    ) -> Self {
        self.actions = actions;
        self.suggestion = suggestion;
        self.mark_suggestion();
        self
    }
}

enum ScanJob {
    Checkout {
        index: usize,
        parents: Vec<usize>,
        path: PathBuf,
        url: String,
        archive: PathBuf,
        owner: String,
    },
    /// Programs of a workspace or of this computer.
    Programs {
        index: usize,
        parents: Vec<usize>,
        list: List,
    },
    /// Something already known that belongs to the sum of this computer.
    Known(usize, String),
}

fn archive_row(dir: &Path, overview: &Overview, style: &Style) -> Row<Target> {
    let mut lines = vec![(Style::file as TextStyle, config::short(dir))];
    lines.extend(overview.summary(style));
    let mut item = row("Archive", Target::Archive, Kind::Archive, "Archive", lines);
    item.badges = overview.badges(style);
    if overview.diverged() {
        let both = overview.both_sides().len();
        item.panes.push(Pane {
            title: "Needs your decision".into(),
            lines: vec![
                (
                    Style::warn,
                    format!(
                        "Both sides have new commits. {} changed on both.",
                        plural(both, "file")
                    ),
                ),
                (Style::text, "Sending is paused. Nothing is lost.".into()),
            ],
        });
    }
    if overview.to_save() > 0 {
        let mut lines = overview
            .local
            .iter()
            .map(|(area, files)| {
                (
                    Style::text as TextStyle,
                    format!("{area} · {}", plural(files.len(), "file")),
                )
            })
            .collect::<Vec<_>>();
        if lines.len() > 5 {
            let more = lines.len() - 4;
            lines.truncate(4);
            lines.push((Style::dim, format!("+ {more} more")));
        }
        item.panes.push(Pane {
            title: "To save here".into(),
            lines,
        });
    }
    item.optional.push(Pane {
        title: "Two separate steps".into(),
        lines: vec![
            (Style::text, "Save   commits files on this computer".into()),
            (
                Style::text,
                format!("Send   pushes saved commits to {}", overview.host()),
            ),
        ],
    });
    let (ahead, behind) = overview
        .branch
        .as_ref()
        .map_or((0, 0), |branch| (branch.ahead, branch.behind));
    let reason = if overview.diverged() {
        Some("needs your decision".to_owned())
    } else if overview.to_save() > 0 {
        Some(format!("{} to save", plural(overview.to_save(), "file")))
    } else if ahead > 0 {
        Some(format!("{} to send", plural(ahead, "commit")))
    } else {
        (behind > 0).then(|| format!("{} to receive", plural(behind, "commit")))
    };
    let failed = overview
        .branch
        .as_ref()
        .is_some_and(|branch| branch.failed.is_some());
    if failed {
        item.panes.push(Pane {
            title: "Archive refresh failed".into(),
            lines: vec![
                (
                    Style::warn,
                    format!("Last known state · {}", overview.freshness()),
                ),
                (Style::command, "f  Refresh archive".into()),
            ],
        });
    }
    item.in_header = true;
    let mut actions = vec![Button::new("a", "Archive actions", Action::Review)];
    if overview.branch.is_some() {
        actions.push(Button::new("f", "Refresh state", Action::Refresh));
    }
    let advice = if failed {
        Some((Action::Refresh, "Check the archive remote again".into()))
    } else {
        reason.map(|reason| (Action::Review, reason))
    };
    item.with_actions(actions, advice)
}

/// Label and command of the runs that each row reports.
const RUNS: [(&str, &str); 2] = [("Check", "check"), ("Sync", "sync")];

/// Keep archive changes and historical results separate from live checkout facts.
fn context_panels(
    row: &mut Row<Target>,
    files: Option<&[File]>,
    runs: &crate::log::LastRuns,
    style: &Style,
) -> usize {
    let (area, repo, scope) = match &row.target {
        Target::Repo(name, repo) => (name.as_str(), Some(repo.as_str()), "this repository"),
        Target::Workspace(name) => (name.as_str(), None, "this workspace"),
        Target::Shared => ("shared", None, "shared files"),
        _ => unreachable!(),
    };
    let relevant = files
        .unwrap_or_default()
        .iter()
        .filter(|file| repo.is_none_or(|repo| in_repo(&file.path, area, repo)))
        .collect::<Vec<_>>();
    let count = relevant.len();
    let mut lines: Vec<Line> = Vec::new();
    if files.is_none() {
        lines.push((Style::warn, "Archive status unavailable".into()));
    } else if count == 0 {
        lines.push((Style::dim, "No files to save".into()));
    } else {
        row.badges.push((Style::warn, format!("{count} unsaved")));
        let prefix = format!("workspaces/{area}/");
        lines.push((
            Style::warn,
            format!("{} {} to save", style.present(), plural(count, "file")),
        ));
        for file in relevant.iter().take(4) {
            let path = file.path.strip_prefix(&prefix).unwrap_or(&file.path);
            lines.push((
                Style::text,
                format!("  {:<9} {}", file.change.name(), crate::log::sanitize(path)),
            ));
        }
        if count > 4 {
            lines.push((
                Style::dim,
                format!("  + {} more · a Archive actions", count - 4),
            ));
        }
    }
    row.panes.push(Pane {
        title: format!("Archive · {scope}"),
        lines,
    });
    let mut history: Vec<Line> = RUNS
        .into_iter()
        .filter_map(|(label, command)| {
            runs.scoped_line(command, area, repo, style)
                .map(|line| fact(label, line))
        })
        .collect();
    if history.is_empty() {
        history.push((
            Style::dim,
            if repo.is_some() {
                "No check or sync run for this repository alone.".into()
            } else {
                format!("No check or sync recorded for {scope}.")
            },
        ));
    }
    row.panes.push(Pane {
        title: "Last runs".into(),
        lines: history,
    });
    count
}

fn workspace_actions() -> Vec<Button<Action>> {
    let mut actions = target_actions();
    actions.push(Button::new("+", "Add repository", Action::AddRepository));
    actions
}

fn target_actions() -> Vec<Button<Action>> {
    vec![
        Button::new("s", "Sync", Action::Sync),
        Button::new("c", "Check", Action::Check),
        Button::new("a", "Archive actions", Action::Review),
    ]
}

fn dashboard(
    style: &Style,
    catalog: &Catalog,
    archive: Option<&Path>,
    overview: Option<&Overview>,
    problems: Vec<Row<Target>>,
    known: Vec<String>,
) -> (Vec<Row<Target>>, Vec<ScanJob>) {
    let mut jobs = Vec::new();
    // After the checkouts, so their state appears first.
    let mut programs = Vec::new();
    let mut rows = Vec::new();
    if let Some(dir) = archive {
        rows.push(row(
            "Overview",
            Target::Overview,
            Kind::Overview,
            "Overview",
            Vec::new(),
        ));
        let archive_index = rows.len();
        rows.push(overview.map_or_else(
            || {
                let mut item = row(
                    "Archive",
                    Target::Archive,
                    Kind::Archive,
                    "Archive",
                    vec![
                        (Style::file, config::short(dir)),
                        (
                            Style::warn,
                            "Status unavailable. Check This computer.".into(),
                        ),
                    ],
                );
                item.badges = vec![(Style::warn, style.warning_icon().into())];
                item.with_actions(
                    vec![Button::new("a", "Review changes", Action::Review)],
                    None,
                )
            },
            |overview| archive_row(dir, overview, style),
        ));
        let everything = rows.len();
        let runs = crate::log::LastRuns::read();
        let present = catalog
            .iter()
            .filter(|(_, work)| work.directory.is_dir())
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>();
        let mut local = row(
            "All workspaces + shared",
            Target::Local,
            Kind::Local,
            "Everything on this computer",
            vec![(
                Style::dim,
                format!(
                    "Includes shared files and {} present here. Absent workspaces are skipped.",
                    plural(present.len(), "workspace")
                ),
            )],
        );
        local.panes.push(Pane {
            title: "Last runs".into(),
            lines: RUNS
                .map(|(label, command)| fact(label, runs.latest_line(command, &present, style)))
                .into(),
        });
        local.optional.push(Pane {
            title: "Run history".into(),
            lines: vec![runs.history()],
        });
        for message in known {
            local.issues.push(Issue::new(Cause::Blocked, &message));
            jobs.push(ScanJob::Known(everything, message));
        }
        if overview.is_some_and(Overview::diverged) {
            jobs.push(ScanJob::Known(
                everything,
                "archive needs your decision".into(),
            ));
        }
        jobs.extend(problems.iter().filter_map(|row| match &row.target {
            Target::Problem(message) => Some(ScanJob::Known(everything, message.clone())),
            _ => None,
        }));
        local = local.with_actions(
            vec![
                Button::new("s", "Sync all", Action::Sync),
                Button::new("c", "Check all", Action::Check),
                Button::new("n", "New workspace", Action::NewWorkspace),
            ],
            catalog.is_empty().then(|| {
                (
                    Action::NewWorkspace,
                    "the archive has no workspace yet".into(),
                )
            }),
        );
        rows.push(local);
        let shared_row = rows.len();
        let mut shared = row(
            "Shared files",
            Target::Shared,
            Kind::Shared,
            "Shared files",
            vec![(
                Style::text,
                "Rules, agent settings, skills and programs of every computer.".into(),
            )],
        );
        let pending = context_panels(
            &mut shared,
            overview.map(|o| o.area_files("shared")),
            &runs,
            style,
        );
        let suggestion = (pending > 0).then(|| {
            (
                Action::Review,
                format!("{} to save", plural(pending, "file")),
            )
        });
        rows.push(shared.with_actions(target_actions(), suggestion));
        for (name, work) in catalog {
            let parent = rows.len();
            let files = overview.map_or(&[][..], |overview| overview.area_files(name));
            let states: Vec<_> = work
                .repos
                .iter()
                .map(|repo| repo_status(work, repo))
                .collect();
            let count = |state| states.iter().filter(|s| **s == state).count();
            let here = count(CheckoutState::Cloned);
            let missing = count(CheckoutState::Missing);
            let present = work.directory.is_dir();
            let lines = vec![
                (Style::dim as TextStyle, config::short(&work.directory)),
                fact(
                    "Code",
                    if present {
                        (
                            Style::text,
                            format!("{here} of {} cloned", plural(states.len(), "repo")),
                        )
                    } else {
                        (
                            Style::dim,
                            format!(
                                "{} not on this computer · {}",
                                style.absent(),
                                plural(states.len(), "repo")
                            ),
                        )
                    },
                ),
            ];
            let mut item = row(
                name,
                Target::Workspace(name.clone()),
                Kind::Workspace,
                &format!("Workspace · {name}"),
                lines,
            );
            if !present {
                item.badges = vec![(Style::dim, format!("{} Not here", style.absent()))];
            } else if missing > 0 {
                item.badges = vec![(Style::dim, format!("{}{missing}", style.absent()))];
            }
            context_panels(&mut item, overview.map(|_| files), &runs, style);
            // A workspace just created has only new files.
            let created = !files.is_empty() && files.iter().all(|file| file.untracked);
            let advice = if states.is_empty() && created {
                Some((Action::AddRepository, "no repository yet".into()))
            } else if !files.is_empty() {
                Some((
                    Action::Review,
                    format!("{} to save", plural(files.len(), "file")),
                ))
            } else {
                (missing > 0).then(|| {
                    (
                        Action::Sync,
                        format!("{} not cloned", plural(missing, "repo")),
                    )
                })
            };
            rows.push(item.with_actions(workspace_actions(), advice));
            if present {
                programs.push(ScanJob::Programs {
                    index: parent,
                    parents: vec![everything],
                    list: List::workspace(dir, name, &work.directory),
                });
            }
            for (repo, state) in work.repos.iter().zip(states) {
                if state != CheckoutState::Missing {
                    jobs.push(ScanJob::Checkout {
                        index: rows.len(),
                        parents: vec![parent, everything],
                        path: work.directory.join(&repo.folder),
                        url: repo.url.clone(),
                        archive: dir.to_owned(),
                        owner: format!("{name}/{}", repo.folder),
                    });
                }
                let mut checkout = repository(
                    (name, work, repo, state),
                    dir,
                    overview.map(|_| files),
                    &runs,
                    style,
                );
                if present && state == CheckoutState::Missing {
                    checkout
                        .issues
                        .push(Issue::new(Cause::Missing, "Checkout missing"));
                }
                rows.push(checkout);
            }
        }
        if let Some(overview) = overview {
            archive_issues(&mut rows, archive_index, overview);
        }
        for mut problem in problems {
            problem
                .issues
                .push(Issue::new(Cause::Blocked, "Workspace unavailable"));
            rows.push(problem);
        }
        programs.push(ScanJob::Programs {
            index: shared_row,
            parents: vec![everything],
            list: List::shared(dir),
        });
        jobs.append(&mut programs);
    } else if !problems.is_empty() {
        rows.extend(problems);
    } else {
        rows.push(tool(
            "Setup",
            Target::Setup,
            "Connect or create an archive.",
        ));
    }
    for (label, section) in super::TOOLS.iter().copied() {
        let hint = match section {
            "log" => "Inspect past runs and retry delivery.",
            "settings" => "Review settings and appearance.",
            "context" => "Search the archive or add a note.",
            "update" => "Compare this installation with the published releases.",
            _ => "Browse offline help and CLI examples.",
        };
        rows.push(tool(label, Target::Section(section), hint));
    }
    (rows, jobs)
}

fn archive_issues(rows: &mut [Row<Target>], archive: usize, overview: &Overview) {
    if let Some(branch) = &overview.branch {
        if let Some(time) = branch.failed {
            let age = if time.elapsed().is_ok_and(|age| age.as_secs() < 60) {
                "under a minute ago".into()
            } else {
                crate::status::age(time)
            };
            rows[archive].issues.push(
                Issue::new(Cause::ArchiveFailure, format!("Refresh failed · {age}"))
                    .with_archive_freshness(overview.freshness()),
            );
        }
        let issue = if overview.diverged() {
            Some(Issue::new(
                Cause::Diverged,
                "Archive branches have diverged",
            ))
        } else if branch.behind > 0 {
            Some(Issue::new(
                Cause::Incoming,
                format!("{} to receive", plural(branch.behind, "commit")),
            ))
        } else if branch.ahead > 0 {
            Some(Issue::new(
                Cause::Outgoing,
                format!("{} to send", plural(branch.ahead, "commit")),
            ))
        } else {
            None
        };
        rows[archive]
            .issues
            .extend(issue.map(|issue| issue.with_archive_freshness(overview.freshness())));
    }
    let owners: BTreeMap<_, _> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| (&row.target, i))
        .collect();
    let mut counts = BTreeMap::new();
    for (area, files) in &overview.local {
        for file in files {
            let index = crate::archive_overview::workspace_file(&file.path)
                .and_then(|(name, repo)| owners.get(&Target::Repo(name.into(), repo?.into())))
                .or_else(|| {
                    if area == "shared" {
                        owners.get(&Target::Shared)
                    } else {
                        owners.get(&Target::Workspace(area.clone()))
                    }
                })
                .copied()
                .unwrap_or(archive);
            *counts.entry(index).or_insert(0) += 1;
        }
    }
    for (index, count) in counts {
        rows[index].issues.push(Issue::new(
            Cause::ArchiveEdits,
            format!("{} to review", plural(count, "archive file")),
        ));
    }
}

fn repository(
    (name, work, repo, state): (&str, &Workspace, &ProjectRepository, CheckoutState),
    archive: &Path,
    files: Option<&[File]>,
    runs: &crate::log::LastRuns,
    style: &Style,
) -> Row<Target> {
    let notes = archive.join("workspaces").join(name);
    let mut lines = vec![(
        Style::dim as TextStyle,
        config::short(&work.directory.join(&repo.folder)),
    )];
    // For any other state the background scan adds this line, the badge and the advice.
    if state == CheckoutState::Missing {
        lines.push(fact(
            "Code",
            (
                Style::dim,
                format!(
                    "{} not cloned · Sync to create this checkout",
                    style.absent()
                ),
            ),
        ));
    }
    if let Some(branch) = &repo.branch {
        lines.push(fact(
            "Branch",
            (Style::text, format!("{branch} configured")),
        ));
    }
    let context = [
        (
            "Notes",
            notes.join("repo-notes").join(format!("{}.md", repo.folder)),
        ),
        ("Files", notes.join("repo-files").join(&repo.folder)),
        ("Skills", notes.join("skills").join(&repo.folder)),
        ("Memory", notes.join("memory").join(&repo.folder)),
    ]
    .into_iter()
    .filter_map(|(name, path)| path.exists().then_some(name))
    .collect::<Vec<_>>();
    if !context.is_empty() {
        lines.push(fact("Context", (Style::text, context.join(" · "))));
    }
    let mut item = row(
        &repo.folder,
        Target::Repo(name.to_owned(), repo.folder.clone()),
        Kind::Repository,
        &format!("Repository · {name} / {}", repo.folder),
        lines,
    );
    if state == CheckoutState::Missing {
        item.badges = vec![(Style::dim, format!("{} Not cloned", style.absent()))];
    }
    let pending = context_panels(&mut item, files, runs, style);
    let advice = match state {
        CheckoutState::Missing => Some((Action::Sync, "not cloned yet".into())),
        _ => (pending > 0).then(|| {
            (
                Action::Review,
                format!("{} to save", plural(pending, "file")),
            )
        }),
    };
    item.with_actions(target_actions(), advice)
}

pub(super) enum Start {
    Overview,
    Targets,
    Tree,
}

pub(super) fn home(
    session: &mut AppSession,
    explicit: Option<&str>,
    color: Option<&str>,
    start: Start,
) -> Result<()> {
    let mut home = State::default();
    let mut checks = BTreeMap::<Target, Vec<CheckFinding>>::new();
    let mut reports = BTreeMap::<Target, check::LastCheck>::new();
    let mut previous_archive = None;
    // The row to select in the next tree, such as one that was just added.
    let mut reveal = None;
    let mut first = true;
    loop {
        session.section("");
        let config = Config::load(explicit)?;
        let style = Style::new(&config, false, color);
        let selected = archive::select(explicit);
        // An archive that this release cannot use is not an absent one.
        let unusable = selected
            .as_ref()
            .err()
            .filter(|_| archive::locate(explicit).is_ok())
            .map(|error| {
                tool(
                    "Archive · Needs attention",
                    Target::Problem(error.message.clone()),
                    &error.message,
                )
            });
        let archive = selected.ok();
        if previous_archive != archive {
            checks.clear();
            reports.clear();
            previous_archive.clone_from(&archive);
        }
        let (catalog, mut problems) = archive
            .as_deref()
            .map(|dir| catalog(dir, &config))
            .transpose()?
            .unwrap_or_default();
        let mut known = config.problems();
        let overview = archive.as_deref().and_then(|dir| {
            crate::profile::ComputerProfile::load(dir, &config, &style)
                .and_then(|profile| Overview::load(dir, profile.agents.claude_memory))
                .inspect_err(|_| known.push("archive status unavailable".into()))
                .ok()
        });

        problems.extend(unusable);
        let broken = !problems.is_empty();
        let (mut items, jobs) = dashboard(
            &style,
            &catalog,
            archive.as_deref(),
            overview.as_ref(),
            problems,
            known,
        );

        for row in &mut items {
            if reports
                .get(&row.target)
                .is_some_and(check::LastCheck::available)
            {
                row.actions
                    .push(Button::new("v", "Last check", Action::LastCheck));
            }
            if let Some(findings) = checks.get(&row.target).filter(|items| !items.is_empty()) {
                let mut lines = Vec::new();
                for finding in findings {
                    if !lines.is_empty() {
                        lines.push((Style::text as TextStyle, String::new()));
                    }
                    lines.extend_from_slice(&finding.lines);
                }
                row.panes.insert(
                    1,
                    Pane {
                        title: "Last check · findings".into(),
                        lines,
                    },
                );
                row.badges
                    .push((Style::warn, format!("{} Check", style.warning_icon())));
            }
        }
        if first
            && !matches!(start, Start::Tree)
            && !broken
            && let Some((i, j)) = current(&catalog)
        {
            let (name, work) = &catalog[i];
            reveal = Some((name.clone(), Some(work.repos[j].folder.clone())));
        }
        if first && reveal.is_none() && archive.is_some() {
            if matches!(start, Start::Overview) {
                home.open_overview();
            } else if let Some(index) = items.iter().position(|row| row.kind == Kind::Archive) {
                home.cursor = index;
            }
        }
        first = false;
        if let Some(location) = reveal.take() {
            home.reveal(&items, &location);
        }
        let present = catalog.iter().filter(|(_, w)| w.directory.is_dir()).count();
        let repos = catalog.iter().map(|(_, w)| w.repos.len()).sum();
        let inventory = format!(
            "{present}/{} workspaces here · {} registered",
            catalog.len(),
            plural(repos, "repo")
        );
        let scan = scan_checkouts(jobs, style);
        let Some((action, item)) = board::select(
            &inventory,
            &mut items,
            &mut home,
            &style,
            scan,
            &config.get("layout"),
            |target| {
                let (workspace, repo) = match target {
                    Target::Workspace(n) => (Some(n.as_str()), None),
                    Target::Repo(n, r) => (Some(n.as_str()), Some(r.as_str())),
                    Target::Shared => (Some("shared"), None),
                    _ => (None, None),
                };
                let Some(root) = archive.as_deref() else {
                    return Default::default();
                };
                let mut request =
                    crate::inspect::Request::archive(root, overview.as_ref(), workspace, repo);
                for (name, work) in &catalog {
                    if workspace == Some(name.as_str())
                        || matches!(target, Target::Local) && work.directory.is_dir()
                    {
                        request.code(work, repo, Some(name.as_str()));
                    }
                }
                request
            },
        )?
        else {
            return Ok(());
        };
        let result = match (action, item) {
            (Action::Rescan, _) => continue,
            (Action::Repair, Target::Repo(name, repo)) => crate::repair::app_result(
                archive.as_deref().unwrap(),
                name,
                repo,
                Some(&home.tree),
                &config,
                &style,
            )
            .map(|result| {
                if let Some((line, repaired)) = result {
                    home.notice = Some(line);
                    if repaired {
                        for findings in checks.values_mut() {
                            findings.retain(|finding| finding.address_owner.as_ref() != Some(item));
                        }
                    }
                }
            }),
            (Action::Refresh, _) => crate::receive::app(
                archive.as_deref().unwrap(),
                &config,
                overview.as_ref().map_or("remote", Overview::host),
                None,
                &style,
            )
            .map(|notice| home.notice = Some(notice)),
            (Action::NewWorkspace | Action::AddRepository, scope) => {
                let dir = archive.as_deref().unwrap();
                let added = match (action, scope) {
                    (Action::AddRepository, Target::Workspace(name)) => {
                        workspace::add_repository(dir, name, &config, &style)
                    }
                    _ => workspace::create(dir, &config, &style),
                };
                added.map(|added| {
                    if let Some((location, notice)) = added {
                        reveal = Some(location);
                        home.notice = Some(notice);
                    }
                })
            }
            (Action::Help, _) => super::open(session, "help", explicit, color).map(|_| ()),
            (_, Target::Section(section)) => match super::open(session, section, explicit, color) {
                Ok(Next::Close) => return Ok(()),
                other => other.map(|_| ()),
            },
            (_, Target::Setup) => session.suspend(|| {
                crate::workstation::run(explicit, &["--wizard"], &config, &style, false, false)
            }),
            (_, Target::Problem(message)) => {
                super::report("Workspace", message, Style::error, &style)
            }
            (Action::Review, target) => {
                let focus = match target {
                    Target::Workspace(name) => Some((name.as_str(), None)),
                    Target::Shared => Some(("shared", None)),
                    Target::Repo(name, repo) => Some((name.as_str(), Some(repo.as_str()))),
                    _ => None,
                };
                review::app(
                    archive.as_deref().unwrap(),
                    focus,
                    &home.tree,
                    &config,
                    &style,
                )
            }
            (action, scope) => {
                let (name, repo) = match scope {
                    Target::Local => (None, None),
                    Target::Shared => (Some("shared"), None),
                    Target::Workspace(n) => (Some(n.as_str()), None),
                    Target::Repo(n, r) => (Some(n.as_str()), Some(r.as_str())),
                    _ => unreachable!(),
                };
                let mut record =
                    |audits: &[Audit]| remember_check(&mut checks, scope, audits, &style);
                let outcome = if matches!(action, Action::Sync) {
                    session.section("Sync");
                    project_sync::app_preview(
                        archive.as_deref().unwrap(),
                        name.into_iter().collect(),
                        repo,
                        &home.tree,
                        &config,
                        &style,
                    )
                } else {
                    session.section("Check");
                    let mut args = name.into_iter().collect::<Vec<_>>();
                    if let Some(repo) = repo {
                        args.extend(["--repo", repo]);
                    }
                    args.push("--browse");
                    let last = reports.entry(scope.clone()).or_default();
                    if action == Action::LastCheck && !last.reopen(&home.tree, &style)? {
                        continue;
                    }
                    check::app_report(
                        explicit,
                        &args,
                        &home.tree,
                        &mut record,
                        &config,
                        &style,
                        last,
                    )
                };
                outcome.and_then(|result| {
                    if let Some(line) = result {
                        home.notice = Some(line);
                        check::after_sync(
                            explicit,
                            name,
                            repo,
                            &home.tree,
                            &mut record,
                            &config,
                            &style,
                        )?;
                    }
                    Ok(())
                })
            }
        };
        match result {
            Err(error) if error.code == 130 => return Err(error),
            Err(Error { message, .. }) if !message.is_empty() => {
                super::report("Dashboard", &message, Style::error, &style)?
            }
            _ => {}
        }
    }
}

/// Recompute local badges before showing results. Never fetch during a redraw.
pub(crate) fn refresh_tree(
    tree: &mut board::Tree,
    dir: &Path,
    config: &Config,
    style: &Style,
    affected: &std::collections::BTreeSet<&str>,
) {
    if tree.width == 0 {
        return;
    }
    let Ok((catalog, problems)) = catalog(dir, config) else {
        return;
    };
    let overview = crate::profile::ComputerProfile::load(dir, config, style)
        .and_then(|profile| Overview::load(dir, profile.agents.claude_memory))
        .ok();
    let (items, jobs) = dashboard(
        style,
        &catalog,
        Some(dir),
        overview.as_ref(),
        problems,
        config.problems(),
    );
    // Only the checkouts touched by the operation can invalidate their cached counts.
    // The dashboard will resume its normal background scan when the report closes.
    let mut cached = Vec::new();
    let mut fresh = Vec::new();
    for job in jobs {
        let (index, parents) = match &job {
            ScanJob::Checkout { index, parents, .. } => (*index, parents.clone()),
            ScanJob::Programs { index, parents, .. } => (*index, parents.clone()),
            ScanJob::Known(..) => {
                fresh.push(job);
                continue;
            }
        };
        let row = &items[index];
        if affected.contains(row.place().as_str()) {
            fresh.push(job);
        } else if let Some(mut update) = tree.cached(row) {
            update.index = index;
            update.parents = parents;
            cached.push(update);
        }
    }
    let scan = scan_checkouts(fresh, *style);
    tree.refresh(&items, cached.into_iter().chain(scan), style);
}

// A fresh channel per visit keeps stale results out of the next dashboard.
fn scan_checkouts(jobs: Vec<ScanJob>, style: Style) -> std::sync::mpsc::Receiver<board::Update> {
    let (tx, rx) = std::sync::mpsc::channel();
    if jobs.is_empty() {
        return rx;
    }
    std::thread::spawn(move || {
        let mut mise = None;
        for job in jobs {
            let (index, parents, path, url, archive, owner) = match job {
                ScanJob::Known(index, message) => {
                    let update = board::Update {
                        index,
                        lines: Vec::new(),
                        ..unavailable(&message)
                    };
                    if tx.send(update).is_err() {
                        break;
                    }
                    continue;
                }
                ScanJob::Checkout {
                    index,
                    parents,
                    path,
                    url,
                    archive,
                    owner,
                } => (index, parents, path, url, archive, owner),
                ScanJob::Programs {
                    index,
                    parents,
                    list,
                } => {
                    let mise = mise.get_or_insert_with(Mise::load);
                    let missing = mise.as_ref().map(|mise| list.missing(mise));
                    let Some(update) = missing_programs(missing, &style) else {
                        continue;
                    };
                    if tx
                        .send(board::Update {
                            index,
                            parents,
                            ..update
                        })
                        .is_err()
                    {
                        break;
                    }
                    continue;
                }
            };
            let _timer = crate::timing::phase("Local Git scan");
            let mut update = match checkout::validate(&path, &url) {
                Ok(None) => {
                    let (remote, context) = crate::check_state::Target {
                        archive: &archive,
                        name: &owner,
                        path: &path,
                        url: &url,
                    }
                    .saved();
                    let mut update = checkout_summary(&path, &style, remote);
                    update.context = context;
                    update
                }
                Ok(Some(checkout::Problem::DifferentOrigin(actual))) => {
                    let mut update = unavailable("points to another repository address");
                    update.advice = Some((Action::Repair, "Wrong Git address".into()));
                    update.lines = vec![
                        (
                            Style::warn,
                            format!("Current    {}", checkout::display_url(&actual)),
                        ),
                        (
                            Style::text,
                            format!("Registered {}", checkout::display_url(&url)),
                        ),
                    ];
                    update
                }
                Ok(Some(checkout::Problem::MissingOrigin)) => board::Update {
                    advice: Some((Action::Repair, "Missing Git address".into())),
                    ..unavailable("has no origin address")
                },
                _ => unavailable("not the expected checkout"),
            };
            update.index = index;
            update.parents = parents;
            if tx.send(update).is_err() {
                break;
            }
        }
    });
    rx
}

/// Nothing to add to the row when every program is installed.
fn missing_programs(
    missing: Option<Result<Vec<crate::programs::Program>>>,
    style: &Style,
) -> Option<board::Update> {
    let (text, advice): (String, _) = match missing? {
        Ok(missing) if missing.is_empty() => return None,
        Ok(missing) => {
            let text = format!("{} to install", plural(missing.len(), "program"));
            (text.clone(), (Action::Sync, text))
        }
        Err(_) => (
            "program list unreadable".into(),
            (Action::Check, "the program list cannot be read".into()),
        ),
    };
    Some(board::Update {
        index: 0,
        parents: Vec::new(),
        lines: vec![fact(
            "Programs",
            (Style::warn, format!("{} {text}", style.warning_icon())),
        )],
        changed: 0,
        ahead: 0,
        behind: 0,
        context: None,
        remote: None,
        attention: Some(text),
        advice: Some(advice),
    })
}

fn unavailable(message: &str) -> board::Update {
    board::Update {
        index: 0,
        parents: Vec::new(),
        advice: None,
        lines: Vec::new(),
        changed: 0,
        ahead: 0,
        behind: 0,
        context: None,
        remote: None,
        attention: Some(message.into()),
    }
}

fn checkout_summary(
    path: &Path,
    style: &Style,
    remote: crate::check_state::History,
) -> board::Update {
    let Some(checkout::Counts {
        branch,
        changed,
        ahead,
        behind,
    }) = checkout::counts(path)
    else {
        return unavailable("status unavailable");
    };
    let clean = changed + ahead + behind == 0;
    let counts = board::count_line(changed, ahead, behind, style);
    let mut lines = vec![fact(
        "Code",
        (
            if clean {
                Style::ok
            } else if changed > 0 {
                Style::warn
            } else if behind > 0 {
                Style::cyan
            } else {
                Style::repo
            },
            format!("{branch} · {counts}"),
        ),
    )];
    if changed + ahead > 0 {
        lines.push((
            Style::dim,
            "Sync leaves local edits and unpublished code commits here.".into(),
        ));
    }
    board::Update {
        index: 0,
        parents: Vec::new(),
        advice: None,
        lines,
        changed,
        ahead,
        behind,
        context: None,
        remote: Some(remote),
        attention: remote.failure(),
    }
}
