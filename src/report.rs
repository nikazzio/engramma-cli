use crate::{
    config::{self, Config},
    log::RunLog,
    profile::ComputerProfile,
    style::Style,
    workspace_checks::{Audit, Notice},
};
use std::{collections::BTreeMap, path::Path};
use unicode_width::UnicodeWidthStr;

pub(crate) fn verbose(config: &Config, requested: bool) -> bool {
    requested
        || config::variable("ENGRAMMA_VERBOSE").as_deref() == Some("1")
        || config.get("density") == "detailed"
}

pub(crate) fn command_title(command: &str, detail: &str, style: &Style) {
    print!("{}  {}", style.brand(), style.title(command));
    if detail.is_empty() {
        println!();
    } else {
        println!("  {}", style.dim(detail));
    }
}

pub(crate) fn header(
    command: &str,
    detail: &str,
    archive: Option<&Path>,
    profile: Option<&ComputerProfile>,
    config: &Config,
    style: &Style,
    requested: bool,
) {
    let verbose = verbose(config, requested);
    let logo = verbose || command.starts_with("setup") || command.starts_with("sync");
    let host = std::process::Command::new("hostname")
        .arg("-s")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map_or_else(String::new, |output| {
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        });
    let location = archive.map_or_else(|| "no archive".into(), config::short);
    let mode = if detail.is_empty() {
        String::new()
    } else {
        format!("  · {detail}")
    };
    println!();
    if logo {
        for row in [
            "┏━╸┏┓╻┏━╸┏━┓┏━┓┏┳┓┏┳┓┏━┓",
            "┣╸ ┃┗┫┃╺┓┣┳┛┣━┫┃┃┃┃┃┃┣━┫",
            "┗━╸╹ ╹┗━┛╹┗╸╹ ╹╹ ╹╹ ╹╹ ╹",
        ] {
            println!("   {}", style.brand_text(row));
        }
        println!(
            "   {}",
            style.dim("personal context for agents, versioned and projected onto every machine")
        );
        let revision = archive
            .and_then(|path| {
                crate::git::Repository::new(path)
                    .probe(&["log", "-1", "--format=%h · %cs"])
                    .ok()
                    .flatten()
            })
            .map_or_else(
                || "no Git revision".into(),
                |text| String::from_utf8_lossy(&text).trim().to_owned(),
            );
        println!(
            " {}  {}{}  · {}",
            style.brand_text("◆"),
            style.title(command),
            style.dim(&mode),
            style.dim(&format!("{host} · {revision}"))
        );
        println!("    {}", style.dim(&format!("archive: {location}")));
    } else {
        println!(
            "{}  {}{}  · {}",
            style.brand(),
            style.title(command),
            style.dim(&mode),
            style.dim(&format!("{host} · {location}"))
        );
    }
    let version = include_str!("../VERSION").trim();
    let mut metadata = format!("v{version}");
    if let Some(profile) = profile {
        let agents = ["claude", "codex", "copilot"]
            .into_iter()
            .filter(|name| crate::project_destinations::agent(&profile.agents, name))
            .collect::<Vec<_>>();
        let names = if agents.is_empty() {
            "none".into()
        } else {
            agents.join(", ")
        };
        metadata.push_str(&format!(" · agents {names}"));
        if agents.contains(&"claude") {
            let memory = if profile.agents.claude_memory {
                "on"
            } else {
                "off"
            };
            let hook = if crate::session::configured() {
                "on"
            } else {
                "off"
            };
            metadata.push_str(&format!(
                " · Claude memory sync {memory} · session start {} (hook {hook})",
                config.get("session_start")
            ));
        }
    }
    println!(
        "{}{}",
        if logo { "    " } else { "  " },
        style.dim(&metadata)
    );
    if logo && !verbose {
        println!(
            "    {}",
            style
                .dim("one line per section, summary at the end; eng <workspace> or -v for details")
        );
    }
}

pub(crate) fn width(config: &Config) -> usize {
    let choice = config.get("width");
    let maximum = choice.parse::<usize>().unwrap_or(100);
    use std::io::{self, IsTerminal};
    let available = if io::stdout().is_terminal() {
        rustix::termios::tcgetwinsize(io::stdout())
            .ok()
            .map(|size| usize::from(size.ws_col).saturating_sub(1))
            .filter(|&width| width > 0)
            .unwrap_or(80)
    } else {
        80
    };
    available.min(maximum)
}

pub(crate) fn fit(line: &str, width: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    if line.width() <= width {
        return line.to_owned();
    }
    let mut used = 0;
    let mut result = String::new();
    for letter in line.chars() {
        used += letter.width().unwrap_or(0);
        if used >= width {
            break;
        }
        result.push(letter);
    }
    result.push('…');
    result
}

pub(crate) fn badge(message: &str, status: &str, width: usize) -> String {
    let label = match status {
        "fine" => "[  OK  ]",
        "done" => "[ DONE ]",
        "planned" => "[  DRY ]",
        "warning" | "local" | "problem" => "[ WARN ]",
        _ => return message.to_owned(),
    };
    let spacing = width.saturating_sub(message.width() + label.len()).max(2);
    format!("{message}{:spacing$}{label}", "")
}

pub(crate) fn audit(audit: &Audit, style: &Style, log: &mut RunLog, verbose: bool) -> bool {
    println!(
        " {}  {}",
        style.title(&audit.name),
        style.dim(&config::short(&audit.directory))
    );
    let verbose = verbose || config::variable("ENGRAMMA_VERBOSE").as_deref() == Some("1");
    let mut failures = false;
    let mut current = Vec::new();
    for item in &audit.items {
        let repo = item
            .repo
            .as_deref()
            .map_or_else(String::new, |name| format!("{name}: "));
        let safe = item.safe_message.as_deref().unwrap_or(&item.message);
        if !safe.is_empty() {
            log.line(&format!("   {} · {repo}{safe}", item.status));
        }
        if item.status == "current" {
            current.extend(item.repo.as_deref());
            continue;
        }
        if item.status == "problem" {
            failures = true;
            eprintln!(
                "   {} {repo}{}",
                style.error(style.error_icon()),
                style.message(&item.message)
            );
            if let Some(suggestion) = &item.suggestion {
                eprintln!("     > {suggestion}");
            }
        } else if item.status != "fine" || verbose {
            let mark = match item.status {
                "warning" => style.warning(),
                "planned" => style.cyan(style.preview()),
                "done" => style.ok(style.done_icon()),
                _ => style.dim("·"),
            };
            println!("   {mark} {repo}{}", style.message(&item.message));
            if let Some(suggestion) = &item.suggestion {
                println!("     > {suggestion}");
            }
        }
    }
    if !current.is_empty() {
        let mut line = String::new();
        let mut first = true;
        for name in current {
            if !line.is_empty() && line.width() + 2 + name.width() > 46 {
                if first {
                    println!("   · {line},  already up to date");
                    first = false;
                } else {
                    println!("     {line},");
                }
                line.clear();
            }
            if !line.is_empty() {
                line.push_str(", ");
            }
            line.push_str(name);
        }
        if first {
            println!("   · {line}  already up to date");
        } else {
            println!("     {line}");
        }
    }
    failures
}

pub(crate) fn summary(
    audits: &[Audit],
    style: &Style,
    log: &mut RunLog,
    dry: bool,
    verbose: bool,
    failed: bool,
) {
    summary_at(audits, style, log, dry, verbose, failed, 80);
}

pub(crate) fn summary_at(
    audits: &[Audit],
    style: &Style,
    log: &mut RunLog,
    dry: bool,
    verbose: bool,
    failed: bool,
    width: usize,
) {
    use std::io::{self, IsTerminal};
    println!(" {}", "─".repeat(width.saturating_sub(1)));
    let problems = count(audits, "problem");
    for (status, label) in [
        ("done", "changed"),
        ("problem", "to fix"),
        ("local", "local changes and outdated repos"),
        ("warning", "warnings"),
    ] {
        let count = count(audits, status);
        if count == 0 {
            continue;
        }
        let terminal_error = status == "problem" && !io::stdout().is_terminal();
        let write = |line: &str| {
            if terminal_error {
                eprintln!("{line}");
            } else {
                println!("{line}");
            }
        };
        let icon = if status == "problem" {
            format!("{} ", style.error(style.error_icon()))
        } else {
            String::new()
        };
        write(&format!(" {icon}{} ({count})", style.title(label)));
        let mut places: BTreeMap<String, Vec<&Notice>> = BTreeMap::new();
        for audit in audits {
            for item in audit.items.iter().filter(|item| item.status == status) {
                let place = item.repo.as_ref().map_or_else(
                    || audit.name.clone(),
                    |repo| format!("{}/{repo}", audit.name),
                );
                places.entry(place).or_default().push(item);
            }
        }
        for (place, items) in places {
            write(&format!("   {place}"));
            for item in items {
                if status != "problem" || !verbose {
                    write(&format!("     {}", style.message(&item.message)));
                }
                if let Some(suggestion) = &item.suggestion {
                    write(&format!("     > {suggestion}"));
                }
            }
        }
    }
    let outcome = if failed {
        format!(
            "{} problem{} to solve",
            problems.max(1),
            if problems > 1 { "s" } else { "" }
        )
    } else if dry {
        "dry run finished".into()
    } else if count(audits, "warning") + count(audits, "local") > 0 {
        "done with warnings".into()
    } else {
        "all in place".into()
    };
    println!(" {}", style.title(&outcome));
    if failed && let Some(path) = log.path() {
        println!(
            "{}",
            fit(&format!("   log: {}", config::short(path)), width)
        );
    }
    log.line(&outcome);
}

fn count(audits: &[Audit], status: &str) -> usize {
    audits
        .iter()
        .flat_map(|audit| &audit.items)
        .filter(|notice| notice.status == status)
        .count()
}
