use crate::{
    Error, Result, archive,
    config::{Config, short},
    picker::{self, InspectEntry, InspectView},
    storage::{self, Snapshot},
    style::Style,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn destination(dir: &Path, repo: Option<&str>) -> Result<PathBuf> {
    let Some(repo) = repo else {
        return Ok(dir.join("docs/notes.md"));
    };
    let invalid = || Error::usage("note", format!("Unknown or invalid repository: {repo}"));
    if repo.contains('/')
        || repo.starts_with('-')
        || matches!(repo, "." | "..")
        || repo.chars().any(|c| c.is_ascii_control())
        || crate::workspace_edit::RESERVED_REPO_FOLDERS.contains(&repo)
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

pub(crate) fn record(
    archive: &Path,
    workspace: &str,
    repo: Option<&str>,
    text: &str,
    config: &Config,
    style: &Style,
) -> Result<String> {
    let _guard = archive::lock(archive)?;
    crate::profile::ComputerProfile::load(archive, config, style)?;
    crate::review::validate_workspace(archive, "note", workspace)?;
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
    Ok(shown)
}

pub(crate) fn app(explicit: Option<&str>, config: &Config, style: &Style) -> Result<()> {
    let dir = archive::select(explicit)?;
    crate::workspace_picker::navigate(&dir, config, style, "Add note", false, |selection| {
        let crate::workspace_picker::Selection::Target(workspace, repo) = selection else {
            unreachable!()
        };
        compose(&dir, workspace, repo.as_deref(), config, style)
    })
}

fn compose(
    dir: &Path,
    workspace: &str,
    repo: Option<&str>,
    config: &Config,
    style: &Style,
) -> Result<()> {
    let file = destination(&dir.join("workspaces").join(workspace), repo)?;
    let target = short(&file);
    let mut draft = String::new();
    loop {
        let Some(text) = picker::edit("Add note", &target, &draft, style)? else {
            return Ok(());
        };
        draft = text;
        if picker::select_overview(
            "Confirm note",
            &target,
            &draft,
            &["Cancel".into(), "Save note locally".into()],
            &mut picker::SelectionState::default(),
            style,
        )? == Some(1)
        {
            break;
        }
    }
    let shown = record(dir, workspace, repo, &draft, config, style)?;
    picker::read_report(
        InspectView {
            title: "Add note",
            scope: &shown,
            overview: "Saved in the local archive",
            entries: &[],
        },
        &InspectEntry {
            title: "Note saved".into(),
            label: "Note saved".into(),
            tone: Style::ok,
            attention: false,
            lines: vec![(
                Style::text,
                format!("To send it later: eng save {workspace}"),
            )],
            children: Vec::new(),
        },
        style,
    )?;
    Ok(())
}
