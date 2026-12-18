use crate::{
    Error, Result, archive_config,
    config::{self, Config, short, variable},
    storage,
    style::Style,
};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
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

fn git(dir: &Path, args: &[&str]) -> Result<Option<String>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()?;
    Ok(output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_owned()
    }))
}

pub(crate) fn select(explicit: Option<&str>) -> Result<PathBuf> {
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
    if !legacy
        && git(&dir, &["rev-parse", "--show-toplevel"])?
            .as_deref()
            .map(Path::new)
            != Some(dir.as_path())
    {
        return Err(Error::fail(format!(
            "Invalid archive: {} (it must be the root of a Git repository)",
            dir.display()
        )));
    }
    Ok(dir)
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
    let Some(status) = git(dir, &["status", "--porcelain", "--untracked-files=all"])? else {
        return Ok(());
    };
    let count = status.lines().count();
    let ahead = git(dir, &["rev-list", "--count", "@{upstream}..HEAD"])?;
    let mut badge = String::new();
    if count > 0 {
        badge.push_str(&format!(" ●{count}"));
    }
    if let Some(n) = ahead.filter(|n| n != "0") {
        badge.push_str(&format!(" ↑{n}"));
    }
    if !badge.is_empty() {
        println!("engramma{badge}");
    }
    Ok(())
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
    if requested.contains(&"global") {
        return Err(Error::usage(
            "list",
            if requested.len() == 1 {
                "eng list does not accept global"
            } else {
                "global must be used alone: eng list global"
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
            let repos=ws.repos.iter().map(|r|json!({"directory":r.folder,"url":r.url,"branch":r.branch,"cloned":r.cloned})).collect::<Vec<_>>();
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
            let mark = if r.cloned {
                style.ok("●")
            } else {
                style.dim("○")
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
            style.ok("●"),
            style.dim("cloned on this computer   "),
            style.dim("○ not cloned yet · auto = develop if it exists, otherwise main")
        );
    }
    Ok(())
}
