use crate::{
    Result, archive, checkout,
    config::{self, AgentProfile, Config, Workspace, WorkspacePaths},
    destination,
    git::Repository,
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
        root: &Path,
        agents: &AgentProfile,
        claude_home: &Path,
    ) -> Result<()> {
        let active = self.selected.contains(name);
        let manifest = notes.join("repos.txt");
        let location = notes.join("location.txt");
        let memory = notes.join("workspace-memory.txt");
        let mut read = |file: &Path, kind| {
            let result = if notes.is_symlink() {
                None
            } else {
                read_options(file)
            };
            if active && result.is_none() {
                self.problems
                    .push(format!("{name}: invalid {kind} in {}", config::short(file)));
            }
            result
        };
        let Some(repos) = read(&manifest, "repo list") else {
            return Ok(());
        };
        let Some(where_to) = read(&location, "location") else {
            return Ok(());
        };
        let Some(choice) = read(&memory, "memory choice") else {
            return Ok(());
        };
        let locations = entries(&where_to).collect::<Vec<_>>();
        if locations.len() > 1
            || locations.first().is_some_and(|location| {
                location.starts_with('/')
                    || location.split('/').any(|part| matches!(part, "." | ".."))
                    || location
                        .chars()
                        .any(|c| c.is_whitespace() || c.is_ascii_control())
            })
        {
            if active {
                self.problems.push(format!(
                    "{name}: invalid location in {}",
                    config::short(&location)
                ));
            }
            return Ok(());
        }
        let memory_choice = entries(&choice).collect::<Vec<_>>();
        let memory_on = match memory_choice.as_slice() {
            [] | ["on"] => true,
            ["off"] => false,
            _ => {
                if active {
                    self.problems.push(format!(
                        "{name}: in {} use on or off",
                        config::short(&memory)
                    ));
                }
                return Ok(());
            }
        };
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
        if agents.claude_memory && memory_on {
            self.claim(name, &memory_link(claude_home, root), Kind::Link)?;
        }
        let mut seen = BTreeSet::new();
        for entry in entries(&repos) {
            let mut fields = entry.split_whitespace();
            let folder = fields.next().unwrap_or_default();
            let url = fields.next().unwrap_or_default();
            let branch = fields.next().unwrap_or_default();
            let bad_name = folder.starts_with('-')
                || folder.contains('/')
                || folder.chars().any(|c| c.is_ascii_control())
                || matches!(folder, "." | ".." | ".git" | "_workspace");
            let bad_url =
                url.is_empty() || url.starts_with('-') || url.chars().any(|c| c.is_ascii_control());
            let bad_branch = !branch.is_empty()
                && (branch.starts_with('-')
                    || Repository::new(self.archive)
                        .probe(&["check-ref-format", &format!("refs/heads/{branch}")])?
                        .is_none());
            if bad_name || bad_url || bad_branch || fields.next().is_some() {
                if active {
                    self.problems.push(format!(
                        "{name}: invalid entry in {}: {folder}",
                        config::short(&manifest)
                    ));
                }
                continue;
            }
            if !seen.insert(folder) {
                if active {
                    self.problems.push(format!(
                        "{name}: repo directory repeated in {}: {folder}",
                        config::short(&manifest)
                    ));
                }
                continue;
            }
            if RESERVED_REPO_FOLDERS.contains(&folder) {
                if active {
                    let suggested = suggested_repo_folder(url);
                    self.problems.push(format!(
                        "{folder}: directory reserved for the workspace notes, repo untouched ({url})
  > in {} rename the repo directory: {suggested} {url}",
                        config::short(&manifest)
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

fn read_options(path: &Path) -> Option<String> {
    match path.symlink_metadata() {
        Ok(metadata) if metadata.is_file() => fs::read_to_string(path).ok(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Some(String::new()),
        _ => None,
    }
}

fn entries(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n')
        .map(|line| {
            line.split_once('#')
                .map_or(line, |(value, _)| value.trim_end())
        })
        .filter(|line| !line.trim().is_empty())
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

pub(crate) fn validate(
    dir: &Path,
    selected: &[&str],
    config: &Config,
    paths: &WorkspacePaths,
    agents: &AgentProfile,
) -> Result<Vec<String>> {
    let mut validation = validate_selected(dir, selected, config, paths, agents, None)?;
    validation.problems.extend(
        validation
            .checkouts
            .values()
            .map(|blocked| format!("{}: {}", config::short(&blocked.path), blocked.message())),
    );
    Ok(validation.problems)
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
        let root = if notes.is_symlink() {
            PathBuf::new()
        } else {
            Workspace::directory(&notes, &name, config, paths)?
        };
        scan.workspace(&name, &notes, &root, agents, &claude)?;
    }
    scan.problems.extend(scan.conflicts());
    Ok(Validation {
        problems: scan.problems,
        checkouts: scan.checkouts,
    })
}

pub(crate) fn suggested_repo_folder(url: &str) -> String {
    let path = url.strip_suffix(".git").unwrap_or(url);
    let path = path.rsplit(':').next().unwrap_or(path);
    let path = path
        .strip_prefix("//")
        .and_then(|path| path.split_once('/'))
        .map_or(path, |(_, path)| path);
    let (parent, repo) = path.rsplit_once('/').unwrap_or(("", path));
    let owner = parent.rsplit('/').next().unwrap_or_default();
    if owner.is_empty() || repo.starts_with(owner) {
        repo.to_owned()
    } else {
        format!("{owner}-{repo}")
    }
}
