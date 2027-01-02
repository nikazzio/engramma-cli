use crate::report::plural;
use crate::{
    Error, Result, archive,
    config::{self, Config},
    git::Repository,
    picker,
    profile::ComputerProfile,
    repo_state::repo_details,
    style::{Style, shell_path},
};
use std::{
    ffi::OsStr,
    fs,
    io::{self, IsTerminal, Write},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    time::SystemTime,
};

pub(crate) enum Mode {
    Short,
    Summary,
    Verbose,
    Browse,
}

pub(crate) fn home_summary(dir: &Path) -> Result<String> {
    let git = Repository::new(dir);
    let changed = git.changed_files()?;
    let files = format!("{} to save", plural(changed, "file"));
    if !git.has_upstream()? {
        return Ok(format!("{files} · No upstream configured"));
    }
    let ahead = git.commit_count("@{upstream}..HEAD")?;
    let behind = git.commit_count("HEAD..@{upstream}")?;
    let freshness = last_fetch(&git).ok().flatten().map_or_else(
        || "Last known remote state".to_owned(),
        |age| format!("Fetched {age}"),
    );
    Ok(format!(
        "{files} · {} to send · {} to receive · {freshness}",
        plural(ahead, "commit"),
        plural(behind, "commit"),
    ))
}

pub(crate) fn mode(args: &[&str], interactive: bool) -> Result<Mode> {
    let mut short = false;
    let mut verbose = false;
    let mut browse = false;
    let mut positional = false;
    for &arg in args {
        match arg {
            "--short" => short = true,
            "-v" | "--verbose" => verbose = true,
            "--browse" => {
                browse = true;
                verbose = true;
            }
            "--" => return Err(Error::usage("status", "Unexpected --")),
            flag if flag.starts_with('-') => {
                return Err(Error::usage(
                    "status",
                    format!("eng status does not accept options: {flag}"),
                ));
            }
            _ => positional = true,
        }
    }
    if short && verbose {
        return Err(Error::usage(
            "status",
            "--short and --verbose cannot be combined",
        ));
    }
    if browse && !interactive {
        return Err(Error::usage(
            "status",
            "--browse needs an interactive terminal",
        ));
    }
    if positional {
        return Err(Error::usage(
            "status",
            "eng status does not accept arguments",
        ));
    }
    Ok(if short {
        Mode::Short
    } else if browse {
        Mode::Browse
    } else if verbose {
        Mode::Verbose
    } else {
        Mode::Summary
    })
}

pub(crate) fn last_fetch(git: &Repository<'_>) -> Result<Option<String>> {
    let Some(path) = git.probe(&[
        "rev-parse",
        "--path-format=absolute",
        "--git-path",
        "FETCH_HEAD",
    ])?
    else {
        return Ok(None);
    };
    let path = Path::new(OsStr::from_bytes(path.strip_suffix(b"\n").unwrap_or(&path)));
    Ok(fs::metadata(path)
        .ok()
        .filter(|metadata| metadata.len() > 0)
        .and_then(|metadata| metadata.modified().ok())
        .map(age))
}

pub(crate) fn age(modified: SystemTime) -> String {
    let seconds = SystemTime::now()
        .duration_since(modified)
        .unwrap_or_default()
        .as_secs();
    match seconds {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} ago", plural((seconds / 60) as usize, "minute")),
        3600..=86399 => format!("{} ago", plural((seconds / 3600) as usize, "hour")),
        _ => format!("{} ago", plural((seconds / 86400) as usize, "day")),
    }
}

fn save_hint(dir: &Path, git: &Repository<'_>, style: &Style) -> Result<String> {
    let status = git.probe(&["status", "--porcelain"])?.unwrap_or_default();
    let status = String::from_utf8_lossy(&status);
    let mut areas = Vec::new();
    let mut other = false;
    for line in status.lines() {
        let Some(file) = line.get(3..) else {
            continue;
        };
        let file = file.trim_start_matches('"');
        let area = if let Some((name, _)) = file
            .strip_prefix("workspaces/")
            .and_then(|file| file.split_once('/'))
        {
            name
        } else if crate::archive::shared_path(file) {
            "shared"
        } else {
            other = true;
            continue;
        };
        if !areas.contains(&area) {
            areas.push(area);
        }
    }
    let mut commands = areas
        .iter()
        .map(|area| style.command(&format!("eng save {area}")))
        .collect::<Vec<_>>();
    if other {
        commands.push(format!(
            "add and commit manually the engramma files outside the workspaces in {}",
            config::short(dir)
        ));
    }
    Ok(commands.join(&format!(" {} ", style.dim("·"))))
}

struct Row {
    name: String,
    local: String,
    remote: String,
    aligned: bool,
}

impl Row {
    fn print(&self, width: usize, style: &Style) {
        let connector = if style.ascii_icons() {
            "---->"
        } else {
            "━━━━▶"
        };
        let colored = if self.aligned {
            style.ok(&self.remote)
        } else {
            style.warn(&self.remote)
        };
        if width < 68 || self.name.chars().count() > 23 || self.local.chars().count() > 23 {
            println!(
                "  {}\n    {}  {connector}  {colored}",
                style.text(&self.name),
                self.local
            );
        } else {
            println!(
                "  {:23} {:23} {}  {colored}",
                self.name,
                self.local,
                style.dim(connector)
            );
        }
    }
}

fn browse(labels: &[String], paths: &[PathBuf], style: &Style) -> Result<()> {
    if labels.is_empty() {
        println!("  No local projects to browse.");
        return Ok(());
    }
    let mut answer = String::new();
    let mut state = picker::SelectionState::default();
    while let Some(index) = picker::choose("Project details", "", labels, &mut state, style)? {
        let (Some(label), Some(dir)) = (labels.get(index), paths.get(index)) else {
            return Err(Error::fail("Invalid project selection"));
        };
        let git = Repository::new(dir);
        println!("\n  {}", style.title(label));
        io::stdout().write_all(&git.read(&["--no-pager", "status", "--short", "--branch"])?)?;
        println!("  Local branches and their upstreams");
        io::stdout().write_all(&git.read(&["--no-pager", "branch", "-vv", "--no-color"])?)?;
        println!("  Commits absent from known remote branches (latest 20)");
        let commits = git.read(&[
            "--no-pager",
            "log",
            "--oneline",
            "-20",
            "HEAD",
            "--branches",
            "--not",
            "--remotes",
        ])?;
        let commits = String::from_utf8_lossy(&commits);
        println!(
            "    {}",
            if commits.is_empty() {
                "None"
            } else {
                commits.trim_end_matches('\n')
            }
        );
        print!("  Enter returns to projects; q exits. ");
        io::stdout().flush()?;
        answer.clear();
        let _timer = crate::timing::input();
        if io::stdin().read_line(&mut answer)? == 0 || answer.trim_end_matches('\n') == "q" {
            break;
        }
    }
    Ok(())
}

pub(crate) fn report(dir: &Path, config: &Config, style: &Style, mode: Mode) -> Result<()> {
    if matches!(mode, Mode::Short) {
        return archive::status_short(dir);
    }
    ComputerProfile::load(dir, config, style)?;
    let verbose = matches!(mode, Mode::Verbose | Mode::Browse);
    let browse_mode = matches!(mode, Mode::Browse);
    let git = Repository::new(dir);
    let changed = git.changed_files()?;
    let address = git.upstream_address()?;
    let upstream = address.is_some();
    let failed =
        address.and_then(|(name, url)| crate::check_state::Key::archive_failure(dir, &name, &url));
    let (ahead, behind) = if upstream {
        (
            git.commit_count("@{upstream}..HEAD")?,
            git.commit_count("HEAD..@{upstream}")?,
        )
    } else {
        (0, 0)
    };
    let paths = config::workspace_paths()?;
    let mut workspace_count = 0;
    let mut unreadable = Vec::new();
    let mut repo_count = 0;
    let mut rows = Vec::new();
    let mut project_work = Vec::new();
    let mut saved_warnings = Vec::new();
    let mut project_labels = Vec::new();
    let mut project_paths = Vec::new();
    for name in archive::workspaces(dir)? {
        let manifest = dir.join("workspaces").join(&name);
        let work = match config::Workspace::read(&manifest, &name, config, &paths) {
            Ok(work) => work,
            Err(error) => {
                unreadable.push(error.message);
                continue;
            }
        };
        let workspace = work.directory;
        if !workspace.is_dir() {
            continue;
        }
        workspace_count += 1;
        for repo in work.repos {
            let folder = &repo.folder;
            if !repo.checkout_present(&workspace) {
                continue;
            }
            repo_count += 1;
            if !verbose {
                continue;
            }
            let path = workspace.join(folder);
            let repo_git = Repository::new(&path);
            let label = format!("{name}/{folder}");
            let invalid = match crate::checkout::validate(&path, &repo.url) {
                Ok(None) => None,
                Ok(Some(crate::checkout::Problem::DifferentOrigin(_))) => Some("Wrong Git address"),
                Ok(Some(crate::checkout::Problem::MissingOrigin)) => Some("Missing Git address"),
                _ => Some("Checkout unavailable"),
            };
            let (history, context) = if invalid.is_none() {
                crate::check_state::Target {
                    archive: dir,
                    name: &label,
                    path: &path,
                    url: &repo.url,
                }
                .saved()
            } else {
                Default::default()
            };
            if let Some(reason) = history.failure() {
                saved_warnings.push(format!("{label} · {reason} · {}", history.summary()));
            }
            if let Some(context) = context {
                saved_warnings.push(format!(
                    "{label} · {} · checked {}",
                    context.label(),
                    age(context.checked)
                ));
            }
            let details = repo_details(&repo_git)?;
            let counts =
                repo_git.probe(&["rev-list", "--left-right", "--count", "HEAD...@{upstream}"])?;
            let (remote, aligned) = if let Some(reason) = invalid {
                (reason.to_owned(), false)
            } else if let Some(counts) = counts {
                let counts = String::from_utf8_lossy(&counts);
                let mut numbers = counts.split_whitespace();
                match (numbers.next(), numbers.next()) {
                    (Some("0"), Some("0")) if history.failed() => {
                        ("Last check failed".to_owned(), false)
                    }
                    (Some("0"), Some("0")) => ("Aligned".to_owned(), details.is_empty()),
                    (Some(ahead), Some(behind)) => {
                        (format!("{ahead} to send / {behind} to receive"), false)
                    }
                    _ => ("No tracked upstream".to_owned(), false),
                }
            } else {
                ("No tracked upstream".to_owned(), false)
            };
            let local = if details.is_empty() {
                "Clean working copy"
            } else {
                "Local work (see below)"
            };
            project_work.extend(
                details
                    .into_iter()
                    .map(|detail| format!("{label}  {}", detail.message)),
            );
            if browse_mode {
                project_labels.push(label.clone());
                project_paths.push(path);
            }
            rows.push(Row {
                name: label,
                local: local.into(),
                remote,
                aligned,
            });
        }
    }
    let mut inventory = format!(
        "{} · {} on this computer",
        plural(workspace_count, "workspace"),
        plural(repo_count, "repo")
    );
    if let Some(age) = last_fetch(&git)? {
        inventory.push_str(&format!(" · last fetch {age}"));
    }
    if verbose {
        let max_width = config.get("width").parse::<usize>().unwrap_or(100);
        let width = if io::stdout().is_terminal() {
            rustix::termios::tcgetwinsize(io::stdout())
                .map_or(80, |size| usize::from(size.ws_col).saturating_sub(1))
        } else {
            80
        }
        .min(max_width);
        println!(
            "\n  {}  {}\n  {}\n",
            style.brand(),
            style.title("End of session"),
            style.dim(&format!("{inventory} · last known references"))
        );
        if width >= 68 {
            println!("  {:23} {:23}        REMOTE", "PROJECT", "THIS COMPUTER");
        } else {
            println!("  THIS COMPUTER -> REMOTE");
        }
        let (remote, aligned) = if !upstream {
            ("No tracked upstream".into(), false)
        } else if failed.is_some() && ahead == 0 && behind == 0 {
            ("Refresh failed".into(), false)
        } else if ahead == 0 && behind == 0 {
            ("Aligned".into(), true)
        } else {
            (format!("{ahead} to send / {behind} to receive"), false)
        };
        Row {
            name: "Notes and rules".into(),
            local: plural(changed, "changed file"),
            remote,
            aligned,
        }
        .print(width, style);
        for row in rows {
            row.print(width, style);
        }
        println!();
        if !upstream {
            println!("  Your archive has no tracked remote branch.");
        } else if changed > 0 || ahead > 0 {
            println!(
                "  Before switching computers: {} to save, {} to send.",
                plural(changed, "file"),
                plural(ahead, "commit")
            );
        } else {
            println!("  Your saved notes are on the last known remote branch.");
        }
        if !project_work.is_empty() {
            println!("  The project work listed below is still local.");
        }
    } else {
        let mut line = Vec::new();
        if changed == 0 && ahead == 0 {
            line.push(if failed.is_some() {
                "remote unverified".to_owned()
            } else if upstream {
                format!("{} all saved and sent", style.ok(style.ok_icon()))
            } else {
                "local archive only".to_owned()
            });
        }
        if changed > 0 {
            line.push(format!(
                "{} to save",
                style.warn(&format!("{}{changed}", style.present()))
            ));
        }
        if ahead > 0 {
            line.push(format!(
                "{} to send",
                style.warn(&format!("{}{ahead}", style.ahead()))
            ));
        }
        if behind > 0 {
            line.push(format!(
                "{} to receive",
                style.cyan(&format!("{}{behind}", style.behind()))
            ));
        }
        println!(
            "{}  {}  {} · {inventory}",
            style.brand(),
            style.title("Archive"),
            line.join(" ")
        );
        if !upstream {
            println!("  No upstream configured for this archive.");
        }
    }
    if let Some(time) = failed {
        println!(
            "  {} Archive refresh failed · {}",
            style.warning(),
            age(time)
        );
    }
    for message in saved_warnings.iter().chain(&unreadable) {
        println!("  {} {message}", style.warning());
    }
    if !project_work.is_empty() {
        println!("  Project code · local work (last known Git references)");
        for detail in project_work {
            println!("    {detail}");
        }
    }
    if changed > 0 {
        println!("  {} {}", style.dim("save:"), save_hint(dir, &git, style)?);
    }
    if ahead > 0 && changed == 0 {
        println!(
            "  {} {}",
            style.dim("send:"),
            style.command(&format!("git -C {} push", shell_path(dir)))
        );
    }
    if behind > 0 {
        println!("  {} {}", style.dim("receive:"), style.command("eng sync"));
    }
    if browse_mode {
        browse(&project_labels, &project_paths, style)?;
    }
    if unreadable.is_empty() {
        Ok(())
    } else {
        Err(Error::fail(""))
    }
}

/// The archive and every checkout on this computer, from local references.
pub(crate) fn json(dir: &Path, config: &Config, style: &Style) -> Result<()> {
    let profile = ComputerProfile::load(dir, config, style)?;
    let overview = crate::archive_overview::Overview::load(dir, profile.agents.claude_memory)?;
    let paths = config::workspace_paths()?;
    let mut repositories = Vec::new();
    let mut unreadable = Vec::new();
    for name in archive::workspaces(dir)? {
        let notes = dir.join("workspaces").join(&name);
        let work = match config::Workspace::read(&notes, &name, config, &paths) {
            Ok(work) => work,
            Err(error) => {
                unreadable.push(error.message);
                continue;
            }
        };
        for repo in work
            .repos
            .iter()
            .filter(|repo| repo.checkout_present(&work.directory))
        {
            let counts = crate::checkout::counts(&work.directory.join(&repo.folder));
            repositories.push(serde_json::json!({
                "workspace": name,
                "repo": repo.folder,
                "branch": counts.as_ref().map(|counts| &counts.branch),
                "changed": counts.as_ref().map(|counts| counts.changed),
                "to_send": counts.as_ref().map(|counts| counts.ahead),
                "to_receive": counts.as_ref().map(|counts| counts.behind),
            }));
        }
    }
    let to_save = overview
        .local
        .iter()
        .map(|(area, files)| (area.clone(), files.len().into()))
        .collect::<serde_json::Map<_, _>>();
    let branch = overview.branch.as_ref();
    crate::output::report(
        "status",
        serde_json::json!({
            "archive": {
                "directory": dir,
                "to_save": to_save,
                "to_send": branch.map(|branch| branch.ahead),
                "to_receive": branch.map(|branch| branch.behind),
                "refreshed": overview.fetched,
            },
            "repositories": repositories,
        }),
        if unreadable.is_empty() {
            Ok(())
        } else {
            Err(Error::fail(unreadable.join("\n")))
        },
    )
}
