//! The sync at a glance: one row for each kind of work, before and after it. The
//! shell prints it and the app shows the same rows as the first item of the screen.
use super::{Action, Preview, Repo, Target, plural};
use crate::{
    archive_overview::{OTHER, area},
    picker::{Finding, Line, Pane, TextStyle},
    style::Style,
    workspace_checks::{Area, Notice, Status},
};
use std::collections::BTreeMap;

/// Names shown before a row counts them by workspace.
const NAMES: usize = 3;

struct Row {
    tone: TextStyle,
    icon: &'static str,
    word: &'static str,
    count: String,
    detail: String,
}

struct Issue {
    place: String,
    message: String,
    step: Option<String>,
}

pub(crate) struct Brief {
    rows: Vec<Row>,
    issues: Vec<Issue>,
    shared_details: Vec<Line>,
    /// Something changes, changed or needs a look.
    pub(crate) notable: bool,
}

/// What happened to the archive in a real sync.
#[derive(Clone, Copy, Default)]
pub(crate) struct Delivered {
    pub(crate) received: bool,
    pub(crate) saved: bool,
    pub(crate) sent: bool,
    pub(crate) failed: bool,
    /// Shared files arrived, and this sync does not apply them.
    pub(crate) shared_waiting: bool,
}

impl Brief {
    /// Rows with aligned columns, then each problem with its next step.
    pub(crate) fn lines(&self, width: usize) -> Vec<Line> {
        let words = self.rows.iter().map(|row| row.word.len()).max();
        let counts = self.rows.iter().map(|row| row.count.chars().count()).max();
        let (words, counts) = (words.unwrap_or_default(), counts.unwrap_or_default());
        let mut lines: Vec<Line> = Vec::new();
        for row in &self.rows {
            let start = format!("{} {:<words$}  {:<counts$}", row.icon, row.word, row.count);
            let indent = start.chars().count() + 2;
            let room = width.saturating_sub(indent).max(16);
            let mut detail = crate::report::wrap_words(&row.detail, room).into_iter();
            let first = detail.next().unwrap_or_default();
            lines.push((row.tone, format!("{start}  {first}").trim_end().to_owned()));
            lines.extend(detail.map(|rest| (row.tone, format!("{}{rest}", " ".repeat(indent)))));
        }
        for issue in &self.issues {
            lines.push((Style::text, String::new()));
            lines.push((Style::repo, issue.place.clone()));
            for line in crate::report::wrap_words(&issue.message, width.saturating_sub(2)) {
                lines.push((Style::text, format!("  {line}")));
            }
            if let Some(step) = &issue.step {
                for line in crate::report::wrap_words(step, width.saturating_sub(4)) {
                    lines.push((Style::command, format!("  > {line}")));
                }
            }
        }
        // Long paths wrap. Show every action and problem before the files.
        if !self.shared_details.is_empty() {
            lines.push((Style::repo, "Shared file changes".into()));
            for (tone, detail) in &self.shared_details {
                for line in crate::report::wrap_words(detail, width.saturating_sub(2)) {
                    lines.push((*tone, format!("  {line}")));
                }
            }
        }
        lines
    }

    pub(crate) fn finding<A>(&self, style: &Style, dry: bool) -> Finding<A> {
        Finding {
            group: String::new(),
            mark: (Style::dim, style.preview().into()),
            label: if dry { "Summary" } else { "What changed" }.into(),
            attention: false,
            panes: vec![Pane {
                title: if dry {
                    "Planned actions"
                } else {
                    "Completed actions"
                }
                .into(),
                // The details take the right part of a wide screen.
                lines: self.lines(56),
            }],
            buttons: Vec::new(),
            choices: Vec::new(),
        }
    }
}

/// `alpha · beta`, or `studio 12 · demo 3` when there are many.
fn places<'a>(repos: impl Iterator<Item = &'a str>) -> String {
    let repos = repos.collect::<Vec<_>>();
    if repos.len() <= NAMES {
        return repos.join(" · ");
    }
    let mut counts = BTreeMap::<&str, usize>::new();
    for repo in repos {
        let workspace = repo
            .split_once('/')
            .map_or(repo, |(workspace, _)| workspace);
        *counts.entry(workspace).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(workspace, count)| format!("{workspace} {count}"))
        .collect::<Vec<_>>()
        .join(" · ")
}

fn names(places: &[&str]) -> String {
    const SHOWN: usize = 8;
    match places.len().checked_sub(SHOWN) {
        Some(more) if more > 0 => format!("{} · {more} more", places[..SHOWN].join(" · ")),
        _ => places.join(" · "),
    }
}

impl Preview {
    fn all_repos(&self) -> impl Iterator<Item = &Repo> {
        self.workspaces
            .iter()
            .flat_map(|workspace| &workspace.repos)
    }

    /// Findings outside the repositories, each with its place.
    fn notices(&self) -> impl Iterator<Item = (String, &Notice)> {
        let place = |fallback: &str, item: &Notice| {
            item.owner
                .clone()
                .or_else(|| item.area.map(|area| Area::label(area).to_owned()))
                .unwrap_or_else(|| fallback.to_owned())
        };
        let shared = self.shared.iter().flatten();
        shared
            .map(move |item| (place("shared files", item), item))
            .chain(
                self.programs
                    .iter()
                    .map(move |item| (place("programs", item), item)),
            )
            .chain(
                self.branches
                    .iter()
                    .map(|item| ("finished branches".to_owned(), item)),
            )
            .chain(self.workspaces.iter().flat_map(|workspace| {
                workspace.notices.iter().map(|item| {
                    let place = item.repo.as_ref().map_or_else(
                        || workspace.name.clone(),
                        |repo| format!("{}/{repo}", workspace.name),
                    );
                    (place, item)
                })
            }))
    }

    pub(crate) fn brief(
        &self,
        target: Option<&Target<'_>>,
        delivered: Delivered,
        retry: bool,
        style: &Style,
    ) -> Brief {
        let mut rows = Vec::new();
        let mut add = |tone: TextStyle, icon, word, count: String, detail: String| {
            rows.push(Row {
                tone,
                icon,
                word,
                count,
                detail,
            });
        };
        let change: TextStyle = if self.dry { Style::cyan } else { Style::ok };
        let word = |plan, result| if self.dry { plan } else { result };
        let changed = if self.dry {
            Status::Planned
        } else {
            Status::Done
        };
        let changes = |items: &[Notice]| items.iter().filter(|item| item.status == changed).count();

        if let Some(target) = target {
            receive(target, style, &mut add);
        } else if delivered.received {
            add(
                change,
                style.behind(),
                "received",
                "archive".into(),
                String::new(),
            );
        }
        let shared = self.shared.as_deref().map_or(0, changes);
        if shared > 0 {
            add(
                change,
                style.done_icon(),
                word("apply", "applied"),
                plural(shared, "change"),
                "shared files".into(),
            );
        }
        let repos = |wanted: &dyn Fn(&Repo) -> bool| {
            self.all_repos()
                .filter(|repo| wanted(repo))
                .map(|repo| repo.place.as_str())
                .collect::<Vec<_>>()
        };
        let cloned =
            |repo: &Repo| repo.cloned && matches!(repo.action, Action::Clone | Action::Changed);
        for (word, found) in [
            (word("clone", "cloned"), repos(&cloned)),
            (
                word("update", "updated"),
                repos(&|repo| {
                    repo.moved
                        && !cloned(repo)
                        && matches!(repo.action, Action::Update | Action::Changed)
                }),
            ),
        ] {
            if !found.is_empty() {
                add(
                    change,
                    style.done_icon(),
                    word,
                    plural(found.len(), "repo"),
                    places(found.into_iter()),
                );
            }
        }
        let switched = self
            .all_repos()
            .filter_map(|repo| {
                let branch = repo.switched.as_ref()?;
                Some(format!("{} to {branch}", repo.place))
            })
            .collect::<Vec<_>>();
        if !switched.is_empty() {
            add(
                Style::warn,
                style.warning_icon(),
                word("switch", "switched"),
                if switched.len() == 1 {
                    "1 branch".into()
                } else {
                    format!("{} branches", switched.len())
                },
                switched.join(" · "),
            );
        }
        let linked = self
            .workspaces
            .iter()
            .filter(|workspace| {
                // The branches deleted by --prune have their own row.
                workspace.notices.iter().any(|item| {
                    item.status == changed && item.section != Some(crate::prune::SECTION)
                })
            })
            .map(|workspace| workspace.name.as_str())
            .collect::<Vec<_>>();
        if !linked.is_empty() {
            add(
                change,
                style.done_icon(),
                word("link", "linked"),
                if self.repo_only {
                    "local context".into()
                } else {
                    plural(linked.len(), "workspace")
                },
                names(&linked),
            );
        }
        if let Some(target) = target {
            if !self.repo_only {
                send(target, style, &mut add);
            }
        } else if delivered.failed && !retry {
            add(
                Style::error,
                style.error_icon(),
                "not sent",
                "archive".into(),
                "the commits are safe on this computer".into(),
            );
        } else if delivered.sent {
            add(
                change,
                style.ahead(),
                "sent",
                "archive".into(),
                String::new(),
            );
        } else if delivered.saved && !retry {
            add(
                change,
                style.done_icon(),
                "saved",
                "archive".into(),
                "only on this computer".into(),
            );
        }
        let programs = changes(&self.programs);
        if programs > 0 {
            add(
                change,
                style.done_icon(),
                word("install", "installed"),
                plural(programs, "program"),
                String::new(),
            );
        }
        if self.deleted_branches > 0 {
            let count = if self.deleted_branches == 1 {
                "1 branch".into()
            } else {
                format!("{} branches", self.deleted_branches)
            };
            add(
                change,
                style.done_icon(),
                "deleted",
                count,
                "finished, on this computer".into(),
            );
        }
        let notable_changes = !rows.is_empty();

        let mut quiet_rows = Vec::new();
        let mut add = |tone: TextStyle, icon, word, count: String, detail: String| {
            quiet_rows.push(Row {
                tone,
                icon,
                word,
                count,
                detail,
            });
        };
        let skipped = repos(&|repo| repo.action == Action::Skipped);
        if !skipped.is_empty() {
            add(
                Style::warn,
                style.warning_icon(),
                word("skip", "skipped"),
                plural(skipped.len(), "repo"),
                names(&skipped),
            );
        }
        let mut issues = self
            .all_repos()
            .flat_map(|repo| repo.problems.iter().map(|item| (repo.place.clone(), item)))
            .chain(
                self.notices()
                    .filter(|(_, item)| item.status == Status::Problem),
            )
            .map(|(place, item)| Issue {
                place,
                message: item.message.clone(),
                step: item.suggestion.clone().or_else(|| item.by_hand.clone()),
            })
            .collect::<Vec<_>>();
        issues.extend(self.unreadable.iter().map(|workspace| Issue {
            place: workspace.name.clone(),
            message: workspace.reason.clone(),
            step: None,
        }));
        issues.extend(
            self.archive_problems
                .iter()
                .filter(|item| !retry || self.unsent.as_ref() != Some(&item.message))
                .map(|item| Issue {
                    place: "archive".into(),
                    message: item.message.trim().to_owned(),
                    step: item.suggestion.clone(),
                }),
        );
        if !issues.is_empty() {
            let found = issues.iter().map(|issue| issue.place.as_str());
            let mut found = found.collect::<Vec<_>>();
            found.dedup();
            add(
                Style::error,
                style.error_icon(),
                "to fix",
                plural(issues.len(), "problem"),
                names(&found),
            );
        }
        // Notes of the archive have no other row.
        let problems = issues.len();
        let notes = target.map_or(&self.archive_notes, |target| &target.notes);
        let known = |note: &&String| {
            let mut reasons = self.unreadable.iter();
            !reasons.any(|workspace| crate::log::sanitize(&workspace.reason) == **note)
        };
        issues.extend(notes.iter().filter(known).map(|note| Issue {
            place: "archive".into(),
            message: note.trim().to_owned(),
            step: None,
        }));
        if delivered.shared_waiting {
            issues.push(Issue {
                place: "shared files".into(),
                message: "New shared files arrived with the archive.".into(),
                step: Some("eng sync shared".into()),
            });
        }
        if issues.len() > problems {
            add(
                Style::warn,
                style.warning_icon(),
                "to read",
                plural(issues.len() - problems, "note"),
                String::new(),
            );
        }
        let mut warned = self
            .notices()
            .filter(|(_, item)| matches!(item.status, Status::Warning | Status::Local))
            .map(|(place, _)| place)
            .collect::<Vec<_>>();
        let warnings = warned.len();
        warned.dedup();
        if warnings > 0 {
            add(
                Style::warn,
                style.warning_icon(),
                "warnings",
                warnings.to_string(),
                names(&warned.iter().map(String::as_str).collect::<Vec<_>>()),
            );
        }
        issues.extend(
            self.shared
                .iter()
                .flatten()
                .filter(|item| matches!(item.status, Status::Warning | Status::Local))
                .map(|item| Issue {
                    place: item.area.map_or("shared files", Area::label).into(),
                    message: style.message(&item.message),
                    step: item.suggestion.clone().or_else(|| item.by_hand.clone()),
                }),
        );
        let notable = notable_changes || !quiet_rows.is_empty();
        let same = repos(&|repo| matches!(repo.action, Action::RemoteCheck | Action::Unchanged));
        let mut rest = quiet_rows;
        if !same.is_empty() {
            rest.push(Row {
                tone: Style::dim,
                icon: style.ok_icon(),
                word: "no change",
                count: plural(same.len(), "repo"),
                detail: String::new(),
            });
        }
        if let Some(target) = target {
            let absent = target.absent.iter().map(String::as_str);
            // One that cannot be read has its place among the problems.
            let absent = absent
                .filter(|name| !self.unreadable.iter().any(|item| item.name == *name))
                .collect::<Vec<_>>();
            if !absent.is_empty() {
                rest.push(Row {
                    tone: Style::dim,
                    icon: style.absent(),
                    word: "not here",
                    count: plural(absent.len(), "workspace"),
                    detail: names(&absent),
                });
            }
        }
        if !notable_changes && problems == 0 {
            rows.push(Row {
                tone: Style::ok,
                icon: style.ok_icon(),
                word: "nothing",
                count: word("to change", "changed").into(),
                detail: String::new(),
            });
        }
        rows.extend(rest);
        let mut shared_details = self
            .shared
            .iter()
            .flatten()
            .filter(|item| item.status == changed)
            .take(4)
            .map(|item| {
                let message = style.message(&item.message);
                let detail = match item.area {
                    Some(area) => format!("{} · {message}", area.label()),
                    None => message,
                };
                (Style::text as TextStyle, detail)
            })
            .collect::<Vec<_>>();
        if shared > shared_details.len() {
            shared_details.push((
                Style::dim,
                format!("+ {} more", shared - shared_details.len()),
            ));
        }
        Brief {
            rows,
            shared_details,
            issues,
            notable,
        }
    }
}

type Add<'a> = dyn FnMut(TextStyle, &'static str, &'static str, String, String) + 'a;

fn receive(target: &Target<'_>, style: &Style, add: &mut Add<'_>) {
    let Some(branch) = &target.overview.branch else {
        return;
    };
    if !target.refreshed {
        let detail = format!("not contacted, state {}", target.overview.freshness());
        add(
            Style::warn,
            style.warning_icon(),
            "remote",
            target.overview.host().into(),
            detail,
        );
    } else if branch.behind > 0 {
        add(
            Style::cyan,
            style.behind(),
            "receive",
            plural(branch.behind, "commit"),
            format!("archive, {}", plural(branch.incoming.len(), "file")),
        );
    }
}

fn send(target: &Target<'_>, style: &Style, add: &mut Add<'_>) {
    if target.merging {
        add(
            Style::error,
            style.error_icon(),
            "archive",
            "blocked".into(),
            super::MERGING.into(),
        );
        return;
    }
    let mut areas = BTreeMap::<&str, usize>::new();
    for (_, _, path) in &target.files {
        let area = match area(path) {
            // The line about settings that the archive takes is not a path.
            OTHER => "shared",
            area => area,
        };
        *areas.entry(area).or_default() += 1;
    }
    if !areas.is_empty() {
        let detail = areas
            .iter()
            .map(|(area, count)| format!("{area} {count}"))
            .collect::<Vec<_>>();
        add(
            Style::cyan,
            style.done_icon(),
            "save",
            plural(target.files.len(), "file"),
            detail.join(" · "),
        );
    }
    let commits = target.commits();
    if target.overview.branch.is_none() {
        let detail = "no remote configured: the archive stays on this computer";
        add(
            Style::warn,
            style.warning_icon(),
            "send",
            "nothing".into(),
            detail.into(),
        );
    } else if target.paused() {
        let detail = "paused, both sides have new commits. Your version is saved here";
        add(
            Style::warn,
            style.warning_icon(),
            "send",
            "nothing".into(),
            detail.into(),
        );
    } else if commits > 0 {
        add(
            Style::repo,
            style.ahead(),
            "send",
            plural(commits, "commit"),
            format!("private archive to {}", target.overview.host()),
        );
    }
}
