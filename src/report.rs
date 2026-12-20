use crate::{
    config::{self, Config},
    log::RunLog,
    profile::ComputerProfile,
    style::Style,
    workspace_checks::{Audit, Notice},
};
use std::{path::Path, time::Duration};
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

#[allow(clippy::too_many_arguments)]
pub(crate) fn header(
    log: &mut RunLog,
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
    let mut emit = |line: String| {
        log.line(&line);
        println!("{line}");
    };
    emit(String::new());
    if logo {
        for row in [
            "┏━╸┏┓╻┏━╸┏━┓┏━┓┏┳┓┏┳┓┏━┓",
            "┣╸ ┃┗┫┃╺┓┣┳┛┣━┫┃┃┃┃┃┃┣━┫",
            "┗━╸╹ ╹┗━┛╹┗╸╹ ╹╹ ╹╹ ╹╹ ╹",
        ] {
            emit(format!("   {}", style.brand_text(row)));
        }
        emit(format!(
            "   {}",
            style.dim("personal context for agents, versioned and projected onto every machine")
        ));
        emit(String::new());
        let revision = archive
            .and_then(|path| {
                crate::git::Repository::new(path)
                    .probe(&["log", "-1", "--format=%h · %cs"])
                    .ok()
                    .flatten()
            })
            .map_or_else(
                || "no git".into(),
                |text| String::from_utf8_lossy(&text).trim().to_owned(),
            );
        emit(format!(
            " {}  {}{}  · {}",
            style.brand_text("◆"),
            style.title(command),
            style.dim(&mode),
            style.dim(&format!("{host} · {revision}"))
        ));
        emit(format!(
            "    {}",
            style.dim(&format!("archive: {location}"))
        ));
    } else {
        emit(format!(
            "{}  {}{}  · {}",
            style.brand(),
            style.title(command),
            style.dim(&mode),
            style.dim(&format!("{host} · {location}"))
        ));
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
    let indent = if logo { "    " } else { "  " };
    emit(format!("{indent}{}", style.dim(&metadata)));
    if logo && !verbose {
        emit(format!(
            "{indent}{}",
            style
                .dim("one line per section, summary at the end; eng <workspace> or -v for details")
        ));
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

pub(crate) fn section(title: &str, style: &Style, width: usize) {
    println!(
        "\n {} {}",
        style.title(title),
        style.rule(&"━".repeat(width.saturating_sub(title.width() + 3)))
    );
}

fn block_status(
    title: &str,
    items: &[Notice],
    style: &Style,
    selected_repo: bool,
) -> (String, String, usize, usize) {
    let count = |status| items.iter().filter(|item| item.status == status).count();
    let problems = count("problem");
    let warnings = count("warning") + if selected_repo { 0 } else { count("local") };
    let checks = count("fine");
    let plural =
        |count, singular: &str| format!("{count} {singular}{}", if count == 1 { "" } else { "s" });
    let noun = match title {
        "tools" => "tool",
        "configuration" => "file",
        _ => "check",
    };
    let outcome = match (problems, warnings) {
        (0, _) if selected_repo && count("local") > 0 => String::new(),
        (0, 0) if count("done") + count("planned") > 0 => String::new(),
        (0, 0) if checks == 0 && count("info") > 0 => String::new(),
        (0, 0) if checks == 0 => "ok".to_owned(),
        (0, 0) => format!("{} ok", plural(checks, noun)),
        (0, warnings) => plural(warnings, "warning"),
        (problems, 0) => format!("{problems} to fix"),
        (problems, warnings) => format!("{problems} to fix · {}", plural(warnings, "warning")),
    };
    let icon = if items.iter().any(|item| {
        item.status == "problem" && item.repo.is_some() && warnings == 0 && count("local") == 0
    }) {
        style.error(style.error_icon())
    } else if problems > 0 || warnings > 0 || count("local") > 0 {
        style.warning()
    } else if items.iter().any(Notice::missing_upstream)
        || (count("info") > 0 && checks == 0 && count("done") == 0 && count("planned") == 0)
    {
        style.info()
    } else if count("planned") > 0 {
        style.cyan(style.preview())
    } else if count("done") > 0 {
        style.changed(style.done_icon())
    } else {
        style.ok(style.ok_icon())
    };
    (icon, outcome, problems, warnings)
}

pub(crate) fn log_block(
    log: &mut RunLog,
    title: &str,
    detail: &str,
    items: &[Notice],
    style: &Style,
    selected: bool,
) {
    let (icon, outcome, _, _) = block_status(title, items, style, selected);
    let pad = " ".repeat(14usize.saturating_sub(title.width()));
    log.line(&format!("\n {icon} {title}{pad} {outcome}  {detail}"));
}

pub(crate) fn block_heading(
    title: &str,
    detail: &str,
    items: &[Notice],
    style: &Style,
    width: usize,
    verbose: bool,
    selected_repo: bool,
) {
    let (icon, outcome, problems, warnings) = block_status(title, items, style, selected_repo);
    if verbose {
        let detail = if detail.is_empty() {
            String::new()
        } else {
            format!("  {detail}")
        };
        let row = format!(" {title}{detail}  · {outcome}");
        if row.width() + 10 > width {
            println!("\n {icon} {}", style.title(title));
            wrapped_stdout(&format!("{outcome}{detail}"), "   ", "   ", style, width);
            return;
        }
        if problems > 0 {
            let dots = "·".repeat(width.saturating_sub(row.width() + 10).max(1));
            println!("\n{} {dots} {}", style.title(&row), style.error("[ FAIL ]"));
        } else {
            let dots = "·".repeat(width.saturating_sub(row.width() + 10));
            let badge = if warnings > 0 {
                style.warn("[ WARN ]")
            } else {
                style.ok("[  OK  ]")
            };
            println!("\n{} {dots} {badge}", style.title(&row));
        }
    } else {
        let pad = " ".repeat(14usize.saturating_sub(title.width()));
        let result = if problems == 0 {
            style.dim(&outcome)
        } else if let Some((issues, warnings)) = outcome.split_once(" · ") {
            format!(
                "{} {}",
                style.warn(issues),
                style.dim(&format!("· {warnings}"))
            )
        } else {
            style.warn(&outcome)
        };
        let suffix = if detail.is_empty() {
            String::new()
        } else {
            format!("  {}", style.warn(detail))
        };
        println!("\n {icon} {}{pad} {result}{suffix}", style.title(title));
    }
}

pub(crate) fn block(
    title: &str,
    detail: &str,
    items: &[Notice],
    style: &Style,
    width: usize,
    verbose: bool,
    expanded: bool,
) {
    block_heading(title, detail, items, style, width, verbose, false);
    for notice in items {
        if !expanded && !verbose {
            continue;
        }
        if notice.status == "problem" && !verbose {
            continue;
        }
        let label = notice
            .repo
            .as_ref()
            .map_or_else(String::new, |repo| format!("{repo}: "));
        status_line(
            "     ",
            &format!("{label}{}", notice.message),
            notice.status,
            style,
            width,
            verbose,
        );
    }
}

pub(crate) fn status_line(
    indent: &str,
    message: &str,
    status: &str,
    style: &Style,
    width: usize,
    verbose: bool,
) {
    let mark = if verbose {
        match status {
            "error" => style.error("[ FAIL ]"),
            "skipped" => style.warn("[ SKIP ]"),
            "problem" | "warning" | "local" => style.warn("[ WARN ]"),
            "planned" => style.cyan("[ DRY  ]"),
            "done" => style.ok("[ DONE ]"),
            "fine" | "current" => style.ok("[  OK  ]"),
            _ => style.cyan("[ INFO ]"),
        }
    } else {
        match status {
            "error" => style.error(style.error_icon()),
            "problem" => style.warning(),
            "warning" | "local" => style.warning(),
            "skipped" => style.dim("–"),
            "planned" => style.cyan(style.preview()),
            "done" => style.changed(style.done_icon()),
            "fine" | "current" => style.ok(style.ok_icon()),
            _ => style.info(),
        }
    };
    use std::io::{self, IsTerminal};
    let message = style.message(message);
    let available = width.saturating_sub(indent.width() + if verbose { 9 } else { 3 });
    if !io::stdout().is_terminal() && message.width() > available {
        println!("{indent}{message}  {mark}");
        return;
    }
    let continuation = indent.replace('├', "│").replace(['└', '─'], " ");
    for (index, line) in wrap_lines(
        &format!("{indent}{message}"),
        available + indent.width(),
        width.saturating_sub(indent.width() + 2),
    )
    .iter()
    .enumerate()
    {
        if index == 0 {
            let line = line.strip_prefix(indent).unwrap_or(line);
            let pad =
                " ".repeat((if verbose { 1 } else { 2 }) + available.saturating_sub(line.width()));
            let text = if indent.contains("─ ") {
                if let Some((repo, state)) = line.split_once("  ") {
                    format!("{}  {}", style.text(repo), style.dim(state))
                } else {
                    style.text(line)
                }
            } else {
                line.to_owned()
            };
            println!("{}{text}{pad}{mark}", style.rule(indent));
        } else {
            println!("{}  {line}", style.rule(&continuation));
        }
    }
}

fn workspace_details(audit: &Audit, style: &Style, width: usize, verbose: bool) {
    let mut section = None;
    for item in audit
        .items
        .iter()
        .filter(|item| item.repo.is_none() && (verbose || item.status != "fine"))
    {
        if section != item.section {
            section = item.section;
            if let Some(title) = section {
                println!("   {}", style.dim(title));
            }
        }
        tree_notice(item, style, "     ", width, verbose);
    }
}

pub(crate) fn check_workspace(
    audit: &Audit,
    style: &Style,
    width: usize,
    verbose: bool,
    expanded: bool,
) {
    block_heading(
        &audit.name,
        &config::short(&audit.directory),
        &audit.items,
        style,
        width,
        verbose,
        false,
    );
    if !expanded && !verbose {
        return;
    }
    workspace_details(audit, style, width, verbose);
    if audit.repos.is_empty() {
        return;
    }
    println!("   {}", style.dim("repo"));
    let missing = audit
        .repos
        .iter()
        .filter(|row| row.status == "error" && !row.message.is_empty())
        .collect::<Vec<_>>();
    let rows = audit
        .repos
        .iter()
        .filter(|row| row.status != "error" || row.message.is_empty())
        .collect::<Vec<_>>();
    let longest = audit
        .repos
        .iter()
        .filter_map(|row| row.repo.as_deref())
        .map(|name| name.width())
        .max()
        .unwrap_or(0)
        .min(width / 3);
    for (index, row) in rows.iter().enumerate() {
        let last = index + 1 == rows.len() && missing.is_empty();
        let name = row.repo.as_deref().unwrap_or_default();
        let pad = " ".repeat(longest.saturating_sub(name.width()));
        let branch = if last { "└─" } else { "├─" };
        status_line(
            &format!("   {branch} "),
            &format!("{name}{pad}  {}", row.message),
            row.status,
            style,
            width,
            verbose,
        );
        for item in audit.items.iter().filter(|item| {
            item.repo == row.repo
                && (verbose || item.status != "fine")
                && item.message != row.message
        }) {
            status_line(
                if last { "        " } else { "   │    " },
                &item.message,
                item.status,
                style,
                width,
                verbose,
            );
        }
    }
    if let Some(first) = missing.first() {
        let names = missing
            .iter()
            .filter_map(|row| row.repo.as_deref())
            .collect::<Vec<_>>()
            .join(", ");
        status_line(
            "   └─ ",
            &format!("{names}  {}", first.message),
            first.status,
            style,
            width,
            verbose,
        );
    }
}

pub(crate) fn log_notice(
    log: &mut RunLog,
    item: &Notice,
    style: &Style,
    prefix: &str,
    width: usize,
) {
    let safe = item.safe_message.as_deref().unwrap_or(&item.message);
    if safe.is_empty() {
        return;
    }
    let message = style.message(safe);
    let mark = match item.status {
        "fine" | "current" => "[  OK  ]",
        "done" => style.done_icon(),
        "planned" => style.preview(),
        "error" => style.error_icon(),
        "problem" => &style.warning(),
        "warning" | "local" => &style.warning(),
        _ => &style.info(),
    };
    let padding = width
        .saturating_sub(prefix.width() + message.width() + 1)
        .max(2);
    log.line(&format!("{prefix}{message}{}{mark}", " ".repeat(padding)));
    if item.safe_message.is_none()
        && let Some(hint) = &item.suggestion
    {
        log.line(&format!("       > {hint}"));
    }
}

fn log_workspace(
    audit: &Audit,
    log: &mut RunLog,
    title: &str,
    style: &Style,
    width: usize,
    selected: bool,
) {
    if !log.enabled() {
        return;
    }
    log_block(
        log,
        title,
        &config::short(&audit.directory),
        &audit.items,
        style,
        selected,
    );
    let mut section = None;
    let (hidden, visible): (Vec<_>, Vec<_>) = audit
        .items
        .iter()
        .filter(|n| n.repo.is_none())
        .partition(|n| n.status == "fine");
    for item in visible {
        if section != item.section {
            section = item.section;
            if let Some(name) = section {
                log.line(&format!("   {name}"));
            }
        }
        log_notice(log, item, style, "     ", 0);
    }
    let repos = repo_groups(&audit.items, true);
    if !repos.is_empty() {
        log.line("   repo");
    }
    let longest = repos
        .iter()
        .flat_map(|group| group.names.iter().map(|name| name.width()))
        .max()
        .unwrap_or(0)
        .min(width / 3);
    for (index, group) in repos.iter().enumerate() {
        let name = &group.names[0];
        let items = &group.notices;
        let last = index + 1 == repos.len();
        let branch = if last { "└─" } else { "├─" };
        let primary = primary_notice(items);
        let pad = " ".repeat(longest.saturating_sub(name.width()));
        log_notice(
            log,
            items[primary],
            style,
            &format!("   {branch} {name}{pad}  "),
            width,
        );
        for line in &group.names[1..] {
            log.line(&format!("{}{line}", if last { "      " } else { "   │  " }));
        }
        for (i, item) in items.iter().enumerate() {
            if i != primary {
                log_notice(
                    log,
                    item,
                    style,
                    if last { "        " } else { "   │    " },
                    width,
                );
            }
        }
    }
    for item in hidden {
        log_notice(log, item, style, "     ", 0);
    }
}

pub(crate) fn log_audit(audit: &Audit, log: &mut RunLog) {
    log.line(&format!(
        "\n {}  {}",
        audit.name,
        config::short(&audit.directory)
    ));
    let mut section = None;
    for item in &audit.items {
        let safe = item.safe_message.as_deref().unwrap_or(&item.message);
        if safe.is_empty() {
            continue;
        }
        let group = if item.repo.is_some() {
            "repo"
        } else {
            item.section.or(item.area).unwrap_or("")
        };
        if section != Some(group) && !group.is_empty() {
            log.line(&format!("   {group}"));
        }
        section = Some(group);
        let repo = item
            .repo
            .as_deref()
            .map_or_else(String::new, |name| format!("{name}  "));
        let status = match item.status {
            "fine" | "current" => "OK",
            "planned" => "DRY",
            "error" => "FAIL",
            "problem" => "WARN",
            "local" | "warning" => "WARN",
            "done" => "DONE",
            _ => "INFO",
        };
        log.line(&format!("     {repo}{safe}  [{status:^6}]"));
        if item.safe_message.is_none()
            && let Some(hint) = &item.suggestion
        {
            log.line(&format!("       > {hint}"));
        }
    }
}

pub(crate) fn audit(audit: &Audit, style: &Style, log: &mut RunLog, verbose: bool) -> bool {
    println!(
        " {}  {}",
        style.title(&audit.name),
        style.dim(&config::short(&audit.directory))
    );
    log_audit(audit, log);
    let verbose = verbose || config::variable("ENGRAMMA_VERBOSE").as_deref() == Some("1");
    for item in &audit.items {
        if item.status != "fine" || verbose {
            audit_line(item, style, "   ");
        }
    }
    audit.items.iter().any(|item| item.status == "problem")
}

struct RepoGroup<'a> {
    names: Vec<String>,
    notices: Vec<&'a Notice>,
}

impl RepoGroup<'_> {
    fn append(&mut self, name: &str) {
        let line = self.names.last_mut().expect("group has a first name");
        if line.width() + 2 + name.width() > 46 {
            line.push(',');
            self.names.push(name.to_owned());
        } else {
            line.push_str(", ");
            line.push_str(name);
        }
    }
}

fn repo_groups(items: &[Notice], verbose: bool) -> Vec<RepoGroup<'_>> {
    let mut repos: Vec<(&str, Vec<&Notice>)> = Vec::new();
    for item in items {
        let Some(repo) = item.repo.as_deref() else {
            continue;
        };
        if item.status == "fine" && !verbose {
            continue;
        }
        if let Some((_, notices)) = repos.iter_mut().find(|(name, _)| *name == repo) {
            notices.push(item);
        } else {
            repos.push((repo, vec![item]));
        }
    }
    let mut groups: Vec<RepoGroup<'_>> = Vec::new();
    for (name, notices) in repos {
        if let [notice]=notices.as_slice() && notice.status=="current"
            && let Some(group)=groups.iter_mut().find(|g|matches!(g.notices.as_slice(),[n] if n.status=="current" && n.message==notice.message)) {
            group.append(name);
        } else {
            groups.push(RepoGroup{names:vec![name.to_owned()],notices});
        }
    }
    groups
}

fn primary_notice(notices: &[&Notice]) -> usize {
    notices
        .iter()
        .position(|item| item.status == "local")
        .or_else(|| {
            notices
                .iter()
                .position(|item| item.status == "done" && item.message.starts_with("cloned ·"))
        })
        .or_else(|| {
            notices
                .iter()
                .position(|item| matches!(item.status, "problem" | "planned" | "current"))
        })
        .unwrap_or(0)
}

pub(crate) fn sync_audit(
    audit: &Audit,
    style: &Style,
    log: &mut RunLog,
    width: usize,
    verbose: bool,
    selected: Option<&str>,
) -> bool {
    let title = selected.map_or_else(
        || audit.name.clone(),
        |repo| format!("{}/{repo}", audit.name),
    );
    block_heading(
        &title,
        &config::short(&audit.directory),
        &audit.items,
        style,
        width,
        verbose,
        selected.is_some(),
    );
    log_workspace(audit, log, &title, style, width, selected.is_some());
    let failed = audit.items.iter().any(|item| item.status == "problem");
    if !verbose && audit.items.iter().all(|item| item.status == "fine") {
        return failed;
    }
    workspace_details(audit, style, width, verbose);
    let repos = repo_groups(&audit.items, verbose);
    if !repos.is_empty() {
        println!("   {}", style.dim("repo"));
    }
    let longest = repos
        .iter()
        .flat_map(|group| group.names.iter().map(|name| name.width()))
        .max()
        .unwrap_or(0)
        .min(width / 3);
    for (index, group) in repos.iter().enumerate() {
        let name = &group.names[0];
        let notices = &group.notices;
        let last = index + 1 == repos.len();
        let branch = if last { "└─" } else { "├─" };
        let rail = if last { "      " } else { "   │  " };
        let primary = primary_notice(notices);
        let head = notices[primary];
        status_line(
            &format!("   {branch} "),
            &format!(
                "{name}{}  {}",
                " ".repeat(longest.saturating_sub(name.width())),
                head.message
            ),
            if head.status == "local" {
                "skipped"
            } else {
                head.status
            },
            style,
            width,
            verbose,
        );
        for line in &group.names[1..] {
            println!("{}{}", style.rule(rail), style.text(line));
        }
        for (index, item) in notices.iter().enumerate() {
            if index != primary {
                tree_notice(item, style, &format!("{rail}  "), width, verbose);
            } else if let Some(hint) = &item.suggestion {
                wrapped_stdout(
                    hint,
                    &format!("{rail}> "),
                    &format!("{rail}  "),
                    style,
                    width,
                );
            }
        }
    }
    failed
}

fn tree_notice(item: &Notice, style: &Style, indent: &str, width: usize, verbose: bool) {
    status_line(indent, &item.message, item.status, style, width, verbose);
    if let Some(hint) = &item.suggestion {
        wrapped_stdout(
            hint,
            &format!("{indent}> "),
            &format!("{indent}  "),
            style,
            width,
        );
    }
}

fn audit_line(item: &Notice, style: &Style, indent: &str) {
    let repo = item
        .repo
        .as_deref()
        .map_or_else(String::new, |name| format!("{name}: "));
    let mark = match item.status {
        "problem" => style.error(style.error_icon()),
        "warning" => style.warning(),
        "planned" => style.cyan(style.preview()),
        "done" => style.changed(style.done_icon()),
        _ => style.dim("·"),
    };
    let line = format!("{indent}{mark} {repo}{}", style.message(&item.message));
    if item.status == "problem" {
        eprintln!("{line}");
        if let Some(suggestion) = &item.suggestion {
            eprintln!("{indent}  > {suggestion}");
        }
    } else {
        println!("{line}");
        if let Some(suggestion) = &item.suggestion {
            println!("{indent}  > {suggestion}");
        }
    }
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
    summary_details(audits, style, verbose, width, log);
    summary_outcome(audits, style, log, dry, failed, None, verbose, width);
}

pub(crate) fn summary_details(
    audits: &[Audit],
    style: &Style,
    verbose: bool,
    width: usize,
    log: &mut RunLog,
) {
    log.line(&format!("\n {}\n", "─".repeat(width.saturating_sub(1))));
    use std::io::{self, IsTerminal};
    println!(
        "\n {}\n",
        style.brand_text(&"─".repeat(width.saturating_sub(1)))
    );
    let place = |audit: &Audit, item: &Notice| {
        let area = item.area.unwrap_or(&audit.name);
        match &item.repo {
            Some(repo) => format!("{area}/{repo}"),
            None => area.to_owned(),
        }
    };
    for (status, label, icon) in [
        ("done", "changed", style.ok(style.ok_icon())),
        ("problem", "to fix", style.error(style.error_icon())),
        ("local", "local changes and outdated repos", style.warning()),
        ("warning", "warnings", style.info()),
    ] {
        let mut places: Vec<(String, Vec<&Notice>)> = Vec::new();
        for audit in audits {
            for item in audit.items.iter().filter(|item| item.status == status) {
                let name = place(audit, item);
                if let Some((_, items)) = places.iter_mut().find(|(where_, _)| where_ == &name) {
                    items.push(item);
                } else {
                    places.push((name, vec![item]));
                }
            }
        }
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
        let terminal_error = status == "problem" && !io::stdout().is_terminal();
        let write = |line: &str| {
            if terminal_error {
                eprintln!("{line}");
            } else {
                println!("{line}");
            }
        };
        let count = places.iter().map(|(_, items)| items.len()).sum::<usize>();
        log.line(&format!(" {label} ({count})"));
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
            if verbose && status == "problem" {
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

fn wrap_words(text: &str, width: usize) -> Vec<String> {
    wrap_lines(text, width, width)
}

fn wrap_lines(text: &str, first: usize, continuation: usize) -> Vec<String> {
    let mut width = first.max(1);
    let mut rendered = Vec::new();
    for line in text.lines() {
        let mut rest = line;
        while rest.width() > width {
            let mut used = 0;
            let mut space = None;
            let mut end = 0;
            for (index, ch) in rest.char_indices() {
                used += unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
                if used > width && end != 0 {
                    break;
                }
                if ch.is_whitespace() && used > width / 2 + 1 && index > 0 {
                    space = Some(index);
                }
                end = index + ch.len_utf8();
            }
            let split = space.unwrap_or(end);
            rendered.push(rest[..split].to_owned());
            rest = if space.is_some() {
                rest[split..].trim_start()
            } else {
                &rest[split..]
            };
            width = continuation.max(1);
        }
        if !rest.is_empty() {
            rendered.push(rest.to_owned());
        }
    }
    rendered
}

pub(crate) fn wrapped_stdout(
    text: &str,
    prefix: &str,
    continuation: &str,
    style: &Style,
    width: usize,
) {
    for (index, line) in wrap_words(text, width.saturating_sub(continuation.width()))
        .into_iter()
        .enumerate()
    {
        println!(
            "{}{}",
            if index == 0 { prefix } else { continuation },
            style.dim(&line)
        );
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
