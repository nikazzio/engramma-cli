use super::{Audit, Notice, RunLog, Style, config, wrap_words};
use crate::picker::{CheckBrowser, InspectEntry, InspectView, TextStyle};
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

fn group_notices<'a>(audits: &'a [Audit], status: &str) -> Vec<(String, Vec<&'a Notice>)> {
    let mut places: Vec<(String, Vec<&Notice>)> = Vec::new();
    for audit in audits {
        for item in audit.items.iter().filter(|item| item.status == status) {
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
        for item in audit.items.iter().filter(|item| item.status == status) {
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

const DIAGNOSTICS: [(&str, &str, TextStyle); 4] = [
    ("problem", "To fix", Style::error),
    ("local", "Local work", Style::warn),
    ("warning", "Warning", Style::warn),
    ("incomplete", "Incomplete", Style::warn),
];

fn diagnostic_kind(status: &str) -> Option<(&'static str, TextStyle)> {
    DIAGNOSTICS
        .iter()
        .find(|(kind, _, _)| *kind == status)
        .map(|&(_, heading, tone)| (heading, tone))
}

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

pub(crate) fn browse_findings(
    browser: CheckBrowser,
    audits: &[Audit],
    scope: &str,
    style: &Style,
) -> crate::Result<()> {
    let mut entries = Vec::new();
    let mut counts = [0; DIAGNOSTICS.len()];
    for (index, (status, heading, tone)) in DIAGNOSTICS.into_iter().enumerate() {
        for audit in audits {
            for item in audit.items.iter().filter(|item| item.status == status) {
                let place = notice_place(audit, item);
                let message = style.message(&item.message);
                let repo = item.repo.as_deref();
                let checkout =
                    repo.and_then(|_| audit.repos.iter().find(|row| row.repo == item.repo));
                let mut lines = Vec::new();
                append_diagnosis(&mut lines, item, heading, tone, style);
                lines.push((Style::text, String::new()));
                lines.extend(location_lines(audit, repo, checkout, style));
                let area = item.area.unwrap_or(&audit.name);
                let title = repo.map_or_else(|| area.to_owned(), |repo| format!("{area} › {repo}"));
                entries.push(InspectEntry {
                    label: format!("{heading} · {place} · {message}"),
                    title,
                    tone,
                    attention: true,
                    lines,
                });
                counts[index] += 1;
            }
        }
    }
    let mut repositories = 0;
    for audit in audits {
        for checkout in &audit.repos {
            let Some(repo) = checkout.repo.as_deref() else {
                continue;
            };
            let place = notice_place(audit, checkout);
            let mut lines = location_lines(audit, Some(repo), Some(checkout), style);
            let mut diagnoses = audit
                .items
                .iter()
                .filter(|item| item.repo == checkout.repo)
                .filter_map(|item| diagnostic_kind(item.status).map(|kind| (item, kind)))
                .collect::<Vec<_>>();
            diagnoses.sort_by_key(|(item, _)| item.status != "problem");
            if diagnoses.is_empty() {
                lines.push((Style::ok, "No diagnostics for this repository.".into()));
            } else {
                for (item, (heading, tone)) in diagnoses {
                    append_diagnosis(&mut lines, item, heading, tone, style);
                }
            }
            entries.push(InspectEntry {
                label: format!(
                    "Repository · {place} · {}",
                    style.message(&checkout.message)
                ),
                title: format!("{} › {repo}", audit.name),
                tone: match checkout.status {
                    "error" => Style::error,
                    "warning" | "local" => Style::warn,
                    _ => Style::ok,
                },
                attention: false,
                lines,
            });
            repositories += 1;
        }
    }
    if !entries.is_empty() {
        let [problems, local, warnings, incomplete] = counts;
        let mut overview = format!(
            "{problems} to fix · {local} local · {warnings} warnings · {repositories} repos"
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
    }
    Ok(())
}

pub(crate) fn json_problems(audits: &[Audit], style: &Style, verbose: bool, width: usize) {
    let places = group_notices(audits, "problem");
    if !places.is_empty() {
        write_group(
            places,
            ("problem", "to fix", style.error(style.error_icon())),
            style,
            verbose,
            width,
            true,
        );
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
    let terminal_error = status == "problem" && (json || !io::stdout().is_terminal());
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
        ("problem", "to fix", style.error(style.error_icon())),
        ("local", "local changes and outdated repos", style.warning()),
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
                write_compact_findings(&issues, &heading, &icon, style, width, status == "problem");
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
    } else if count(audits, "warning") + count(audits, "local") > 0 {
        ("done with warnings".into(), style.warning())
    } else {
        ("all in place".into(), style.ok(style.ok_icon()))
    };
    let elapsed = elapsed.map_or_else(String::new, |time| format!("  · {}s", time.as_secs()));
    if verbose {
        let prefix = if failed { "done: " } else { "" };
        let row = format!(" {prefix}{outcome}{elapsed}");
        let dots = "·".repeat(width.saturating_sub(row.width() + 10));
        let badge = if failed {
            style.warn("[ WARN ]")
        } else if dry {
            style.cyan("[ DRY  ]")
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
    log.line(&format!("\n {icon} {outcome}{elapsed}"));
}

fn count(audits: &[Audit], status: &str) -> usize {
    audits
        .iter()
        .flat_map(|audit| &audit.items)
        .filter(|notice| notice.status == status)
        .count()
}
