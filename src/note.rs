use crate::{
    Error, Result,
    config::short,
    storage::{self, Snapshot},
    style::Style,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

const RESERVED_REPO_FOLDERS: &[&str] = &[".claude", "docs", "AGENTS.md", "mise.toml"];

fn destination(dir: &Path, repo: Option<&str>) -> Result<PathBuf> {
    let Some(repo) = repo else {
        return Ok(dir.join("docs/notes.md"));
    };
    let invalid = || Error::usage("note", format!("Unknown or invalid repository: {repo}"));
    if repo.contains('/')
        || repo.starts_with('-')
        || matches!(repo, "." | "..")
        || repo.chars().any(|c| c.is_ascii_control())
        || RESERVED_REPO_FOLDERS.contains(&repo)
    {
        return Err(invalid());
    }
    let entries = storage::read_optional(&dir.join("repos.txt"))?;
    let known = entries.lines().any(|line| {
        let line = line.split_once('#').map_or(line, |(entry, _)| entry);
        let mut words = line.split_whitespace();
        words.next() == Some(repo) && words.next().is_some()
    });
    if !known {
        return Err(invalid());
    }
    Ok(dir.join("repo-notes").join(format!("{repo}.md")))
}

fn safe_destination(root: &Path, file: &Path) -> bool {
    let Ok(relative) = file.strip_prefix(root) else {
        return false;
    };
    let mut path = root.to_path_buf();
    let mut components = relative.components().peekable();
    while let Some(component) = components.next() {
        path.push(component);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if components.peek().is_some() && metadata.is_dir() => {}
            Ok(metadata) if components.peek().is_none() && metadata.is_file() => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            _ => return false,
        }
    }
    true
}

pub(crate) fn append(
    archive: &Path,
    workspace: &str,
    repo: Option<&str>,
    text: &str,
    style: &Style,
) -> Result<()> {
    if text.trim().is_empty() {
        return Err(Error::usage("note", "A note needs text"));
    }
    let dir = archive.join("workspaces").join(workspace);
    let file = destination(&dir, repo)?;
    if !safe_destination(archive, &file) {
        return Err(Error::fail(format!(
            " {} Unsafe note destination: {}",
            style.error("✗"),
            file.display()
        )));
    }
    let append = || -> std::io::Result<()> {
        let original = Snapshot::read(&file)?;
        let mut bytes = original.bytes().unwrap_or_default().to_vec();
        bytes.extend_from_slice(b"\n");
        bytes.extend_from_slice(text.as_bytes());
        bytes.extend_from_slice(b"\n");
        if !safe_destination(archive, &file) {
            return Err(std::io::Error::other(
                "note destination changed during update",
            ));
        }
        original.publish(&bytes)
    };
    let shown = short(&file);
    append().map_err(|_| {
        Error::fail(format!(
            " {} Cannot append note to {shown}. Check for local edits or write errors.",
            style.error("✗")
        ))
    })?;
    println!(
        " {} Note added to {shown}. Send it with eng save {workspace}.",
        style.ok("✓")
    );
    Ok(())
}
