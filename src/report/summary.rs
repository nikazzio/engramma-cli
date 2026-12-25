use super::{Audit, Notice, RunLog, Style, config, wrap_words};
use crate::picker::{InspectEntry, InspectView, ScanBrowser, TextStyle};
use std::{collections::BTreeMap, time::Duration};
use unicode_width::UnicodeWidthStr;

pub(crate) fn summary(
    audits: &[Audit],
    style: &Style,
    log: &mut RunLog,
    dry: bool,
    verbose: bool,
    failed: bool,
) {
    let width = 80;
    summary_details(audits, style, verbose, width, log);
    summary_outcome(audits, style, log, dry, failed, None, verbose, width);
}

/// Findings grouped by who solves them. JSON keeps the plain status.
fn bucket(item: &Notice) -> &'static str {
    if item.fix == Some(crate::workspace_checks::Fix::Sync) {
        "sync"
    } else {
        item.status
    }
}

fn group_notices<'a>(audits: &'a [Audit], status: &str) -> Vec<(String, Vec<&'a Notice>)> {
    let mut places: Vec<(String, Vec<&Notice>)> = Vec::new();
    for audit in audits {
        for item in audit.items.iter().filter(|item| bucket(item) == status) {
            let name = notice_place(audit, item);
            if let Some((_, items)) = places.iter_mut().find(|(where_, _)| where_ == &name) {
                items.push(item);
            } else {
                places.push((name, vec![item]));
            }
        }
    }
    places
}

fn notice_place(audit: &Audit, item: &Notice) -> String {
    let area = item.area.unwrap_or(&audit.name);
    match &item.repo {
        Some(repo) => format!("{area}/{repo}"),
        None => area.to_owned(),
    }
}

struct Finding<'a> {
    message: &'a str,
    locations: Vec<(String, Option<&'a str>)>,
}

fn findings<'a>(audits: &'a [Audit], status: &str) -> Vec<Finding<'a>> {
    let mut results = Vec::<Finding<'a>>::new();
    let mut by_message = BTreeMap::new();
    for audit in audits {
        for item in audit.items.iter().filter(|item| bucket(item) == status) {
            let index = *by_message.entry(item.message.as_str()).or_insert_with(|| {
                results.push(Finding {
                    message: &item.message,
                    locations: Vec::new(),
                });
                results.len() - 1
            });
            let location = (notice_place(audit, item), item.suggestion.as_deref());
            if !results[index].locations.contains(&location) {
                results[index].locations.push(location);
            }
        }
    }
    results
}

const DIAGNOSTICS: [(&str, &str, TextStyle); 5] = [
    ("problem", "To fix", Style::error),
    ("sync", "Sync solves", Style::cyan),
    ("local", "Local work", Style::warn),
    ("warning", "Warning", Style::warn),
    ("incomplete", "Incomplete", Style::warn),
];

fn append_diagnosis(
    lines: &mut Vec<(TextStyle, String)>,
    notice: &Notice,
    heading: &str,
    tone: TextStyle,
    style: &Style,
) {
    if !lines.is_empty() {
        lines.push((Style::text, String::new()));
    }
    let heading = notice.section.map_or_else(
        || heading.to_owned(),
        |section| format!("{heading} · {section}"),
    );
    lines.push((tone, heading));
    lines.push((tone, style.message(&notice.message)));
    if let Some(next_step) = &notice.suggestion {
        lines.extend([
            (Style::text as TextStyle, String::new()),
            (Style::title, "Next step".into()),
            (Style::command, next_step.clone()),
        ]);
    }
}

fn location_lines(
    audit: &Audit,
    repo: Option<&str>,
    checkout: Option<&Notice>,
    style: &Style,
) -> Vec<(TextStyle, String)> {
    let path = repo.map_or_else(
        || audit.directory.clone(),
        |repo| audit.directory.join(repo),
    );
    let mut lines: Vec<(TextStyle, String)> =
        vec![(Style::file, format!("Path   {}", config::short(&path)))];
    if let Some(checkout) = checkout {
        lines.push((
            Style::repo,
            format!(
                "Checkout at check time   {}",
                style.message(&checkout.message)
            ),
        ));
    }
    lines
}

fn browse_entry(
    audit: &Audit,
    repo: Option<&str>,
    checkout: Option<&Notice>,
    verbose: bool,
    style: &Style,
) -> InspectEntry {
    let (mut counts, mut lines, mut tone) =
        ([0; DIAGNOSTICS.len()], Vec::new(), Style::ok as TextStyle);
    if let Some(checkout) = checkout {
        lines.extend(location_lines(audit, repo, Some(checkout), style));
    }
    for (index, (status, heading, diagnosis_tone)) in DIAGNOSTICS.into_iter().enumerate() {
        for item in audit
            .items
            .iter()
            .filter(|item| bucket(item) == status && item.repo.as_deref() == repo)
        {
            if counts.iter().sum::<usize>() == 0 {
                tone = diagnosis_tone;
            }
            counts[index] += 1;
            append_diagnosis(&mut lines, item, heading, diagnosis_tone, style);
        }
    }
    let attention = counts.iter().any(|&count| count > 0);
    if !attention {
        lines.push((Style::ok, "No diagnostics for this selection.".into()));
    }
    if verbose {
        for item in audit
            .items
            .iter()
            .filter(|item| item.repo.as_deref() == repo)
        {
            let (heading, tone): (&str, TextStyle) = match item.status {
                "fine" | "done" | "current" => ("Passed", Style::ok),
                "info" => ("Info", Style::dim),
                _ => continue,
            };
            append_diagnosis(&mut lines, item, heading, tone, style);
        }
    }
    if repo.is_some() && checkout.is_none() {
        lines.extend(location_lines(audit, repo, None, style));
    }
    if repo.is_none() && !audit.directory.as_os_str().is_empty() {
        lines.extend(location_lines(audit, None, None, style));
    }
    let repository = repo.map_or_else(|| audit.name.clone(), str::to_owned);
    let status = browse_counts(counts);
    InspectEntry {
        title: repo.map_or_else(
            || audit.name.clone(),
            |repo| format!("{} › {repo}", audit.name),
        ),
        label: format!("{repository} · {status}"),
        tone,
        attention,
        lines,
        children: Vec::new(),
    }
}

fn browse_counts([problems, sync, local, warnings, incomplete]: [usize; 5]) -> String {
    let counts = [
        (problems, "to fix"),
        (sync, "to sync"),
        (local, "local"),
        (warnings, "warnings"),
        (incomplete, "incomplete"),
    ];
    let labels: Vec<_> = counts
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, status)| format!("{count} {status}"))
        .collect();
    if labels.is_empty() {
        "Clear".into()
    } else {
        labels.join(" · ")
    }
}

fn browse_attention(items: &[Notice]) -> [usize; 5] {
    DIAGNOSTICS.map(|(status, _, _)| items.iter().filter(|item| bucket(item) == status).count())
}

pub(crate) enum CheckAction {
    Preview {
        workspace: String,
        repo: Option<String>,
    },
    Review(String),
    Retry(crate::log::RecordedRetry),
    /// Workspace and repository whose address does not match the archive.
    Repair(String, String),
    /// Files with two versions, in a workspace or in the shared configuration.
    Conflicts(String),
    /// Shared configuration of this computer.
    Computer,
    Again,
}

#[derive(Default)]
pub(crate) struct CheckTargets<'a> {
    pub missing: &'a [&'a str],
    pub workspaces: &'a [&'a str],
    /// Keeps the actions inside a check of one repository.
    pub repo: Option<&'a str>,
    pub actions: Vec<CheckAction>,
}

pub(crate) fn browse_findings(
    browser: ScanBrowser,
    audits: &[Audit],
    scope: &str,
    targets: CheckTargets<'_>,
    verbose: bool,
    style: &Style,
) -> crate::Result<Option<CheckAction>> {
    let mut entries = Vec::new();
    let CheckTargets {
        missing,
        workspaces,
        ..
    } = targets;
    let mut counts = [0; DIAGNOSTICS.len()];
    let mut repositories = 0;
    for audit in audits {
        let own_counts = browse_attention(&audit.items);
        for (total, count) in counts.iter_mut().zip(own_counts) {
            *total += count;
        }
        let mut entry = browse_entry(audit, None, None, verbose, style);
        let mut names = audit
            .repos
            .iter()
            .chain(&audit.items)
            .filter_map(|item| item.repo.as_deref())
            .collect::<Vec<_>>();
        names.sort_unstable();
        names.dedup();
        repositories += names.len();
        if !names.is_empty() {
            if entry.attention || verbose {
                let mut workspace = browse_entry(audit, None, None, verbose, style);
                workspace.label = "Workspace diagnostics".into();
                workspace.title = workspace.label.clone();
                entry.children.push(workspace);
            }
            for name in names {
                let checkout = audit
                    .repos
                    .iter()
                    .find(|item| item.repo.as_deref() == Some(name));
                let mut repository = browse_entry(audit, Some(name), checkout, verbose, style);
                repository.title = name.to_owned();
                entry.children.push(repository);
            }
            entry.children.sort_by_key(|child| !child.attention);
        }
        let label = if workspaces.contains(&audit.name.as_str()) {
            "Workspace · "
        } else {
            ""
        };
        entry.label = format!("{label}{} · {}", audit.name, browse_counts(own_counts));
        entry.attention = own_counts.iter().any(|&count| count > 0);
        if let Some((index, _)) = own_counts.iter().enumerate().find(|(_, count)| **count > 0) {
            entry.tone = DIAGNOSTICS[index].2;
        }
        entries.push(entry);
    }
    for name in missing {
        entries.push(InspectEntry {
            label: format!("Workspace · {name} · not yet on this computer"),
            title: (*name).into(),
            tone: Style::dim,
            attention: false,
            lines: vec![
                (
                    Style::text,
                    "This workspace has no local directory yet.".into(),
                ),
                (Style::title, "Next step".into()),
                (Style::command, format!("eng sync {name}")),
            ],
            children: Vec::new(),
        });
    }
    entries.sort_by_key(|entry| !entry.attention);
    if entries.is_empty() {
        entries.push(InspectEntry {
            label: "No diagnostics".into(),
            title: "Check complete".into(),
            tone: Style::ok,
            attention: false,
            lines: vec![(Style::ok, "No diagnostics for this selection.".into())],
            children: Vec::new(),
        });
    }
    let [problems, sync, local, warnings, incomplete] = counts;
    let mut overview = format!(
        "{problems} to fix · {sync} to sync · {local} local · {} · {}",
        super::plural(warnings, "warning"),
        super::plural(repositories, "repo")
    );
    if incomplete > 0 {
        use std::fmt::Write as _;
        let _ = write!(overview, " · {incomplete} incomplete");
    }
    browser.inspect(
        InspectView {
            title: "Check diagnostics",
            scope,
            overview: &overview,
            entries: &entries,
        },
        style,
    )?;
    Ok(None)
}

/// App report: one row per finding, with what the app can run and what is manual.
pub(crate) fn check_findings(
    browser: ScanBrowser,
    audits: &[Audit],
    scope: &str,
    targets: CheckTargets<'_>,
    log: Option<crate::picker::Finding<usize>>,
    style: &Style,
) -> crate::Result<Option<CheckAction>> {
    use crate::{
        picker::{Button, Finding, Pane},
        workspace_checks::Fix,
    };
    let CheckTargets {
        missing,
        workspaces,
        repo: checked,
        mut actions,
    } = targets;
    actions.push(CheckAction::Again);
    let again = actions.len() - 1;
    let review = actions
        .iter()
        .position(|action| matches!(action, CheckAction::Review(_)))
        .or_else(|| {
            // Incoming commits need the archive screen even with nothing to save.
            actions.push(CheckAction::Review(String::new()));
            Some(actions.len() - 1)
        });
    let retry = actions
        .iter()
        .position(|action| matches!(action, CheckAction::Retry(_)));
    let mut findings: Vec<Finding<usize>> = Vec::new();
    let mut totals = Vec::new();
    for (status, heading, tone) in DIAGNOSTICS {
        let icon = match status {
            "problem" => style.error_icon(),
            "local" => style.present(),
            "sync" => style.done_icon(),
            _ => style.warning_icon(),
        };
        let count = browse_total(audits, status);
        if count == 0 {
            continue;
        }
        let short = if status == "sync" {
            "to sync".into()
        } else {
            heading.to_lowercase()
        };
        totals.push((tone, format!("{icon} {count} {short}")));
        for audit in audits {
            let workspace = workspaces.contains(&audit.name.as_str()) && audit.name != "global";
            let absent = |item: &Notice| {
                item.repo.is_some()
                    && audit
                        .repos
                        .iter()
                        .any(|repo| repo.repo == item.repo && repo.missing_checkout)
            };
            let mut items = audit
                .items
                .iter()
                .filter(|item| bucket(item) == status)
                .collect::<Vec<_>>();
            // A missing checkout explains the findings that follow it.
            items.sort_by_key(|item| !absent(item));
            for item in items {
                let place = item.repo.as_ref().map_or_else(
                    || audit.name.clone(),
                    |repo| format!("{}/{repo}", audit.name),
                );
                let message = style.message(&item.message);
                let mut buttons = Vec::new();
                let computer = matches!(audit.name.as_str(), "configuration" | "program");
                if item.fix == Some(Fix::Conflicts) {
                    buttons.push(
                        Button::new("v", "Choose version", actions.len())
                            .suggested("the same file has two versions"),
                    );
                    actions.push(CheckAction::Conflicts(if computer {
                        "global".into()
                    } else {
                        audit.name.clone()
                    }));
                }
                if computer {
                    let button = Button::new("s", "Sync this computer", actions.len());
                    buttons.push(if item.fix == Some(Fix::Sync) {
                        button.suggested("sync solves this")
                    } else {
                        button
                    });
                    actions.push(CheckAction::Computer);
                }
                if workspace {
                    let repo = item.repo.as_deref().or(checked);
                    let target = repo.map_or_else(
                        || audit.name.clone(),
                        |repo| format!("{}/{repo}", audit.name),
                    );
                    if let (Some(Fix::Repair), Some(repo)) = (item.fix, repo) {
                        buttons.push(
                            Button::new("o", "Use registered address", actions.len())
                                .suggested("then sync can update this repo"),
                        );
                        actions.push(CheckAction::Repair(audit.name.clone(), repo.to_owned()));
                    } else {
                        let button = Button::new("s", format!("Sync {target}"), actions.len());
                        buttons.push(if item.fix == Some(Fix::Sync) {
                            button.suggested("sync solves this")
                        } else {
                            button
                        });
                        actions.push(CheckAction::Preview {
                            workspace: audit.name.clone(),
                            repo: repo.map(str::to_owned),
                        });
                    }
                } else if audit.name == "engramma" && status != "warning" {
                    if let Some(retry) = retry {
                        buttons.push(Button::new("p", "Send recorded commits", retry));
                    }
                    if let Some(review) = review {
                        buttons.push(Button::new("a", "Review archive", review));
                    }
                    if let Some(first) = buttons.first_mut() {
                        first.reason = Some("next step".into());
                    }
                }
                buttons.push(Button::new("c", "Check again", again));
                let path = item.repo.as_ref().map_or_else(
                    || audit.directory.clone(),
                    |repo| audit.directory.join(repo),
                );
                let mut lines: Vec<(TextStyle, String)> = Vec::new();
                if !path.as_os_str().is_empty() {
                    lines.push((Style::file, config::short(&path)));
                }
                lines.push((tone, format!("{icon} {message}")));
                let mut panes = vec![Pane {
                    title: place.clone(),
                    lines,
                }];
                let how: Vec<(TextStyle, String)> = match (item.fix, status) {
                    (Some(Fix::Sync), _) => vec![(
                        Style::ok,
                        "Sync solves this. It shows every change before applying it.".into(),
                    )],
                    (Some(Fix::Repair), _) => vec![
                        (
                            Style::text,
                            "Sync leaves this folder alone, because it could update the wrong project.".into(),
                        ),
                        (
                            Style::ok,
                            "Same project at another address: use the registered address here.".into(),
                        ),
                        (
                            Style::text,
                            "Another project: move the folder elsewhere, then sync clones the registered one.".into(),
                        ),
                        (
                            Style::text,
                            "Wrong address in the archive: correct repos.txt of this workspace.".into(),
                        ),
                    ],
                    (Some(Fix::Conflicts), _) => vec![
                        (
                            Style::text,
                            "The archive and this computer have different versions of the same file. Sync cannot know which one is right.".into(),
                        ),
                        (
                            Style::ok,
                            "Compare them and choose one. Both are saved before the change.".into(),
                        ),
                    ],
                    (None, "local") => vec![(
                        Style::text,
                        "Work that exists only here. Sync leaves it alone. Save, commit or push it when you are ready.".into(),
                    )],
                    (None, "problem") => vec![(
                        Style::warn,
                        "Sync does not solve this. It needs a change from you.".into(),
                    )],
                    _ => Vec::new(),
                };
                if !how.is_empty() {
                    panes.push(Pane {
                        title: "How to solve it".into(),
                        lines: how,
                    });
                }
                if let Some(step) = &item.suggestion {
                    panes.push(Pane {
                        title: "From the shell".into(),
                        lines: vec![(Style::command, step.clone())],
                    });
                }
                findings.push(Finding {
                    group: format!("{icon} {heading} · {count}"),
                    mark: (tone, icon.into()),
                    label: format!("{place} · {message}"),
                    attention: true,
                    panes,
                    buttons,
                    choices: Vec::new(),
                });
            }
        }
    }
    for name in missing {
        let mut buttons = Vec::new();
        if crate::archive::valid_workspace(name) && *name != "global" {
            buttons.push(
                Button::new("s", format!("Sync {name}"), actions.len())
                    .suggested("creates it here"),
            );
            actions.push(CheckAction::Preview {
                workspace: (*name).to_owned(),
                repo: None,
            });
        }
        buttons.push(Button::new("c", "Check again", again));
        findings.push(Finding {
            group: format!(
                "{} Not on this computer · {}",
                style.absent(),
                missing.len()
            ),
            mark: (Style::dim, style.absent().into()),
            label: (*name).into(),
            attention: false,
            panes: vec![Pane {
                title: (*name).into(),
                lines: vec![(
                    Style::text,
                    "Registered in the archive, without a folder on this computer.".into(),
                )],
            }],
            buttons,
            choices: Vec::new(),
        });
    }
    for audit in audits {
        let passed = audit
            .items
            .iter()
            .filter(|item| matches!(item.status, "fine" | "done" | "current"))
            .collect::<Vec<_>>();
        if passed.is_empty() {
            continue;
        }
        let mut lines: Vec<(TextStyle, String)> = Vec::new();
        for item in &passed {
            let place = item
                .repo
                .as_ref()
                .map_or_else(String::new, |repo| format!("{repo} · "));
            lines.push((
                Style::ok,
                format!(
                    "{} {place}{}",
                    style.ok_icon(),
                    style.message(&item.message)
                ),
            ));
        }
        findings.push(Finding {
            group: format!("{} Passed", style.ok_icon()),
            mark: (Style::ok, style.ok_icon().into()),
            label: format!("{} · {}", audit.name, super::plural(passed.len(), "check")),
            attention: false,
            panes: vec![Pane {
                title: audit.name.clone(),
                lines,
            }],
            buttons: vec![Button::new("c", "Check again", again)],
            choices: Vec::new(),
        });
    }
    findings.extend(log);
    if findings.is_empty() {
        findings.push(Finding {
            group: format!("{} Passed", style.ok_icon()),
            mark: (Style::ok, style.ok_icon().into()),
            label: "Nothing to report".into(),
            attention: false,
            panes: vec![Pane {
                title: "Check complete".into(),
                lines: vec![(Style::ok, "No diagnostics for this selection.".into())],
            }],
            buttons: vec![Button::new("c", "Check again", again)],
            choices: Vec::new(),
        });
    }
    let summary = if let Some((tone, _)) = totals.first() {
        let counts = totals
            .iter()
            .map(|(_, text)| text.as_str())
            .collect::<Vec<_>>()
            .join("   ");
        (*tone, format!("{counts}   {scope}"))
    } else {
        (
            Style::ok as TextStyle,
            format!("{} all in place   {scope}", style.ok_icon()),
        )
    };
    let report = crate::picker::findings::Report {
        title: "Check results",
        summary,
        findings,
        decision: Vec::new(),
        choosing: false,
    };
    let choice = browser.findings(&report, &mut 0, style)?;
    Ok(choice.map(|index| actions.swap_remove(index)))
}

/// Plan or result of the shared configuration, grouped by what happens.
pub(crate) fn computer_report(
    audits: &[Audit],
    dry: bool,
    style: &Style,
) -> crate::picker::findings::Report<'static, bool> {
    use crate::picker::{Button, Finding, Pane};
    let groups: [(&str, &str, TextStyle, &str); 5] = [
        ("problem", "To fix", Style::error, style.error_icon()),
        ("planned", "Will change", Style::cyan, style.done_icon()),
        ("done", "Changed", Style::ok, style.done_icon()),
        ("warning", "Warnings", Style::warn, style.warning_icon()),
        ("fine", "Already in place", Style::ok, style.ok_icon()),
    ];
    let mut findings = Vec::new();
    let mut totals = Vec::new();
    for (status, heading, tone, icon) in groups {
        let count = audits
            .iter()
            .flat_map(|audit| &audit.items)
            .filter(|item| item.status == status)
            .count();
        if count == 0 {
            continue;
        }
        totals.push(format!("{icon} {count} {}", heading.to_lowercase()));
        for item in audits
            .iter()
            .flat_map(|audit| &audit.items)
            .filter(|item| item.status == status)
        {
            let message = style.message(&item.message);
            let mut lines: Vec<(TextStyle, String)> = vec![(tone, message.clone())];
            if let Some(step) = &item.suggestion {
                lines.extend([
                    (Style::text as TextStyle, String::new()),
                    (Style::command, step.clone()),
                ]);
            }
            findings.push(Finding {
                group: format!("{icon} {heading} · {count}"),
                mark: (tone, icon.into()),
                label: message,
                attention: matches!(status, "problem" | "planned" | "warning"),
                panes: vec![Pane {
                    title: item.area.unwrap_or("this computer").into(),
                    lines,
                }],
                buttons: Vec::new(),
                choices: Vec::new(),
            });
        }
    }
    crate::picker::findings::Report {
        title: if dry { "Sync preview" } else { "Sync results" },
        summary: (
            Style::text,
            format!(
                "{}{}",
                if dry {
                    "Nothing changes until you apply. "
                } else {
                    ""
                },
                totals.join("   ")
            ),
        ),
        findings,
        decision: if dry {
            vec![
                Button::new("Esc", "Cancel", false),
                Button::new("", "Apply sync to this computer", true),
            ]
        } else {
            Vec::new()
        },
        choosing: false,
    }
}

/// Findings as JSON rows, the same for every command that reports them.
pub(crate) fn results(audits: &[Audit], style: &Style) -> Vec<serde_json::Value> {
    audits
        .iter()
        .flat_map(|audit| {
            let detail = config::short(&audit.directory);
            audit
                .items
                .iter()
                .filter(|item| item.safe_message.as_deref() != Some(""))
                .map(move |item| {
                    serde_json::json!({
                        "section": audit.name,
                        "detail": detail,
                        "repo": item.repo,
                        "status": item.status,
                        "message": style.message(&item.message),
                        "suggestion": item.suggestion,
                        "solved_by": item.fix.map(crate::workspace_checks::Fix::command),
                    })
                })
        })
        .collect()
}

fn browse_total(audits: &[Audit], status: &str) -> usize {
    audits
        .iter()
        .flat_map(|audit| &audit.items)
        .filter(|item| bucket(item) == status)
        .count()
}

pub(crate) fn json_problems(audits: &[Audit], style: &Style, verbose: bool, width: usize) {
    for (status, label, icon) in [
        (
            "problem",
            "to fix yourself",
            style.error(style.error_icon()),
        ),
        ("sync", "sync solves", style.cyan(style.done_icon())),
    ] {
        let mut places = group_notices(audits, status);
        for (_, items) in &mut places {
            items.retain(|item| item.status == "problem");
        }
        places.retain(|(_, items)| !items.is_empty());
        if !places.is_empty() {
            write_group(places, (status, label, icon), style, verbose, width, true);
        }
    }
}

fn write_group(
    places: Vec<(String, Vec<&Notice>)>,
    (status, label, icon): (&str, &str, String),
    style: &Style,
    verbose: bool,
    width: usize,
    json: bool,
) {
    use std::io::{self, IsTerminal};
    let problem = places
        .iter()
        .flat_map(|(_, items)| items)
        .any(|item| item.status == "problem");
    let terminal_error = problem && (json || !io::stdout().is_terminal());
    let write = |line: &str| {
        if terminal_error {
            eprintln!("{line}");
        } else {
            println!("{line}");
        }
    };
    let count = places.iter().map(|(_, items)| items.len()).sum::<usize>();

    write(&format!(
        " {}{} {}",
        if verbose {
            String::new()
        } else {
            format!("{icon} ")
        },
        style.bold(&match status {
            "problem" => style.error(label),
            "local" => style.warn(label),
            _ => style.cyan(label),
        }),
        style.dim(&format!("({count})"))
    ));
    let longest = places
        .iter()
        .map(|(name, _)| name.width())
        .max()
        .unwrap_or_default();
    for (name, items) in places {
        if verbose
            && (terminal_error
                || !io::stdout().is_terminal()
                || items
                    .iter()
                    .all(|item| longest + 5 + item.message.width() <= width))
        {
            let padding = " ".repeat(longest.saturating_sub(name.width()));
            for item in &items {
                write(&format!(
                    "   {}{padding}  {}",
                    style.repo(&name),
                    style.message(&item.message)
                ));
                if let Some(hint) = &item.suggestion {
                    write(&format!(
                        "       {} {}",
                        style.dim(style.suggestion()),
                        style.command(hint)
                    ));
                }
            }
            continue;
        }
        for part in wrap_words(&name, width.saturating_sub(3)) {
            write(&format!("   {}", style.repo(&part)));
        }
        for item in items {
            for line in wrap_words(&style.message(&item.message), width.saturating_sub(5)) {
                write(&format!("     {}", style.text(&line)));
            }
            if let Some(suggestion) = &item.suggestion {
                // Align wrapped command lines under the command rather than the marker.
                for (index, line) in wrap_words(suggestion, width.saturating_sub(9))
                    .into_iter()
                    .enumerate()
                {
                    let marker = if index == 0 {
                        style.dim(style.suggestion())
                    } else {
                        " ".into()
                    };
                    write(&format!("       {marker} {}", style.command(&line)));
                }
            }
        }
    }
    write("");
}

fn write_compact_findings(
    findings: &[Finding<'_>],
    label: &str,
    icon: &str,
    style: &Style,
    width: usize,
    problem: bool,
) {
    use std::io::{self, IsTerminal};
    let write = |line: &str| {
        if problem && !io::stdout().is_terminal() {
            eprintln!("{line}");
        } else {
            println!("{line}");
        }
    };
    let count: usize = findings.iter().map(|finding| finding.locations.len()).sum();
    write(&format!(
        " {icon} {} {}",
        style.bold(label),
        style.dim(&format!("({count})"))
    ));
    let mut more = false;
    for finding in findings {
        let places = finding
            .locations
            .iter()
            .map(|(place, _)| place.as_str())
            .collect::<Vec<_>>()
            .join(" · ");
        if finding.locations.len() > 1 && places.width() > width.saturating_sub(3) {
            write(&format!(
                "   {}",
                style.repo(&format!("{} locations", finding.locations.len()))
            ));
            more = true;
        } else {
            for part in wrap_words(&places, width.saturating_sub(3)) {
                write(&format!("   {}", style.repo(&part)));
            }
        }
        for line in wrap_words(&style.message(finding.message), width.saturating_sub(5)) {
            write(&format!("     {}", style.text(&line)));
        }
        let hint = finding.locations[0].1;
        let shared = finding
            .locations
            .iter()
            .all(|(_, suggestion)| *suggestion == hint);
        let example = if shared {
            hint
        } else {
            more = true;
            finding.locations.iter().find_map(|(place, hint)| {
                let hint = (*hint)?;
                for line in wrap_words(&format!("Example for {place}"), width.saturating_sub(5)) {
                    write(&format!("     {}", style.dim(&line)));
                }
                Some(hint)
            })
        };
        if let Some(hint) = example {
            for (index, line) in wrap_words(hint, width.saturating_sub(9))
                .into_iter()
                .enumerate()
            {
                let marker = if index == 0 {
                    style.dim(style.suggestion())
                } else {
                    " ".into()
                };
                write(&format!("       {marker} {}", style.command(&line)));
            }
        }
    }
    if more {
        write("   Use -v for all locations and next steps.");
    }
    write("");
}

pub(crate) fn summary_details(
    audits: &[Audit],
    style: &Style,
    verbose: bool,
    width: usize,
    log: &mut RunLog,
) {
    log.line(&format!("\n {}\n", "─".repeat(width.saturating_sub(1))));

    println!(
        "\n {}\n",
        style.brand_text(&"─".repeat(width.saturating_sub(1)))
    );
    for (status, label, icon) in [
        ("done", "changed", style.ok(style.ok_icon())),
        (
            "problem",
            "to fix yourself",
            style.error(style.error_icon()),
        ),
        ("sync", "sync solves", style.cyan(style.done_icon())),
        ("local", "only on this computer", style.warning()),
        ("warning", "warnings", style.info()),
    ] {
        if !verbose && status != "done" {
            let issues = findings(audits, status);
            if !issues.is_empty() {
                let count: usize = issues.iter().map(|finding| finding.locations.len()).sum();
                log.line(&format!(" {label} ({count})"));
                let heading = match status {
                    "problem" => style.error(label),
                    "local" => style.warn(label),
                    _ => style.cyan(label),
                };
                let problem =
                    status == "problem" || (status == "sync" && count_problems(audits) > 0);
                write_compact_findings(&issues, &heading, &icon, style, width, problem);
            }
            continue;
        }
        let places = group_notices(audits, status);
        if places.is_empty() {
            continue;
        }
        if status == "done" {
            let names = places
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>()
                .join(" · ");
            log.line(&format!(
                " {} changed ({})  {names}",
                style.ok_icon(),
                places.len()
            ));
            let prefix = format!(
                " {} {} {}  ",
                icon,
                style.ok("changed"),
                style.dim(&format!("({})", places.len()))
            );
            let indent = " ".repeat(format!(" {label} ({})  ", places.len()).width() + 2);
            for (index, line) in wrap_words(&names, width.saturating_sub(indent.len()))
                .into_iter()
                .enumerate()
            {
                println!("{}{line}", if index == 0 { &prefix } else { &indent });
            }
            println!();
            continue;
        }
        let count = places.iter().map(|(_, items)| items.len()).sum::<usize>();
        log.line(&format!(" {label} ({count})"));
        write_group(places, (status, label, icon), style, verbose, width, false);
    }
    let mut commands = audits
        .iter()
        .flat_map(|audit| &audit.items)
        .filter(|item| item.section == Some(crate::workstation_tools::OTHER_COMMANDS))
        .peekable();
    if commands.peek().is_some() {
        println!(" {}", style.title(crate::workstation_tools::OTHER_COMMANDS));
        for command in commands {
            println!("   {}", command.message);
        }
        println!();
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn summary_outcome(
    audits: &[Audit],
    style: &Style,
    log: &mut RunLog,
    dry: bool,
    failed: bool,
    elapsed: Option<Duration>,
    verbose: bool,
    width: usize,
) {
    let problems = count(audits, "problem");
    let (outcome, icon) = if failed {
        (
            format!(
                "{} problem{} to solve",
                problems.max(1),
                if problems > 1 { "s" } else { "" }
            ),
            style.warning(),
        )
    } else if dry {
        ("dry run finished".into(), style.cyan(style.preview()))
    } else if updates(audits) > 0 {
        (
            format!("{} to sync", updates(audits)),
            style.cyan(style.done_icon()),
        )
    } else if count(audits, "warning") + count(audits, "local") > 0 {
        ("done with warnings".into(), style.warning())
    } else {
        ("all in place".into(), style.ok(style.ok_icon()))
    };
    let elapsed = elapsed.map_or_else(String::new, |time| format!("  · {}s", time.as_secs()));
    log.line(&format!("\n {icon} {outcome}{elapsed}"));
    if crate::picker::in_app() {
        return;
    }
    if verbose {
        let prefix = if failed { "done: " } else { "" };
        let row = format!(" {prefix}{outcome}{elapsed}");
        let dots = "·".repeat(width.saturating_sub(row.width() + 10));
        let badge = if failed {
            style.warn("[ WARN ]")
        } else if dry {
            style.cyan("[ DRY  ]")
        } else if updates(audits) > 0 {
            style.cyan("[ SYNC ]")
        } else if count(audits, "warning") + count(audits, "local") > 0 {
            style.warn("[ WARN ]")
        } else {
            style.ok("[  OK  ]")
        };
        println!("{} {dots} {badge}", style.title(&row));
    } else {
        println!(" {icon} {}{}", style.title(&outcome), style.dim(&elapsed));
    }
    if (failed || verbose)
        && let Some(path) = log.path()
    {
        println!(
            "\n   {}",
            style.dim(&format!("log: {}", config::short(path)))
        );
    }
}

fn count_problems(audits: &[Audit]) -> usize {
    audits
        .iter()
        .flat_map(|audit| &audit.items)
        .filter(|item| bucket(item) == "sync" && item.status == "problem")
        .count()
}

/// New commits that a sync would receive.
fn updates(audits: &[Audit]) -> usize {
    audits
        .iter()
        .flat_map(|audit| &audit.items)
        .filter(|item| item.status == "planned" && item.fix.is_some())
        .count()
}

fn count(audits: &[Audit], status: &str) -> usize {
    audits
        .iter()
        .flat_map(|audit| &audit.items)
        .filter(|notice| notice.status == status)
        .count()
}
