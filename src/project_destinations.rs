use crate::{
    Error, Result, archive, checkout,
    config::{self, AgentProfile, Config, Workspace, WorkspacePaths},
    destination,
    git::Repository,
    manifest,
    workspace_edit::RESERVED_REPO_FOLDERS,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Directory,
    Checkout,
    Link,
}

struct Claim {
    owner: String,
    path: PathBuf,
    kind: Kind,
}

/// Checkouts to leave alone, by `workspace/repo`. The rest of the selection can go on.
pub(crate) type BlockedCheckouts = BTreeMap<String, checkout::Blocked>;

/// Problems stop the whole selection. A blocked checkout stops only itself.
pub(crate) struct Validation {
    pub(crate) problems: Vec<String>,
    pub(crate) checkouts: BlockedCheckouts,
}

struct Scan<'a> {
    archive: &'a Path,
    selected: BTreeSet<&'a str>,
    repo: Option<&'a str>,
    claims: Vec<Claim>,
    problems: Vec<String>,
    checkouts: BlockedCheckouts,
}

impl Scan<'_> {
    fn selected(&self, owner: &str) -> bool {
        let (workspace, repo) = owner
            .split_once('/')
            .map_or((owner, None), |(workspace, repo)| (workspace, Some(repo)));
        self.selected.contains(workspace) && self.repo.is_none_or(|wanted| repo == Some(wanted))
    }

    fn claim(&mut self, owner: &str, path: &Path, kind: Kind) -> Result<()> {
        let resolved = if kind == Kind::Link {
            let parent = path.parent().unwrap_or(Path::new("/"));
            destination::resolve(parent)?.join(path.file_name().unwrap_or_default())
        } else {
            destination::resolve(path)?
        };
        if resolved.starts_with(self.archive) {
            if self.selected(owner) {
                self.problems.push(format!(
                    "{owner}: destination inside the archive {}",
                    config::short(&resolved)
                ));
            }
        } else {
            self.claims.push(Claim {
                owner: owner.into(),
                path: resolved,
                kind,
            });
        }
        Ok(())
    }

    fn conflicts(&self) -> Vec<String> {
        let mut owners: BTreeMap<&Path, &str> = BTreeMap::new();
        let mut links: BTreeMap<&Path, &str> = BTreeMap::new();
        let mut problems = Vec::new();
        let mut contested = |at: &Path, first: &str, second: &str| {
            if first != second && (self.selected(first) || self.selected(second)) {
                problems.push(format!(
                    "contested destination {} between {first} and {second}",
                    config::short(at)
                ));
            }
        };
        for claim in &self.claims {
            let path = claim.path.as_path();
            let owner = claim.owner.as_str();
            if claim.kind != Kind::Directory {
                if let Some(first) = owners.get(path) {
                    contested(path, first, owner);
                }
                if !owners.contains_key(path) || self.selected(owner) {
                    owners.insert(path, owner);
                }
            }
            if claim.kind == Kind::Link {
                links.insert(path, owner);
            }
        }
        let containers = self
            .claims
            .iter()
            .filter(|claim| claim.kind != Kind::Link)
            .map(|claim| (claim.path.as_path(), claim.owner.as_str()))
            .chain(links.iter().map(|(&path, &owner)| (path, owner)));
        for (path, owner) in containers {
            for ancestor in path.ancestors() {
                if let Some(first) = links.get(ancestor) {
                    contested(ancestor, first, owner);
                }
            }
        }
        problems
    }

    fn workspace(
        &mut self,
        name: &str,
        notes: &Path,
        manifest: &manifest::Workspace,
        root: &Path,
        agents: &AgentProfile,
        claude_home: &Path,
    ) -> Result<()> {
        let active = self.selected.contains(name);
        if !root.is_absolute()
            || root
                .as_os_str()
                .to_string_lossy()
                .chars()
                .any(|c| c.is_ascii_control())
        {
            if active {
                self.problems
                    .push(format!("{name}: invalid directory {}", config::short(root)));
            }
            return Ok(());
        }
        self.claim(name, root, Kind::Directory)?;
        if workspace_rules_for_claude(agents, notes) {
            self.claim(name, &root.join("CLAUDE.local.md"), Kind::Link)?;
        }
        for entry in RESERVED_REPO_FOLDERS {
            if enabled_file(agents, entry) && notes.join(entry).exists() {
                self.claim(name, &root.join(entry), Kind::Link)?;
            }
        }
        if agents.claude_memory && manifest.claude_memory {
            self.claim(name, &memory_link(claude_home, root), Kind::Link)?;
        }
        for manifest::Repository {
            folder,
            url,
            branch,
            ..
        } in &manifest.repos
        {
            if let Some(branch) = branch
                && Repository::new(self.archive)
                    .probe(&["check-ref-format", &format!("refs/heads/{branch}")])?
                    .is_none()
            {
                if active {
                    self.problems.push(format!(
                        "{name}: invalid branch of {folder} in {}",
                        config::short(&notes.join(manifest::WORKSPACE))
                    ));
                }
                continue;
            }
            let owner = format!("{name}/{folder}");
            let repo = root.join(folder);
            self.claim(&owner, &repo, Kind::Checkout)?;
            self.context(notes, agents, &repo, folder, &owner)?;
            if agents.claude_memory {
                self.claim(&owner, &memory_link(claude_home, &repo), Kind::Link)?;
            }
            if self.selected(&owner)
                && let Some(problem) = checkout::validate(&repo, url)?
            {
                self.checkouts.insert(
                    owner,
                    checkout::Blocked {
                        path: repo,
                        expected: url.into(),
                        problem,
                    },
                );
            }
        }
        Ok(())
    }

    fn context(
        &mut self,
        notes: &Path,
        agents: &AgentProfile,
        repo: &Path,
        folder: &str,
        owner: &str,
    ) -> Result<()> {
        let personal = notes
            .join("repo-notes")
            .join(format!("{folder}.md"))
            .is_file();
        if agent(agents, "claude") && personal {
            self.claim(owner, &repo.join("CLAUDE.local.md"), Kind::Link)?;
        }
        if agent(agents, "copilot") || (agents.selected.is_some() && agent(agents, "codex")) {
            if notes.join("AGENTS.md").is_file() {
                self.claim(owner, &repo.join(".engramma-workspace.md"), Kind::Link)?;
            }
            if personal {
                self.claim(owner, &repo.join(".engramma-notes.md"), Kind::Link)?;
            }
        }
        for source in children(&notes.join("repo-files").join(folder))? {
            let Some(name) = source.file_name() else {
                continue;
            };
            if !name.to_string_lossy().starts_with("..")
                && source.exists()
                && enabled_file(agents, &name.to_string_lossy())
            {
                self.claim(owner, &repo.join(name), Kind::Link)?;
            }
        }
        if agents.selected.as_deref() != Some("none") {
            for source in children(&notes.join("skills").join(folder))? {
                let Some(name) = source.file_name() else {
                    continue;
                };
                if !name.to_string_lossy().starts_with('.')
                    && source.is_dir()
                    && !source.is_symlink()
                    && source.join("SKILL.md").is_file()
                {
                    for root in skill_roots(agents, &notes.join("repo-files").join(folder)) {
                        self.claim(
                            owner,
                            &repo.join(root).join("skills").join(name),
                            Kind::Link,
                        )?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn children(dir: &Path) -> io::Result<Vec<PathBuf>> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut files = fs::read_dir(dir)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<Vec<_>>>()?;
    files.sort_unstable();
    Ok(files)
}

pub(crate) fn claude_key(directory: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    directory
        .as_os_str()
        .as_bytes()
        .iter()
        .map(|&byte| {
            if byte.is_ascii_alphanumeric() {
                char::from(byte)
            } else {
                '-'
            }
        })
        .collect()
}

pub(crate) fn memory_link(claude: &Path, directory: &Path) -> PathBuf {
    claude
        .join("projects")
        .join(claude_key(directory))
        .join("memory")
}

pub(crate) fn agent(profile: &AgentProfile, agent: &str) -> bool {
    profile
        .selected
        .as_ref()
        .map_or(agent == "claude", |names| {
            names.split(',').any(|name| name == agent)
        })
}

// A whole-directory link owns its subtree. Never plan a nested write through it.
pub(crate) fn skill_roots(
    agents: &AgentProfile,
    personal: &Path,
) -> impl Iterator<Item = &'static str> {
    std::iter::once(".agents")
        .chain(agent(agents, "claude").then_some(".claude"))
        .filter(move |root| !personal.join(root).exists())
}

pub(crate) fn workspace_rules_for_claude(agents: &AgentProfile, notes: &Path) -> bool {
    agent(agents, "claude")
        && notes.join("AGENTS.md").is_file()
        && crate::context_health::imports_workspace_rules(notes)
}

pub(crate) fn enabled_file(profile: &AgentProfile, name: &str) -> bool {
    if profile.selected.is_none() {
        return true;
    }
    match name {
        ".claude" | "CLAUDE.md" | "CLAUDE.local.md" => agent(profile, "claude"),
        ".codex" => agent(profile, "codex"),
        ".copilot" => agent(profile, "copilot"),
        ".agents" | "AGENTS.md" | "AGENTS.override.md" => {
            profile.selected.as_deref() != Some("none")
        }
        _ => true,
    }
}

pub(crate) fn validate_selected(
    dir: &Path,
    selected: &[&str],
    config: &Config,
    paths: &WorkspacePaths,
    agents: &AgentProfile,
    repo: Option<&str>,
) -> Result<Validation> {
    let mut scan = Scan {
        archive: dir,
        selected: selected.iter().copied().collect(),
        repo,
        claims: Vec::new(),
        problems: Vec::new(),
        checkouts: BlockedCheckouts::new(),
    };
    let claude = config::directory("ENGRAMMA_CLAUDE_HOME", ".claude");
    for name in archive::workspaces(dir)? {
        if !archive::valid_workspace(&name) {
            continue;
        }
        let notes = dir.join("workspaces").join(&name);
        let manifest = if notes.is_symlink() {
            Err(Error::fail(format!(
                "workspaces/{name}: is a symbolic link"
            )))
        } else {
            manifest::Workspace::load(&notes)
        };
        match manifest {
            Ok(manifest) => {
                let root = Workspace::place(&manifest, &name, config, paths);
                scan.workspace(&name, &notes, &manifest, &root, agents, &claude)?;
            }
            Err(error) if scan.selected.contains(name.as_str()) => {
                scan.problems.push(error.message);
            }
            Err(_) => {}
        }
    }
    scan.problems.extend(scan.conflicts());
    Ok(Validation {
        problems: scan.problems,
        checkouts: scan.checkouts,
    })
}

/// A folder name from the path of the address. The user information of the
/// address can hold a password and never becomes part of the name.
pub(crate) fn suggested_repo_folder(url: &str) -> String {
    // A query can hold a token.
    let url = url.split(['?', '#']).next().unwrap_or(url);
    let url = url.strip_suffix(".git").unwrap_or(url);
    let path = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/').map_or("", |(_, path)| path),
        None => url.rsplit(':').next().unwrap_or(url),
    };
    let mut parts = path.rsplit('/').filter(|part| !part.contains('@'));
    let repo = parts.next().unwrap_or_default();
    let owner = parts.next().unwrap_or_default();
    if owner.is_empty() || repo.starts_with(owner) {
        repo.to_owned()
    } else {
        format!("{owner}-{repo}")
    }
}
