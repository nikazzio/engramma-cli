use crate::report::plural;
use crate::{
    Error, Result, archive,
    archive_overview::{File, Overview, in_repo},
    check, checkout,
    config::{self, Config, ProjectRepository, Workspace},
    git::Repository,
    picker::{
        AppSession, Button, Line, Pane, TextStyle,
        board::{self, Action, Kind, Row, State, fact},
    },
    project_sync, review,
    style::Style,
    workspace_picker::{CheckoutState, repo_status},
};
use std::path::{Path, PathBuf};

enum Target {
    Archive,
    Local,
    Workspace(String),
    Repo(String, String),
    Computer,
    Section(&'static str),
    Setup,
    Problem(String),
}

type Catalog = Vec<(String, Workspace)>;

fn catalog(dir: &Path, config: &Config) -> Result<(Catalog, Vec<Row<Target>>)> {
    let paths = config::workspace_paths()?;
    let mut valid = Vec::new();
    let mut problems = Vec::new();
    for name in archive::workspaces(dir)? {
        let read = || {
            if !archive::valid_workspace(&name) || name == "global" {
                return Err(Error::fail("Invalid workspace name"));
            }
            let work = Workspace::read(&dir.join("workspaces").join(&name), &name, config, &paths)?;
            if work.repos.iter().any(|repo| {
                repo.folder.contains('/')
                    || repo.folder.starts_with('-')
                    || repo.folder.is_empty()
                    || matches!(repo.folder.as_str(), "." | ".." | ".git" | "_workspace")
            }) {
                return Err(Error::fail("Invalid repository folder in repos.txt"));
            }
            Ok(work)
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

struct ScanJob {
    index: usize,
    parent: usize,
    path: PathBuf,
    url: String,
}

fn archive_row(dir: &Path, overview: &Overview, style: &Style) -> Row<Target> {
    let mut lines = vec![(Style::file as TextStyle, config::short(dir))];
    lines.extend(overview.summary(style));
    let mut item = row("Archive", Target::Archive, Kind::Archive, "Archive", lines);
    item.badges = overview.badges(style);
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
    item.panes.push(Pane {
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
    item.in_header = true;
    let mut actions = vec![Button::new("a", "Review, save or send", Action::Review)];
    if overview.branch.is_some() {
        actions.push(Button::new("f", "Refresh state", Action::Refresh));
    }
    item.with_actions(actions, reason.map(|reason| (Action::Review, reason)))
}

fn notes_line(count: usize, style: &Style) -> Line {
    if count == 0 {
        fact("Archive", (Style::ok, format!("{} saved", style.ok_icon())))
    } else {
        fact(
            "Archive",
            (
                Style::warn,
                format!("{} {} to save", style.present(), plural(count, "file")),
            ),
        )
    }
}

fn target_actions() -> Vec<Button<Action>> {
    vec![
        Button::new("s", "Sync", Action::Sync),
        Button::new("c", "Check", Action::Check),
        Button::new("a", "Review archive", Action::Review),
    ]
}

fn dashboard(
    style: &Style,
    catalog: &Catalog,
    archive: Option<&Path>,
    overview: Option<&Overview>,
) -> (Vec<Row<Target>>, Vec<ScanJob>) {
    let mut jobs = Vec::new();
    let mut rows = Vec::new();
    if let Some(dir) = archive {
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
                            "Status unavailable. Check this computer.".into(),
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
        let present = catalog.iter().filter(|(_, w)| w.directory.is_dir()).count();
        let mut local = row(
            "All local workspaces",
            Target::Local,
            Kind::Local,
            "All local workspaces",
            vec![
                (
                    Style::text,
                    format!("{present} of {} workspaces on this computer", catalog.len()),
                ),
                (Style::dim, "Check includes this computer.".into()),
                (Style::dim, "Sync skips absent workspaces.".into()),
            ],
        );
        local = local.with_actions(
            vec![
                Button::new("s", "Sync all", Action::Sync),
                Button::new("c", "Check all", Action::Check),
            ],
            None,
        );
        rows.push(local);
        let runs = crate::log::LastRuns::read();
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
            let mut lines = vec![
                (Style::file as TextStyle, config::short(&work.directory)),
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
                notes_line(files.len(), style),
            ];
            for (label, command) in [("Check", "check"), ("Sync", "sync")] {
                lines.push(fact(label, runs.line(command, name, None, style)));
            }
            let mut item = row(
                name,
                Target::Workspace(name.clone()),
                Kind::Workspace,
                name,
                lines,
            );
            if !present {
                item.badges = vec![(Style::dim, format!("{} Not here", style.absent()))];
            } else if missing > 0 {
                item.badges = vec![(Style::dim, format!("{}{missing}", style.absent()))];
            }
            let advice = if !files.is_empty() {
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
            rows.push(item.with_actions(target_actions(), advice));
            for (repo, state) in work.repos.iter().zip(states) {
                if state == CheckoutState::Cloned {
                    jobs.push(ScanJob {
                        index: rows.len(),
                        parent,
                        path: work.directory.join(&repo.folder),
                        url: repo.url.clone(),
                    });
                }
                rows.push(repository(
                    (name, work, repo, state),
                    dir,
                    files,
                    &runs,
                    style,
                ));
            }
        }
        rows.push(tool(
            "Check this computer",
            Target::Computer,
            "Check workstation settings and integrations.",
        ));
    } else {
        rows.push(tool(
            "Setup Wizard",
            Target::Setup,
            "Connect or create an archive.",
        ));
    }
    for (label, section) in super::TOOLS.iter().copied() {
        let hint = match section {
            "log" => "Inspect past runs and retry delivery.",
            "settings" => "Review settings and appearance.",
            "context" => "Search the archive or add a note.",
            _ => "Browse offline help and CLI examples.",
        };
        rows.push(tool(label, Target::Section(section), hint));
    }
    (rows, jobs)
}

fn repository(
    (name, work, repo, state): (&str, &Workspace, &ProjectRepository, CheckoutState),
    archive: &Path,
    files: &[File],
    runs: &crate::log::LastRuns,
    style: &Style,
) -> Row<Target> {
    let notes = archive.join("workspaces").join(name);
    let mut lines = vec![(
        Style::file as TextStyle,
        config::short(&work.directory.join(&repo.folder)),
    )];
    match state {
        // The background scan adds the local Git line.
        CheckoutState::Cloned => {}
        CheckoutState::Missing => lines.push(fact(
            "Code",
            (Style::dim, format!("{} not cloned", style.absent())),
        )),
        CheckoutState::Attention => lines.push(fact(
            "Code",
            (
                Style::warn,
                format!("{} this path is not the checkout", style.warning_icon()),
            ),
        )),
    }
    if let Some(branch) = &repo.branch {
        lines.push(fact(
            "Branch",
            (Style::text, format!("{branch} configured")),
        ));
    }
    let pending = files
        .iter()
        .filter(|file| in_repo(&file.path, name, &repo.folder))
        .count();
    lines.push(notes_line(pending, style));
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
    for (label, command) in [("Check", "check"), ("Sync", "sync")] {
        lines.push(fact(
            label,
            runs.line(command, name, Some(&repo.folder), style),
        ));
    }
    let mut item = row(
        &repo.folder,
        Target::Repo(name.to_owned(), repo.folder.clone()),
        Kind::Repository,
        &format!("{name} / {}", repo.folder),
        lines,
    );
    let advice = match state {
        CheckoutState::Missing => Some((Action::Sync, "not cloned yet".into())),
        CheckoutState::Attention => Some((Action::Check, "needs attention".into())),
        CheckoutState::Cloned => (pending > 0).then(|| {
            (
                Action::Review,
                format!("{} to save", plural(pending, "file")),
            )
        }),
    };
    match state {
        CheckoutState::Cloned => {}
        CheckoutState::Missing => {
            item.badges = vec![(Style::dim, format!("{} Not cloned", style.absent()))];
        }
        CheckoutState::Attention => {
            item.badges = vec![(Style::warn, format!("{} Check", style.warning_icon()))];
        }
    }
    item.with_actions(target_actions(), advice)
}

pub(super) fn home(
    session: &mut AppSession,
    explicit: Option<&str>,
    color: Option<&str>,
    detect_checkout: bool,
) -> Result<()> {
    let mut home = State::default();

    let mut first = detect_checkout;
    loop {
        session.section("");
        let config = Config::load()?;
        let style = Style::new(&config, false, color);
        let archive = archive::select(explicit).ok();
        let (catalog, problems) = archive
            .as_deref()
            .map(|dir| catalog(dir, &config))
            .transpose()?
            .unwrap_or_default();
        let overview = archive.as_deref().and_then(|dir| {
            let profile = crate::profile::ComputerProfile::load(dir, &config, &style).ok()?;
            Overview::load(dir, profile.agents.claude_memory).ok()
        });
        let (mut items, jobs) = dashboard(&style, &catalog, archive.as_deref(), overview.as_ref());
        let tools = items
            .iter()
            .position(|row| matches!(row.target, Target::Computer))
            .unwrap_or(items.len());

        if first
            && problems.is_empty()
            && let Some((i, j)) = current(&catalog)
        {
            let (name, work) = &catalog[i];
            home.expanded.insert(name.clone());
            let folder = &work.repos[j].folder;
            home.cursor = items
                .iter()
                .filter(|r| home.visible(r))
                .position(|r| matches!(&r.target, Target::Repo(n,f) if n==name && f==folder))
                .unwrap_or_default();
        }
        items.splice(tools..tools, problems);
        first = false;
        let present = catalog.iter().filter(|(_, w)| w.directory.is_dir()).count();
        let repos = catalog.iter().map(|(_, w)| w.repos.len()).sum();
        let inventory = format!(
            "{present}/{} workspaces here · {} registered",
            catalog.len(),
            plural(repos, "repo")
        );
        let scan = scan_checkouts(jobs, style);
        let Some((action, item)) = board::select(&inventory, &mut items, &mut home, &style, scan)?
        else {
            return Ok(());
        };
        let result = match (action, item) {
            (Action::Rescan, _) => continue,
            (Action::Refresh, _) => crate::receive::app(
                archive.as_deref().unwrap(),
                &config,
                overview.as_ref().map_or("remote", Overview::host),
                true,
                &style,
            )
            .map(|notice| home.notice = Some(notice)),
            (Action::Help, _) => super::open(session, "help", explicit, color),
            (_, Target::Section(section)) => super::open(session, section, explicit, color),
            (_, Target::Setup) => session.suspend(|| {
                crate::workstation::run(explicit, &["--wizard"], &config, &style, false, false)
            }),
            (_, Target::Problem(message)) => {
                super::report("Workspace", message, Style::error, &style)
            }
            (_, Target::Computer) => {
                check::app_report(explicit, &["global", "--browse"], &config, &style)
            }

            (Action::Review, target) => {
                let focus = match target {
                    Target::Workspace(name) => Some((name.as_str(), None)),
                    Target::Repo(name, repo) => Some((name.as_str(), Some(repo.as_str()))),
                    _ => None,
                };
                review::app(archive.as_deref().unwrap(), focus, &config, &style)
            }
            (action, scope) => {
                let (name, repo) = match scope {
                    Target::Local => (None, None),
                    Target::Workspace(n) => (Some(n.as_str()), None),
                    Target::Repo(n, r) => (Some(n.as_str()), Some(r.as_str())),
                    _ => unreachable!(),
                };
                if matches!(action, Action::Sync) {
                    session.section("Sync");
                    project_sync::app_preview(
                        archive.as_deref().unwrap(),
                        name.into_iter().collect(),
                        repo,
                        &config,
                        &style,
                    )
                    .and_then(|applied| {
                        if applied {
                            home.notice =
                                Some(check::after_sync(explicit, name, repo, &config, &style)?);
                        }
                        Ok(())
                    })
                } else {
                    session.section("Check");
                    let mut args = name.into_iter().collect::<Vec<_>>();
                    if let Some(repo) = repo {
                        args.extend(["--repo", repo]);
                    }
                    args.push("--browse");
                    check::app_report(explicit, &args, &config, &style)
                }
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

// A fresh channel per visit keeps stale results out of the next dashboard.
fn scan_checkouts(jobs: Vec<ScanJob>, style: Style) -> std::sync::mpsc::Receiver<board::Update> {
    let (tx, rx) = std::sync::mpsc::channel();
    if jobs.is_empty() {
        return rx;
    }
    std::thread::spawn(move || {
        for job in jobs {
            let mut update = match checkout::validate(&job.path, &job.url) {
                Ok(None) => checkout_summary(&job.path, &style),
                Ok(Some(checkout::Problem::DifferentOrigin(_))) => {
                    unavailable("points to another repository address", &style)
                }
                Ok(Some(checkout::Problem::MissingOrigin)) => {
                    unavailable("has no origin address", &style)
                }
                _ => unavailable("not the expected checkout", &style),
            };
            update.index = job.index;
            // Row 1 adds up every workspace.
            update.parents = [job.parent, 1];
            if tx.send(update).is_err() {
                break;
            }
        }
    });
    rx
}

fn unavailable(message: &str, style: &Style) -> board::Update {
    board::Update {
        index: 0,
        parents: [0, 0],
        lines: vec![fact(
            "Code",
            (Style::warn, format!("{} {message}", style.warning_icon())),
        )],
        changed: 0,
        ahead: 0,
        behind: 0,
        attention: true,
    }
}

// Porcelain v2 with -z keeps unusual file names out of the branch headers.
fn checkout_summary(path: &Path, style: &Style) -> board::Update {
    let status = Repository::new(path)
        .command(&[
            "-c",
            "core.fsmonitor=false",
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=normal",
        ])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output();
    let Ok(output) = status else {
        return unavailable("status unavailable", style);
    };
    if !output.status.success() {
        return unavailable("status unavailable", style);
    }
    let mut records = output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|r| !r.is_empty());
    let (mut changed, mut ahead, mut behind) = (0, 0, 0);
    let mut branch = String::new();
    while let Some(record) = records.next() {
        if let Some(name) = record.strip_prefix(b"# branch.head ") {
            branch = String::from_utf8_lossy(name).into_owned();
        } else if let Some(counts) = record.strip_prefix(b"# branch.ab +") {
            if let Some((here, there)) = String::from_utf8_lossy(counts).split_once(" -") {
                ahead = here.parse().unwrap_or(0);
                behind = there.parse().unwrap_or(0);
            }
        } else if !record.starts_with(b"# ") {
            changed += 1;
            if record.starts_with(b"2 ") {
                records.next();
            }
        }
    }
    let clean = changed + ahead + behind == 0;
    let counts = board::count_line(changed, ahead, behind, style);
    board::Update {
        index: 0,
        parents: [0, 0],
        lines: vec![fact(
            "Code",
            (
                if clean { Style::ok } else { Style::warn },
                format!("{branch} · {counts}"),
            ),
        )],
        changed,
        ahead,
        behind,
        attention: false,
    }
}
