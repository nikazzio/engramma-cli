use crate::{
    Error, Result, archive,
    config::{Config, short},
    destination,
    storage::Snapshot,
    style::Style,
};
use std::{fs, path::Path};

pub(crate) const RESERVED_REPO_FOLDERS: &[&str] = &[".claude", "docs", "AGENTS.md", "mise.toml"];

fn forbidden_separator(value: &str) -> bool {
    value.contains('#') || value.contains(char::is_whitespace)
}

fn failure(style: &Style, message: impl std::fmt::Display) -> Error {
    Error::fail(format!(" {} {message}", style.error("✗")))
}

pub(crate) fn create(archive: &Path, args: &[&str], config: &Config, style: &Style) -> Result<()> {
    let (name, location) = match args {
        [name] => (*name, ""),
        [name, location] => (*name, *location),
        _ => {
            return Err(Error::usage(
                "new",
                "Invalid number of arguments for eng new",
            ));
        }
    };
    if !archive::valid_workspace(name) {
        return Err(Error::usage(
            "new",
            "eng new needs a workspace name (lowercase letters, digits, - . _)",
        ));
    }
    if crate::cli::commands::lookup(name).is_some()
        || matches!(name, "help" | "global" | "tools" | "all")
    {
        return Err(Error::usage(
            "new",
            format!("'{name}' is a name reserved for eng commands: choose another"),
        ));
    }
    if !location.is_empty() {
        let configured_root = config.workspaces_root();
        let root = destination::resolve(&configured_root)?;
        let target = destination::resolve(&root.join(location))?;
        if Path::new(location).is_absolute()
            || forbidden_separator(location)
            || location.split('/').any(|part| part == "..")
            || target == root
            || !target.starts_with(&root)
        {
            return Err(Error::usage(
                "new",
                format!(
                    "The directory must be relative to {}, without spaces, # or ..",
                    short(&configured_root)
                ),
            ));
        }
    }
    let workspaces = archive.join("workspaces");
    let dir = workspaces.join(name);
    if dir.symlink_metadata().is_ok() {
        return Err(failure(style, format!("workspace {name} already exists")));
    }
    let staging = tempfile::Builder::new()
        .prefix(".new-")
        .tempdir_in(&workspaces)
        .map_err(|_| failure(style, format!("cannot prepare {name}")))?;
    if !location.is_empty() {
        fs::write(staging.path().join("location.txt"), format!("{location}\n"))
            .map_err(|_| failure(style, "writing the directory failed"))?;
    }
    fs::write(
        staging.path().join("repos.txt"),
        "# <directory> <git url> [main branch]\n",
    )
    .map_err(|_| failure(style, "writing the repo list failed"))?;
    let description = format!(
        "# {name}\n\n<what the workspace contains, in one line>\n\n## Repo\n\n| Repo | What | Main branch |\n|---|---|---|\n\nDirectory: `{}` under the workspaces root (`eng config`).\n",
        if location.is_empty() { name } else { location },
    );
    fs::write(staging.path().join("README.md"), description)
        .map_err(|_| failure(style, "writing the workspace description failed"))?;
    let published = std::process::Command::new("mv")
        .args(["-Tn", "--"])
        .arg(staging.path())
        .arg(&dir)
        .status()
        .is_ok_and(|status| status.success())
        && !staging.path().exists();
    if !published {
        return Err(failure(style, format!("creating workspace {name} failed")));
    }
    println!(
        " {} workspace {} created in {}",
        style.ok(style.ok_icon()),
        style.repo(name),
        style.file(&short(&dir))
    );
    println!(
        "   {} {}{}{}",
        style.dim("then:"),
        style.command(&format!("eng add {name} <git url>")),
        style.dim(", the description in the README, and "),
        style.command(&format!("eng sync {name}"))
    );
    Ok(())
}

pub(crate) fn add(archive: &Path, args: &[&str], style: &Style) -> Result<()> {
    let (name, url, branch) = match args {
        [name, url] => (*name, *url, ""),
        [name, url, branch] => (*name, *url, *branch),
        _ => {
            return Err(Error::usage(
                "add",
                "Invalid number of arguments for eng add",
            ));
        }
    };
    if name.is_empty() || url.is_empty() {
        return Err(Error::usage(
            "add",
            "Usage: eng add <workspace> <git url> [main branch]",
        ));
    }
    if !archive::valid_workspace(name) {
        return Err(Error::usage(
            "add",
            format!("Invalid workspace name: '{name}'"),
        ));
    }
    let workspaces = archive.join("workspaces");
    let dir = workspaces.join(name);
    if !dir.is_dir() {
        let names = archive::workspaces(archive)?;
        let available = if names.is_empty() {
            "none".into()
        } else {
            names.join(" ")
        };
        return Err(Error::usage(
            "add",
            format!("Unknown workspace: '{name}' (available: {available})"),
        ));
    }
    let folder = url
        .strip_suffix(".git")
        .unwrap_or(url)
        .rsplit(['/', ':'])
        .next()
        .unwrap_or_default();
    if matches!(folder, "" | "." | ".." | ".git" | "_workspace")
        || folder.starts_with('-')
        || forbidden_separator(url)
    {
        return Err(Error::usage("add", "Invalid URL or repo directory name"));
    }
    if branch.starts_with('-') || forbidden_separator(branch) {
        return Err(Error::usage("add", "Invalid branch name"));
    }
    if RESERVED_REPO_FOLDERS.contains(&folder) {
        return Err(Error::usage(
            "add",
            format!("'{folder}' is a directory reserved for the workspace"),
        ));
    }
    let inside = dir
        .canonicalize()
        .is_ok_and(|real| real != workspaces && real.starts_with(&workspaces));
    if !inside {
        return Err(failure(
            style,
            "the workspace directory must be inside the archive",
        ));
    }
    let file = dir.join("repos.txt");
    match file.symlink_metadata() {
        Ok(metadata) if !metadata.is_file() => {
            return Err(failure(style, "the repo list must be a regular file"));
        }
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    let snapshot =
        Snapshot::read(&file).map_err(|_| failure(style, "copying the repo list failed"))?;
    let original = snapshot.bytes().unwrap_or_default();
    if original.split(|&byte| byte == b'\n').any(|line| {
        line.split(|byte| matches!(byte, b' ' | b'\t'))
            .find(|word| !word.is_empty())
            == Some(folder.as_bytes())
    }) {
        return Err(failure(
            style,
            format!("{folder} is already in {}", style.file(&short(&file))),
        ));
    }
    let mut contents = original.to_vec();
    if !contents.is_empty() && !contents.ends_with(b"\n") {
        contents.push(b'\n');
    }
    contents.extend_from_slice(format!("{folder} {url}").as_bytes());
    if !branch.is_empty() {
        contents.push(b' ');
        contents.extend_from_slice(branch.as_bytes());
    }
    contents.push(b'\n');
    snapshot
        .publish(&contents)
        .map_err(|_| failure(style, "writing the repo list failed"))?;
    println!(
        " {} {} added to {}",
        style.ok(style.ok_icon()),
        style.text(folder),
        style.file(&short(&file))
    );
    println!(
        "   {} {} {}",
        style.dim("then:"),
        style.command(&format!("eng sync {name}")),
        style.dim("clones it; also add it to the table in the workspace README")
    );
    Ok(())
}
