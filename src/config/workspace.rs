use super::{Config, root};
pub(crate) use crate::manifest::Repository;
use crate::{Result, manifest, storage};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(crate) struct Workspace {
    pub(crate) directory: PathBuf,
    pub(crate) repos: Vec<Repository>,
}

impl Repository {
    pub(crate) fn checkout_present(&self, workspace: &Path) -> bool {
        checkout_present(&workspace.join(&self.folder))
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
        let manifest = manifest::Workspace::load(dir)?;
        Ok(Self {
            directory: Self::place(&manifest, name, config, paths),
            repos: manifest.repos,
        })
    }

    /// The path saved on this computer, or the one of the archive.
    pub(crate) fn place(
        manifest: &manifest::Workspace,
        name: &str,
        config: &Config,
        paths: &WorkspacePaths,
    ) -> PathBuf {
        paths.get(name).cloned().unwrap_or_else(|| {
            let location = manifest.location.as_deref().unwrap_or(name);
            config.workspaces_root().join(location)
        })
    }

    pub(crate) fn directory(
        dir: &Path,
        name: &str,
        config: &Config,
        paths: &WorkspacePaths,
    ) -> Result<PathBuf> {
        Ok(match paths.get(name) {
            Some(path) => path.clone(),
            None => Self::read(dir, name, config, paths)?.directory,
        })
    }

    pub(crate) fn repositories(dir: &Path) -> Result<Vec<Repository>> {
        Ok(manifest::Workspace::load(dir)?.repos)
    }
}
