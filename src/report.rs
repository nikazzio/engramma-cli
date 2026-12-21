use crate::{
    config::{self, Config},
    log::RunLog,
    profile::ComputerProfile,
    style::Style,
    workspace_checks::{Audit, Notice},
};
use std::path::Path;
mod summary;
pub(crate) use summary::{json_problems, summary, summary_details, summary_outcome};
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
    let logo = verbose || command.starts_with("setup");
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
    let columns = terminal_width().map_or(usize::MAX, |_| width(config));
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
        for line in wrap_words(
            "personal context for agents, versioned and projected onto every machine",
            columns.saturating_sub(3),
        ) {
            emit(format!("   {}", style.dim(&line)));
        }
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
        let revision = format!("{host} · {revision}");
        let heading = format!(
            " {}  {}{}",
            style.brand_text("◆"),
            style.title(command),
            style.dim(&mode)
        );
        if 7 + command.width() + mode.width() + revision.width() <= columns {
            emit(format!("{heading}  · {}", style.dim(&revision)));
        } else {
            emit(heading);
            emit(format!("    {}", style.dim(&revision)));
        }
        for line in wrap_words(&format!("archive: {location}"), columns.saturating_sub(4)) {
            emit(format!("    {}", style.dim(&line)));
        }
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
    let mut description = |text: &str| {
        for line in wrap_words(text, columns.saturating_sub(indent.len())) {
            emit(format!("{indent}{}", style.dim(&line)));
        }
    };
    description(&metadata);
}

pub(crate) fn width(config: &Config) -> usize {
    let choice = config.get("width");
    let maximum = choice.parse::<usize>().unwrap_or(100);
    terminal_width().unwrap_or(80).min(maximum)
}

pub(crate) fn terminal_width() -> Option<usize> {
    rustix::termios::tcgetwinsize(std::io::stdout())
        .ok()
        .map(|size| usize::from(size.ws_col).saturating_sub(1))
        .filter(|&width| width > 0)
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

fn block_failed(items: &[Notice]) -> bool {
    items.iter().any(|item| item.status == "error")
        || (items
            .iter()
            .any(|item| item.status == "problem" && item.repo.is_some())
            && !items
                .iter()
                .any(|item| matches!(item.status, "warning" | "local")))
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
    let icon = if block_failed(items) {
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
        let dots = "·".repeat(width.saturating_sub(row.width() + 10));
        let badge = if block_failed(items) {
            style.error("[ FAIL ]")
        } else if problems + warnings > 0 {
            style.warn("[ WARN ]")
        } else {
            style.ok("[  OK  ]")
        };
        println!("\n{} {dots} {badge}", style.title(&row));
    } else {
        let padded = title.width().max(14);
        if padded + outcome.width() + detail.width() + 6 > width {
            println!("\n {icon} {}", style.title(title));
            if !outcome.is_empty() {
                wrapped_stdout(&outcome, "   ", "   ", style, width);
            }
            wrapped_stdout(detail, "   ", "   ", style, width);
            return;
        }
        let pad = " ".repeat(padded - title.width());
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
        if !verbose && summary_status(notice.status) {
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

fn summary_status(status: &str) -> bool {
    matches!(status, "problem" | "warning" | "local")
}

fn workspace_details<'a>(
    items: impl IntoIterator<Item = &'a Notice>,
    style: &Style,
    width: usize,
    verbose: bool,
) {
    let mut section = None;
    for item in items.into_iter().filter(|item| item.repo.is_none()) {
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
    workspace_details(
        audit
            .items
            .iter()
            .filter(|item| verbose || item.status != "fine"),
        style,
        width,
        verbose,
    );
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

pub(crate) fn compact_check_workspace(audit: &Audit, style: &Style, width: usize) {
    let mut detail = config::short(&audit.directory);
    let count = audit.repos.len();
    if count > 0 {
        let noun = if count == 1 {
            "repository"
        } else {
            "repositories"
        };
        detail.push_str(&format!(" · {count} {noun} checked"));
    }
    block_heading(
        &audit.name,
        &detail,
        &audit.items,
        style,
        width,
        false,
        false,
    );
    for item in audit.items.iter().filter(|item| {
        !summary_status(item.status) && !matches!(item.status, "fine" | "incomplete")
    }) {
        let prefix = item
            .repo
            .as_ref()
            .map_or_else(String::new, |repo| format!("{repo}: "));
        status_line(
            "     ",
            &format!("{prefix}{}", item.message),
            item.status,
            style,
            width,
            false,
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
        "problem" | "warning" | "local" => &style.warning(),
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
    let repos = repo_groups(&audit.items);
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
            "problem" | "local" | "warning" => "WARN",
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

fn repo_groups<'a>(items: impl IntoIterator<Item = &'a Notice>) -> Vec<RepoGroup<'a>> {
    let mut repos: Vec<(&str, Vec<&Notice>)> = Vec::new();
    for item in items {
        let Some(repo) = item.repo.as_deref() else {
            continue;
        };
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
                .position(|item| item.status == "planned" && item.message.starts_with("checkout "))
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
    let visible = |item: &&Notice| {
        verbose
            || (!summary_status(item.status)
                && item.status != "fine"
                && (selected.is_some() || item.status != "current"))
    };
    workspace_details(audit.items.iter().filter(visible), style, width, verbose);
    let repos = repo_groups(audit.items.iter().filter(visible));
    if !verbose && selected.is_none() {
        let current = audit
            .items
            .iter()
            .filter(|item| item.status == "current")
            .count();
        if current > 0 {
            let noun = if current == 1 {
                "repository"
            } else {
                "repositories"
            };
            println!("     {current} {noun} already up to date");
        }
    }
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

pub(crate) fn wrap_words(text: &str, width: usize) -> Vec<String> {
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
