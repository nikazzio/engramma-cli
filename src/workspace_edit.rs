use crate::{
    Error, Result, archive,
    config::{Config, short, workspace_paths},
    destination,
    storage::Snapshot,
    style::Style,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(crate) const RESERVED_REPO_FOLDERS: &[&str] = &[".claude", "docs", "AGENTS.md", "mise.toml"];

fn forbidden_separator(value: &str) -> bool {
    value.contains('#') || value.contains(char::is_whitespace)
}

/// A workspace that passed every check of `eng new`. Nothing is written yet.
pub(crate) struct NewWorkspace {
    name: String,
    location: String,
    workspaces: PathBuf,
    /// Its folder in the archive.
    pub(crate) notes: PathBuf,
    /// Where its code goes on this computer.
    pub(crate) directory: PathBuf,
}

impl NewWorkspace {
    /// An empty location keeps the name of the workspace as its directory.
    pub(crate) fn prepare(
        archive: &Path,
        name: &str,
        location: &str,
        config: &Config,
    ) -> Result<Self> {
        if !archive::valid_workspace(name) {
            return Err(Error::usage(
                "new",
                "eng new needs a workspace name (lowercase letters, digits, - . _)",
            ));
        }
        if crate::cli::commands::lookup(name).is_some()
            || matches!(name, "help" | "shared" | "tools" | "all")
        {
            return Err(Error::usage(
                "new",
                format!("'{name}' is a name reserved for eng commands: choose another"),
            ));
        }
        let configured_root = config.workspaces_root();
        if !location.is_empty() {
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
        let notes = workspaces.join(name);
        if notes.symlink_metadata().is_ok() {
            return Err(Error::fail(format!("workspace {name} already exists")));
        }
        let directory = workspace_paths()?.remove(name).unwrap_or_else(|| {
            configured_root.join(if location.is_empty() { name } else { location })
        });
        Ok(Self {
            name: name.into(),
            location: location.into(),
            workspaces,
            notes,
            directory,
        })
    }

    /// The caller holds the archive lock.
    pub(crate) fn create(&self) -> Result<()> {
        let Self { name, location, .. } = self;
        let staging = tempfile::Builder::new()
            .prefix(".new-")
            .tempdir_in(&self.workspaces)
            .map_err(|_| Error::fail(format!("cannot prepare {name}")))?;
        if !location.is_empty() {
            fs::write(staging.path().join("location.txt"), format!("{location}\n"))
                .map_err(|_| Error::fail("writing the directory failed"))?;
        }
        fs::write(
            staging.path().join("repos.txt"),
            "# <directory> <git url> [main branch]\n",
        )
        .map_err(|_| Error::fail("writing the repo list failed"))?;
        let description = format!(
            "# {name}\n\n<what the workspace contains, in one line>\n\n## Repo\n\n| Repo | What | Main branch |\n|---|---|---|\n\nDirectory: `{}` under the workspaces root (`eng config`).\n",
            if location.is_empty() { name } else { location },
        );
        fs::write(staging.path().join("README.md"), description)
            .map_err(|_| Error::fail("writing the workspace description failed"))?;
        let published = std::process::Command::new("mv")
            .args(["-Tn", "--"])
            .arg(staging.path())
            .arg(&self.notes)
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
            && !staging.path().exists();
        if !published {
            return Err(Error::fail(format!("creating workspace {name} failed")));
        }
        Ok(())
    }
}

/// A repository that passed every check of `eng add`. Nothing is written yet.
pub(crate) struct NewRepository {
    pub(crate) folder: String,
    /// The repository list of the workspace.
    pub(crate) file: PathBuf,
    entry: String,
    original: Snapshot,
}

impl NewRepository {
    /// An empty branch leaves the choice to sync.
    pub(crate) fn prepare(archive: &Path, name: &str, url: &str, branch: &str) -> Result<Self> {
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
            return Err(Error::fail(
                "the workspace directory must be inside the archive",
            ));
        }
        let file = dir.join("repos.txt");
        match file.symlink_metadata() {
            Ok(metadata) if !metadata.is_file() => {
                return Err(Error::fail("the repo list must be a regular file"));
            }
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        let original =
            Snapshot::read(&file).map_err(|_| Error::fail("copying the repo list failed"))?;
        let listed = original.bytes().unwrap_or_default();
        if listed.split(|&byte| byte == b'\n').any(|line| {
            line.split(|byte| matches!(byte, b' ' | b'\t'))
                .find(|word| !word.is_empty())
                == Some(folder.as_bytes())
        }) {
            return Err(Error::fail(format!(
                "{folder} is already in {}",
                short(&file)
            )));
        }
        let mut entry = format!("{folder} {url}");
        if !branch.is_empty() {
            entry.push(' ');
            entry.push_str(branch);
        }
        Ok(Self {
            folder: folder.into(),
            file,
            entry,
            original,
        })
    }

    /// Returns the folder and the list that names it. The caller holds the archive lock.
    pub(crate) fn add(self) -> Result<(String, PathBuf)> {
        let mut contents = self.original.bytes().unwrap_or_default().to_vec();
        if !contents.is_empty() && !contents.ends_with(b"\n") {
            contents.push(b'\n');
        }
        contents.extend_from_slice(self.entry.as_bytes());
        contents.push(b'\n');
        self.original
            .publish(&contents)
            .map_err(|_| Error::fail("writing the repo list failed"))?;
        Ok((self.folder, self.file))
    }
}

/// Usage errors get their icon and help line when the program ends.
fn marked(error: Error, style: &Style) -> Error {
    if error.code == 1 {
        Error::fail(format!(" {} {}", style.error("✗"), error.message))
    } else {
        error
    }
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
    let workspace = NewWorkspace::prepare(archive, name, location, config)
        .and_then(|workspace| workspace.create().map(|()| workspace))
        .map_err(|error| marked(error, style))?;
    println!(
        " {} workspace {} created in {}",
        style.ok(style.ok_icon()),
        style.repo(name),
        style.file(&short(&workspace.notes))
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
    let (folder, file) = NewRepository::prepare(archive, name, url, branch)
        .and_then(NewRepository::add)
        .map_err(|error| marked(error, style))?;
    println!(
        " {} {} added to {}",
        style.ok(style.ok_icon()),
        style.text(&folder),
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
