use crate::{
    Error, Result, archive_config,
    config::{self, Config, short, variable},
    git::Repository,
    storage,
    style::Style,
};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(crate) fn lock(dir: &Path) -> Result<fs::File> {
    fs::File::open(dir)
        .and_then(|file| storage::lock(file, 5))
        .map_err(|_| {
            Error::fail(format!(
                "Archive busy or inaccessible: {}. Try again shortly.",
                dir.display()
            ))
        })
}
pub(crate) fn valid_workspace(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().enumerate().all(|(index, byte)| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || (index > 0 && b"._-".contains(&byte))
        })
}

pub(crate) fn select(explicit: Option<&str>) -> Result<PathBuf> {
    let dir = locate(explicit)?;
    current_layout(&dir)?;
    Ok(dir)
}

/// Without this stop the shared settings would look absent, and everything in place.
pub(crate) fn current_layout(dir: &Path) -> Result<()> {
    if !dir.join("global").is_dir() || dir.join("shared").is_dir() {
        return crate::archive_format::check(dir);
    }
    let path = crate::style::shell_path(dir);
    Err(Error::fail(format!(
        "This archive keeps the shared settings in global/, this release in shared/. If another computer has already renamed the folder, run: eng receive. Otherwise run: git -C {path} mv global shared && git -C {path} commit -m 'Rename global to shared' && eng sync"
    )))
}

/// The archive in any layout, for the command that can bring the current one.
pub(crate) fn locate(explicit: Option<&str>) -> Result<PathBuf> {
    let mut selected = explicit
        .map(String::from)
        .or_else(|| variable("ENGRAMMA_DATA_DIR"));
    if selected.is_none() {
        selected = archive_config::saved()?;
    }
    let legacy = selected.is_none();
    let raw=selected.or_else(||variable("ENGRAMMA_DIR")).ok_or_else(||Error::fail("Archive not configured: eng init creates a new one, eng setup <address or directory> links an existing one"))?;
    let path = std::path::absolute(raw)?;
    let dir = match path.canonicalize() {
        Ok(dir) => dir,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => path,
        Err(e) => return Err(e.into()),
    };
    if !dir.join("workspaces").is_dir() {
        return Err(Error::fail(format!(
            "Invalid archive: {} (workspaces/ is missing)",
            dir.display()
        )));
    }
    if !legacy && Repository::new(&dir).root()?.as_deref() != Some(dir.as_path()) {
        return Err(Error::fail(format!(
            "Invalid archive: {} (it must be the root of a Git repository)",
            dir.display()
        )));
    }
    Ok(dir)
}

/// Files that every computer shares, outside the workspaces.
pub(crate) const SHARED_PATHS: [&str; 4] = [
    "shared",
    "skills",
    "skills-ignore.txt",
    crate::archive_format::FILE,
];

pub(crate) fn shared_path(path: &str) -> bool {
    SHARED_PATHS.iter().any(|shared| {
        path.strip_prefix(shared)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

/// The shared paths with something to save. Git refuses a path that matches no
/// file. A removed file still has its deletion to save.
pub(crate) fn shared_paths(dir: &Path) -> Result<Vec<String>> {
    let git = Repository::new(dir);
    let mut paths = Vec::new();
    for path in SHARED_PATHS {
        let known = git.probe(&[
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            path,
        ])?;
        if known.is_some_and(|files| !files.is_empty()) {
            paths.push(path.to_owned());
        }
    }
    Ok(paths)
}

pub(crate) fn workspaces(dir: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir.join("workspaces"))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with('.') && entry.path().is_dir() {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

pub(crate) fn status_short(dir: &Path) -> Result<()> {
    let git = Repository::new(dir);
    let count = git.changed_files()?;
    let ahead = if git.has_upstream()? {
        git.commit_count("@{upstream}..HEAD")?
    } else {
        0
    };
    let mut badge = String::new();
    if count > 0 {
        badge.push_str(&format!(" ●{count}"));
    }
    if ahead > 0 {
        badge.push_str(&format!(" ↑{ahead}"));
    }
    if !badge.is_empty() {
        println!("engramma{badge}");
    }
    Ok(())
}

pub(crate) fn unknown_workspace(dir: &Path, name: &str, shared: bool) -> Result<String> {
    let names = workspaces(dir)?;
    let names = if names.is_empty() {
        "none".into()
    } else {
        names.join(" ")
    };
    let shared = if shared { ", or shared" } else { "" };
    Ok(format!(
        "Unknown workspace: '{name}' (available: {names}{shared})"
    ))
}

pub(crate) fn list(
    dir: &Path,
    requested: &[&str],
    config: &Config,
    style: &Style,
    json_output: bool,
) -> Result<()> {
    let names = workspaces(dir)?;
    let selected = if requested.is_empty() {
        names.iter().map(String::as_str).collect::<Vec<_>>()
    } else {
        requested.to_vec()
    };
    if requested.contains(&"shared") {
        return Err(Error::usage(
            "list",
            if requested.len() == 1 {
                "eng list does not accept shared"
            } else {
                "shared must be used alone: eng list shared"
            },
        ));
    }
    for &name in requested {
        if !valid_workspace(name) || !names.iter().any(|n| n == name) {
            let available = if names.is_empty() {
                "none".into()
            } else {
                names.join(" ")
            };
            return Err(Error::usage(
                "list",
                format!("Unknown workspace: '{name}' (available: {available})"),
            ));
        }
    }
    let paths = config::workspace_paths()?;
    let mut workspaces = Vec::new();
    for name in selected {
        let ws = config::Workspace::read(&dir.join("workspaces").join(name), name, config, &paths)?;
        let present = ws.directory.is_dir();
        if json_output {
            let repos = ws
                .repos
                .iter()
                .map(|r| {
                    json!({
                        "directory": r.folder,
                        "url": r.url,
                        "branch": r.branch,
                        "cloned": r.checkout_present(&ws.directory),
                    })
                })
                .collect::<Vec<_>>();
            workspaces.push(
                json!({"name":name,"directory":ws.directory,"present":present,"repos":repos}),
            );
            continue;
        }
        let path = short(&ws.directory);
        let location = if present {
            style.file(&path)
        } else {
            style.dim(&format!("{path} · not on this computer"))
        };
        println!("\n {}  {location}", style.repo(name));
        let width = ws
            .repos
            .iter()
            .map(|r| r.folder.chars().count())
            .max()
            .unwrap_or_default();
        for r in ws.repos {
            let mark = if r.checkout_present(&ws.directory) {
                style.ok(style.present())
            } else {
                style.dim(style.absent())
            };
            let url = r
                .url
                .split_once('@')
                .map_or(r.url.as_str(), |(_, tail)| tail);
            let url = url
                .split_once("://")
                .map_or(url, |(_, tail)| tail)
                .replacen(':', "/", 1);
            println!(
                "   {mark} {}  {} {}",
                style.text(&format!("{:<width$}", r.folder)),
                style.reference(&format!("{:<8}", r.branch.as_deref().unwrap_or("auto"))),
                style.dim(url.strip_suffix(".git").unwrap_or(&url))
            );
        }
    }
    if json_output {
        println!(
            "{:#}",
            json!({"format":"engramma.list","version":1,"workspaces":workspaces})
        );
    } else {
        println!(
            "\n   {} {}{}",
            style.ok(style.present()),
            style.dim("cloned on this computer   "),
            style.dim(&format!(
                "{} not cloned yet · auto = develop if it exists, otherwise main",
                style.absent()
            ))
        );
    }
    Ok(())
}
