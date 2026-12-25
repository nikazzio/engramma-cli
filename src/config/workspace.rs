use super::{Config, root};
use crate::{Result, storage};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(crate) struct Workspace {
    pub(crate) directory: PathBuf,
    pub(crate) repos: Vec<Repository>,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Repository {
    pub(crate) folder: String,
    pub(crate) url: String,
    pub(crate) branch: Option<String>,
}

impl Repository {
    pub(crate) fn checkout_present(&self, workspace: &Path) -> bool {
        checkout_present(&workspace.join(self.folder.trim_start_matches('/')))
    }
}
pub(crate) type WorkspacePaths = BTreeMap<String, PathBuf>;

pub(crate) fn workspace_paths() -> Result<WorkspacePaths> {
    let mut paths = BTreeMap::new();
    for line in storage::read_optional(&root().join("paths"))?.lines() {
        let mut words = line.split_whitespace();
        if let (Some(name), Some(path)) = (words.next(), words.next()) {
            paths
                .entry(name.to_owned())
                .or_insert_with(|| PathBuf::from(path));
        }
    }
    Ok(paths)
}

fn entries(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(|line| line.split_once('#').map_or(line, |(value, _)| value).trim())
        .filter(|s| !s.is_empty())
}

fn checkout_present(path: &Path) -> bool {
    if path.is_symlink() {
        return false;
    }
    let git = path.join(".git");
    git.is_dir()
        || (git.is_file()
            && Command::new("git")
                .args(["rev-parse", "--resolve-git-dir"])
                .arg(git)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success()))
}

impl Workspace {
    pub(crate) fn read(
        dir: &Path,
        name: &str,
        config: &Config,
        paths: &WorkspacePaths,
    ) -> Result<Self> {
        let directory = Self::directory(dir, name, config, paths)?;
        let repos = Self::repositories(dir)?;
        Ok(Self { directory, repos })
    }

    pub(crate) fn directory(
        dir: &Path,
        name: &str,
        config: &Config,
        paths: &WorkspacePaths,
    ) -> Result<PathBuf> {
        Ok(if let Some(path) = paths.get(name) {
            path.clone()
        } else {
            let file = dir.join("location.txt");
            let location = if !file.is_symlink() && file.is_file() {
                storage::read_optional(&file)?
            } else {
                String::new()
            };
            config.workspaces_root().join(
                entries(&location)
                    .next()
                    .unwrap_or(name)
                    .trim_start_matches('/'),
            )
        })
    }

    pub(crate) fn repositories(dir: &Path) -> Result<Vec<Repository>> {
        let mut repos = Vec::new();
        let file = dir.join("repos.txt");
        if file.is_file() {
            for line in entries(&storage::read_optional(&file)?) {
                let (folder, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
                let rest = rest.trim_start();
                let (url, branch) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                repos.push(Repository {
                    folder: folder.to_owned(),
                    url: url.to_owned(),
                    branch: (!branch.is_empty()).then(|| branch.trim_start().to_owned()),
                });
            }
        }
        Ok(repos)
    }
}
