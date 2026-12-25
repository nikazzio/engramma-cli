use crate::{
    Error, Result, archive,
    picker::{self, Finding, Pane, findings::Report},
    style::Style,
};
use serde_json::json;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const SYNTAX: &str = "Usage: eng search <query> [--workspace <ws>] [--scope all|instructions|notes|memory] [--limit <n>] [--json]";
const SCOPES: [&str; 4] = ["all", "instructions", "notes", "memory"];

pub(crate) fn app(explicit: Option<&str>, style: &Style) -> Result<()> {
    let dir = archive::select(explicit)?;
    let names = archive::workspaces(&dir)?;
    let workspaces = std::iter::once("Entire archive".to_owned())
        .chain(names.iter().map(|name| format!("Workspace · {name}")))
        .collect::<Vec<_>>();
    let mut location = picker::SelectionState::default();
    while let Some(index) = picker::select_saved(
        "Search › Choose where to look",
        &workspaces,
        &mut location,
        style,
    )? {
        let workspace = index.checked_sub(1).map(|index| names[index].as_str());
        let labels = ["All context", "Instructions", "Notes", "Memory"].map(str::to_owned);
        let mut category = picker::SelectionState::default();
        while let Some(index) = picker::select_overview(
            "Search › Choose what to look for",
            &workspaces[index],
            "Choose a source for the search",
            &labels,
            &mut category,
            style,
        )? {
            search_terms(&dir, workspace, index, &labels[index], style)?;
        }
    }
    Ok(())
}

fn search_terms(
    dir: &Path,
    workspace: Option<&str>,
    index: usize,
    source: &str,
    style: &Style,
) -> Result<()> {
    let scope = workspace.unwrap_or("Entire archive");
    let prompt = format!("Search terms · {scope} · {source}");
    while let Some(query) = picker::input("Search", &prompt, style)? {
        let (matches, truncated) = search(dir, &query, workspace, SCOPES[index], 30)?;
        let findings = matches
            .into_iter()
            .map(|item| {
                let location = format!("{}:{}", item.path, item.line);
                Finding {
                    group: format!("{} · {}", item.workspace, item.scope),
                    mark: (Style::command, style.suggestion().into()),
                    label: format!("{} · {}", location, item.snippet),
                    attention: false,
                    panes: vec![Pane {
                        title: location,
                        lines: vec![(Style::text, item.snippet)],
                    }],
                    buttons: Vec::new(),
                    choices: Vec::new(),
                }
            })
            .collect::<Vec<Finding<()>>>();
        let count = if truncated {
            "First 30 matches · Narrow the search for more specific results".into()
        } else if findings.is_empty() {
            "No matches found".into()
        } else {
            format!("{} matches", findings.len())
        };
        let report = Report {
            title: "Search results",
            summary: (Style::text, format!("{count} · {query} · {scope}")),
            findings,
            decision: Vec::new(),
            choosing: false,
        };
        picker::findings::open(&report, &mut 0, style)?;
    }
    Ok(())
}

pub(crate) fn run(explicit: Option<&str>, words: &[&str], as_json: bool) -> Result<()> {
    let bad = |message| Error::usage("search", message);
    let mut args = words.iter().copied();
    let mut query = Vec::new();
    let mut workspace = None;
    let mut scope = "all";
    let mut limit = "30";
    while let Some(word) = args.next() {
        match word {
            "--" => {
                query.extend(args);
                break;
            }
            "--workspace" => {
                workspace = Some(
                    args.next()
                        .filter(|value| !value.is_empty() && !value.starts_with('-'))
                        .ok_or_else(|| bad("Missing workspace after --workspace"))?,
                );
            }
            "--scope" => {
                scope = args
                    .next()
                    .filter(|value| SCOPES.contains(value))
                    .ok_or_else(|| bad("--scope needs all, instructions, notes or memory"))?;
            }
            "--limit" => {
                limit = args
                    .next()
                    .filter(|value| {
                        !value.is_empty()
                            && !value.starts_with('0')
                            && value.bytes().all(|byte| byte.is_ascii_digit())
                    })
                    .ok_or_else(|| bad("Missing number after --limit"))?;
            }
            flag if flag.starts_with('-') => {
                return Err(Error::usage("search", format!("Unknown option: {flag}")));
            }
            _ => query.push(word),
        }
    }
    if query.is_empty() {
        return Err(bad(SYNTAX));
    }
    let dir = archive::select(explicit)?;
    let limit_value = limit.parse::<usize>().unwrap_or(100).min(100);
    let query = query.join(" ");
    let (matches, truncated) = search(&dir, &query, workspace, scope, limit_value)?;
    if as_json {
        let matches = matches
            .into_iter()
            .map(|item| {
                json!({
                    "workspace": item.workspace, "scope": item.scope, "path": item.path,
                    "line": item.line, "snippet": item.snippet,
                })
            })
            .collect::<Vec<_>>();
        println!(
            "{}",
            json!({
                "format": "engramma.search", "version": 1, "query": query,
                "truncated": truncated, "matches": matches,
            })
        );
    } else if matches.is_empty() {
        println!("No matches found.");
    } else {
        for item in matches {
            println!(
                "{} [{}] {}:{}  {}",
                item.workspace, item.scope, item.path, item.line, item.snippet
            );
        }
        if truncated {
            println!("... truncated at {limit} matches (use --limit or --workspace to narrow)");
        }
    }
    Ok(())
}

struct Match {
    workspace: String,
    scope: &'static str,
    path: String,
    line: usize,
    snippet: String,
}

fn workspace_name(name: &str) -> bool {
    archive::valid_workspace(name) && !matches!(name, "all" | "global")
}

fn allowed(path: &Path) -> bool {
    let Some(path) = path.to_str() else {
        return false;
    };
    if matches!(path, "global/AGENTS.md" | "global/claude/CLAUDE.md") {
        return true;
    }
    let Some((workspace, relative)) = path
        .strip_prefix("workspaces/")
        .and_then(|path| path.split_once('/'))
    else {
        return false;
    };
    workspace_name(workspace)
        && (matches!(relative, "AGENTS.md" | "README.md" | ".claude/CLAUDE.md")
            || matches!(
                relative.split_once('/'),
                Some(("docs" | "repo-notes" | "memory", _))
            ))
}

fn read(root: &fs::File, relative: &Path) -> Option<Vec<u8>> {
    use rustix::fs::{Mode, OFlags, openat};
    use std::os::fd::AsFd;
    let mut parent = None;
    for component in relative.parent()?.components() {
        let directory = parent.as_ref().map_or_else(|| root.as_fd(), AsFd::as_fd);
        parent = Some(
            openat(
                directory,
                component.as_os_str(),
                OFlags::RDONLY | OFlags::CLOEXEC | OFlags::DIRECTORY | OFlags::NOFOLLOW,
                Mode::empty(),
            )
            .ok()?,
        );
    }
    let directory = parent.as_ref().map_or_else(|| root.as_fd(), AsFd::as_fd);
    let descriptor = openat(
        directory,
        relative.file_name()?,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOFOLLOW,
        Mode::empty(),
    )
    .ok()?;
    let mut file = fs::File::from(descriptor);
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut raw = Vec::new();
    file.read_to_end(&mut raw).ok()?;
    (!raw.iter().take(4096).any(|&byte| byte == 0)).then_some(raw)
}

fn tree(directory: &Path, paths: &mut Vec<PathBuf>) {
    if directory.is_symlink() {
        return;
    }
    for path in crate::workspace_checks::files(directory) {
        if path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            tree(&path, paths);
        } else if path.is_file() {
            paths.push(path);
        }
    }
}

fn search(
    root: &Path,
    query: &str,
    workspace: Option<&str>,
    scope: &str,
    limit: usize,
) -> Result<(Vec<Match>, bool)> {
    if query.trim().is_empty() {
        return Err(Error::fail("Search query must not be empty"));
    }
    let needle = caseless::default_case_fold_str(query);
    let workspaces = root.join("workspaces");
    let workspaces = if let Some(name) = workspace {
        if !workspace_name(name) {
            return Err(Error::fail(format!("Invalid workspace name: {name}")));
        }
        let directory = workspaces.join(name);
        if !directory.is_dir() {
            return Err(Error::fail(format!("Unknown workspace: {name}")));
        }
        vec![directory]
    } else {
        let mut directories = crate::workspace_checks::files(&workspaces);
        directories.retain(|entry| {
            entry.is_dir()
                && !entry.is_symlink()
                && entry
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(workspace_name)
        });
        directories.sort();
        directories
    };
    let root_dir = fs::File::open(root)?;
    let mut matches = Vec::new();
    let mut collect = |workspace: &str, scope, paths: Vec<PathBuf>| {
        for path in paths {
            let Ok(real) = path.canonicalize() else {
                continue;
            };
            let Ok(relative) = real.strip_prefix(root) else {
                continue;
            };
            if !allowed(relative) {
                continue;
            }
            let Some(raw) = read(&root_dir, relative) else {
                continue;
            };
            let text = String::from_utf8_lossy(&raw);
            let normalized = if text.contains("\r\n") {
                std::borrow::Cow::Owned(text.replace("\r\n", "\n"))
            } else {
                text
            };
            let lines = normalized.split_terminator([
                '\n', '\r', '\u{b}', '\u{c}', '\u{1c}', '\u{1d}', '\u{1e}', '\u{85}', '\u{2028}',
                '\u{2029}',
            ]);
            for (index, line) in lines.enumerate() {
                if !caseless::default_case_fold_str(line).contains(&needle) {
                    continue;
                }
                if matches.len() == limit {
                    return true;
                }
                let snippet = line.trim();
                let snippet = if snippet.chars().count() > 240 {
                    format!("{}…", snippet.chars().take(239).collect::<String>())
                } else {
                    snippet.to_owned()
                };
                matches.push(Match {
                    workspace: workspace.to_owned(),
                    scope,
                    path: relative.display().to_string(),
                    line: index + 1,
                    snippet,
                });
            }
        }
        false
    };
    if workspace.is_none()
        && matches!(scope, "all" | "instructions")
        && collect(
            "global",
            "instructions",
            ["global/AGENTS.md", "global/claude/CLAUDE.md"]
                .map(|name| root.join(name))
                .to_vec(),
        )
    {
        return Ok((matches, true));
    }
    for directory in workspaces {
        let workspace = directory
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if matches!(scope, "all" | "instructions")
            && collect(
                workspace,
                "instructions",
                ["AGENTS.md", ".claude/CLAUDE.md", "README.md"]
                    .map(|name| directory.join(name))
                    .to_vec(),
            )
        {
            return Ok((matches, true));
        }
        for (file_scope, subdirectory) in [
            ("notes", "docs"),
            ("notes", "repo-notes"),
            ("memory", "memory"),
        ] {
            if scope == "all" || scope == file_scope {
                let mut paths = Vec::new();
                tree(&directory.join(subdirectory), &mut paths);
                paths.sort();
                if collect(workspace, file_scope, paths) {
                    return Ok((matches, true));
                }
            }
        }
    }
    Ok((matches, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn search_filters_and_folds_unicode_across_scopes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for (path, text) in [
            ("global/AGENTS.md", "Release process"),
            ("workspaces/app/docs/api.md", "Intro\r\nRelease\r\nStraße"),
            ("workspaces/app/memory/api/MEMORY.md", "Release reminder"),
            ("workspaces/lib/AGENTS.md", "Release notes"),
        ] {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let (matches, truncated) = search(root, "release", None, "all", 4).unwrap();
        assert_eq!(matches.len(), 4);
        assert!(!truncated);
        let (matches, truncated) = search(root, "release", Some("app"), "all", 1).unwrap();
        assert!(truncated);
        assert_eq!(matches[0].scope, "notes");
        let (matches, truncated) = search(root, "release", Some("app"), "memory", 10).unwrap();
        assert!(!truncated);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].path, "workspaces/app/memory/api/MEMORY.md");
        let (matches, _) = search(root, "STRASSE", Some("app"), "notes", 1).unwrap();
        assert_eq!(matches[0].line, 3);
    }

    #[test]
    fn search_cannot_read_excluded_or_external_link_targets() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let outside = tempfile::NamedTempFile::new().unwrap();
        fs::write(outside.path(), "Hidden outside").unwrap();
        let workspace = root.join("workspaces/app");
        let private = root.join("global/claude");
        fs::create_dir_all(workspace.join("docs")).unwrap();
        fs::create_dir_all(&private).unwrap();
        let settings = private.join("settings.json");
        fs::write(&settings, "Hidden inside").unwrap();
        symlink(settings, workspace.join("AGENTS.md")).unwrap();
        symlink(outside.path(), workspace.join("README.md")).unwrap();
        fs::write(workspace.join("docs/binary"), b"Hidden\0").unwrap();
        assert!(
            search(root, "Hidden", None, "all", 100)
                .unwrap()
                .0
                .is_empty()
        );
    }
}
