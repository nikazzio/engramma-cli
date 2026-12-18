use crate::{
    Result,
    config::{self, AgentProfile, Config, Workspace, WorkspacePaths},
    git::Repository,
    links, program,
    project_destinations::{agent, enabled_file, memory_link},
    repo_state::repo_details,
    storage,
    workspace_edit::RESERVED_REPO_FOLDERS,
};
use std::{
    collections::BTreeSet,
    env, fs,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

const WORKTREE: &str = ".worktreeinclude";
const WORKTREE_HEADER: &str =
    "# Engramma: personal files copied into new worktrees. eng sync rewrites this file. sha256";

pub(crate) struct Notice {
    pub(crate) repo: Option<String>,
    pub(crate) status: &'static str,
    pub(crate) message: String,
}

pub(crate) struct Audit {
    pub(crate) name: String,
    pub(crate) directory: PathBuf,
    pub(crate) items: Vec<Notice>,
    pub(crate) repos: Vec<Notice>,
}

impl Audit {
    fn notice(&mut self, repo: Option<&str>, status: &'static str, message: impl Into<String>) {
        self.items.push(Notice {
            repo: repo.map(str::to_owned),
            status,
            message: message.into(),
        });
    }

    fn link(
        &mut self,
        archive: &Path,
        target: &Path,
        link: &Path,
        repo: Option<&str>,
        label: &str,
        adopt: bool,
    ) {
        match links::inspect(archive, target, link) {
            Ok(state) => {
                let (ok, message) = links::describe(state, label, link, adopt);
                self.notice(repo, if ok { "fine" } else { "problem" }, message);
            }
            Err(_) => self.notice(
                repo,
                "problem",
                format!(
                    "{label}: cannot read the local destination {}",
                    config::short(link)
                ),
            ),
        }
    }
}

fn files(directory: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut paths = entries
        .flatten()
        .map(|entry| entry.path())
        .collect::<Vec<_>>();
    // Shell globs enumerate ordinary names first, then hidden ones.
    let hidden = |path: &Path| {
        path.file_name()
            .is_some_and(|name| name.as_bytes().starts_with(b"."))
    };
    paths.sort_unstable_by(|a, b| hidden(a).cmp(&hidden(b)).then_with(|| a.cmp(b)));
    paths
}

fn manifest(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(|line| line.split('#').next().unwrap_or_default().trim())
        .filter(|line| !line.is_empty())
}

fn environment(audit: &mut Audit, notes: &Path) -> Result<()> {
    let path = env::var_os("PATH");
    let requires = storage::read_optional(&notes.join("requires.txt"))?;
    let mut declared = BTreeSet::new();
    for line in std::iter::once("git").chain(manifest(&requires)) {
        let mut words = line.split_whitespace();
        let Some(command) = words.next().filter(|command| declared.insert(*command)) else {
            continue;
        };
        if program::find(command, path.as_deref()).is_some() {
            audit.notice(None, "fine", command);
        } else if words.next() == Some("optional") {
            audit.notice(None, "fine", format!("{command} missing, optional"));
        } else {
            audit.notice(None, "problem", format!("{command} not installed"));
        }
    }
    let hosts = config::variable("ENGRAMMA_HOSTS_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let wsl = fs::read_to_string("/proc/version")
                .is_ok_and(|version| version.to_ascii_lowercase().contains("microsoft"));
            PathBuf::from(if wsl {
                "/mnt/c/Windows/System32/drivers/etc/hosts"
            } else {
                "/etc/hosts"
            })
        });
    let contents = fs::read_to_string(&hosts).unwrap_or_default();
    let requirements = storage::read_optional(&notes.join("hosts.txt"))?;
    for hostname in manifest(&requirements) {
        let present = contents
            .lines()
            .filter(|line| !line.starts_with('#'))
            .any(|line| {
                line.split_whitespace()
                    .skip(1)
                    .any(|field| field == hostname)
            });
        if present {
            audit.notice(None, "fine", format!("{hostname} in the hosts file"));
        } else {
            audit.notice(None, "problem", format!("{hostname} missing from the hosts file ({}): add 127.0.0.1 {hostname} as administrator", config::short(&hosts)));
        }
    }
    Ok(())
}

fn untracked(git: &Repository<'_>, file: &str) -> Result<Option<bool>> {
    Ok(git
        .probe(&[
            "ls-files",
            "--with-tree=HEAD",
            "--",
            &format!(":(literal){file}"),
        ])?
        .map(|output| output.is_empty()))
}

fn exclusions(git: &Repository<'_>) -> Result<Option<String>> {
    let Some(path) = git.probe(&[
        "rev-parse",
        "--path-format=absolute",
        "--git-path",
        "info/exclude",
    ])?
    else {
        return Ok(None);
    };
    let path = Path::new(std::ffi::OsStr::from_bytes(
        path.strip_suffix(b"\n").unwrap_or(&path),
    ));
    if !path.is_absolute() {
        return Ok(None);
    }
    Ok(Some(fs::read_to_string(path).unwrap_or_default()))
}

fn excluded(audit: &mut Audit, repo: &str, pattern: &str, exclusions: Option<&str>) {
    match exclusions {
        None => audit.notice(
            Some(repo),
            "problem",
            format!("{pattern}: cannot find the Git exclusions"),
        ),
        Some(contents) if !contents.split('\n').any(|line| line == pattern) => {
            audit.notice(
                Some(repo),
                "problem",
                format!("{pattern} is not in .git/info/exclude"),
            );
        }
        _ => {}
    }
}

fn include(
    audit: &mut Audit,
    name: &str,
    repo: &Path,
    git: &Repository<'_>,
    candidates: &[String],
    exclusions: Option<&str>,
) -> Result<()> {
    match untracked(git, WORKTREE)? {
        Some(true) => {}
        Some(false) => {
            audit.notice(
                Some(name),
                "fine",
                ".worktreeinclude: versioned by the team, left untouched",
            );
            return Ok(());
        }
        None => {
            audit.notice(Some(name), "problem", ".worktreeinclude: cannot verify the Git index and current commit, leaving the path untouched");
            return Ok(());
        }
    }
    let file = repo.join(WORKTREE);
    let old = if file.is_file() && !file.is_symlink() {
        fs::read(&file).ok()
    } else {
        None
    };
    if file.symlink_metadata().is_ok() {
        let header = old.as_deref().and_then(|bytes| {
            bytes
                .iter()
                .position(|&b| b == b'\n')
                .map(|index| bytes.split_at(index))
        });
        let ours = header.is_some_and(|(header, _)| {
            header.starts_with(WORKTREE_HEADER.as_bytes())
                && header.get(WORKTREE_HEADER.len()) == Some(&b' ')
        });
        if !ours {
            audit.notice(
                Some(name),
                "fine",
                ".worktreeinclude: has its own content, left untouched",
            );
            return Ok(());
        }
        let valid = if let Some((header, contents)) = header {
            let expected = header.rsplit(|&b| b == b' ').next().unwrap_or_default();
            storage::hash(&contents[1..])?.as_bytes() == expected
        } else {
            false
        };
        if !valid {
            audit.notice(Some(name), "problem", ".worktreeinclude edited by hand, left untouched (delete it and run eng sync to list the personal files again)");
            return Ok(());
        }
    }
    let mut entries = Vec::new();
    for candidate in candidates {
        if untracked(git, candidate)? != Some(true) {
            continue;
        }
        if candidate.starts_with(['#', '!'])
            || candidate.ends_with(' ')
            || candidate.contains(['[', ']', '*', '?', '\\'])
        {
            audit.notice(Some(name), "warning", format!("{candidate}: not listed in .worktreeinclude, its name holds characters that Git patterns treat as syntax"));
        } else {
            entries.push(candidate.as_str());
        }
    }
    if entries.is_empty() {
        if old.is_some() {
            audit.notice(
                Some(name),
                "problem",
                ".worktreeinclude lists files no longer linked (eng sync removes it)",
            );
        }
        return Ok(());
    }
    let contents = format!("{}\n", entries.join("\n"));
    let digest = storage::hash(contents.as_bytes())?;
    let expected = format!("{WORKTREE_HEADER} {digest}\n{contents}");
    excluded(audit, name, "/.worktreeinclude", exclusions);
    if old
        .as_deref()
        .is_some_and(|bytes| trim_newlines(bytes) == trim_newlines(expected.as_bytes()))
    {
        audit.notice(
            Some(name),
            "fine",
            ".worktreeinclude → personal files for new worktrees",
        );
    } else if old.is_some() {
        audit.notice(
            Some(name),
            "problem",
            ".worktreeinclude is out of date (eng sync rewrites it)",
        );
    } else {
        audit.notice(
            Some(name),
            "problem",
            ".worktreeinclude missing: new worktrees miss the personal files (eng sync writes it)",
        );
    }
    Ok(())
}

fn trim_newlines(bytes: &[u8]) -> &[u8] {
    let length = bytes
        .iter()
        .rposition(|&byte| byte != b'\n')
        .map_or(0, |index| index + 1);
    &bytes[..length]
}

fn repository(
    audit: &mut Audit,
    archive: &Path,
    notes: &Path,
    name: &str,
    repo: &Path,
    agents: &AgentProfile,
) -> Result<()> {
    if !repo.join(".git").exists() {
        let message = "not cloned · eng sync clones it";
        audit.notice(Some(name), "problem", message);
        audit.repos.push(Notice {
            repo: Some(name.into()),
            status: "error",
            message: message.into(),
        });
        return Ok(());
    }
    let git = Repository::new(repo);
    let exclusions = exclusions(&git)?;
    let exclusions = exclusions.as_deref();
    let mut include_candidates = Vec::new();
    let note = notes.join("repo-notes").join(format!("{name}.md"));
    if agent(agents, "claude") && note.is_file() {
        const FILE: &str = "CLAUDE.local.md";
        include_candidates.push(FILE.into());
        let link = repo.join(FILE);
        if untracked(&git, FILE)? != Some(true) {
            audit.notice(
                Some(name),
                "problem",
                "CLAUDE.local.md: team file or Git index unreadable, personal note skipped",
            );
        } else if link.is_symlink() || (link.exists() && !link.is_file()) {
            audit.notice(
                Some(name),
                "problem",
                "CLAUDE.local.md: invalid note destination",
            );
        } else if let Ok(contents) = fs::read(&link) {
            let mut expected = vec![b'@'];
            expected.extend_from_slice(note.as_os_str().as_bytes());
            if trim_newlines(&contents) == expected {
                audit.notice(Some(name), "fine", "CLAUDE.local.md → @import ok");
                excluded(audit, name, FILE, exclusions);
            } else if links::same_bytes(&link, &note) {
                audit.notice(Some(name), "problem", "CLAUDE.local.md: copy of the note in place of the @import (eng sync replaces it)");
                excluded(audit, name, FILE, exclusions);
            } else {
                audit.notice(Some(name), "problem", format!("CLAUDE.local.md has its own content: not overwriting it (move it to repo-notes/{name}.md)"));
            }
        } else {
            audit.notice(
                Some(name),
                "problem",
                "CLAUDE.local.md missing: Claude does not load the personal note",
            );
        }
    }
    let mut links = Vec::new();
    if agent(agents, "copilot") || (agents.selected.is_some() && agent(agents, "codex")) {
        for (target, component, label) in [
            (note, ".engramma-notes.md", "personal note for agents"),
            (
                notes.join("AGENTS.md"),
                ".engramma-workspace.md",
                "workspace rules",
            ),
        ] {
            if target.is_file() {
                links.push((target, component.to_owned(), label.to_owned()));
            }
        }
    }
    if agents.selected.as_deref() != Some("none") {
        for target in files(&notes.join("skills").join(name)) {
            let Some(skill) = target.file_name().and_then(|file| file.to_str()) else {
                continue;
            };
            if skill.starts_with('.') || target.is_symlink() || !target.join("SKILL.md").is_file() {
                continue;
            }
            if !skill.bytes().enumerate().all(|(index, b)| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || (index > 0 && b == b'-')
            }) {
                audit.notice(
                    Some(name),
                    "problem",
                    format!("Invalid skill name: {skill}"),
                );
                continue;
            }
            links.push((
                target.clone(),
                format!(".agents/skills/{skill}"),
                skill.to_owned(),
            ));
        }
    }
    for target in files(&notes.join("repo-files").join(name)) {
        let Some(component) = target.file_name().and_then(|file| file.to_str()) else {
            continue;
        };
        if !component.starts_with("..") && target.exists() && enabled_file(agents, component) {
            links.push((target.clone(), component.to_owned(), component.to_owned()));
        }
    }
    for (target, component, label) in links {
        include_candidates.push(component.clone());
        if component.starts_with(".agents/skills/")
            && (repo.join(".agents").is_symlink() || repo.join(".agents/skills").is_symlink())
        {
            audit.notice(
                Some(name),
                "problem",
                format!("Skill directory linked elsewhere: {component}"),
            );
        } else if untracked(&git, &component)? != Some(true) {
            audit.notice(
                Some(name),
                "problem",
                format!("{component}: tracked in the repo, not linking it"),
            );
        } else {
            excluded(audit, name, &format!("/{component}"), exclusions);
            audit.link(
                archive,
                &target,
                &repo.join(&component),
                Some(name),
                &label,
                false,
            );
        }
    }
    let exclude_manifest = storage::read_optional(&notes.join("excludes.txt"))?;
    for line in manifest(&exclude_manifest) {
        if let Some((owner, pattern)) = line.split_once(char::is_whitespace)
            && owner == name
        {
            excluded(audit, name, pattern.trim_start(), exclusions);
        }
    }
    include(audit, name, repo, &git, &include_candidates, exclusions)?;
    let branch = git
        .probe(&["branch", "--show-current"])?
        .unwrap_or_default();
    let branch = String::from_utf8_lossy(&branch);
    let branch = branch.trim_end();
    let branch = if branch.is_empty() {
        "detached HEAD"
    } else {
        branch
    };
    let details = repo_details(&git)?;
    let (state, label) = if details.is_empty() {
        let problem = audit.items.iter().any(|item| {
            item.repo.as_deref() == Some(name) && matches!(item.status, "problem" | "warning")
        });
        (if problem { "warning" } else { "fine" }, branch.to_owned())
    } else {
        for item in details {
            audit.notice(Some(name), "local", item);
        }
        ("warning", format!("{branch} · work only on this computer"))
    };
    audit.repos.push(Notice {
        repo: Some(name.into()),
        status: state,
        message: label,
    });
    Ok(())
}

pub(crate) fn inspect(
    archive: &Path,
    name: &str,
    config: &Config,
    paths: &WorkspacePaths,
    agents: &AgentProfile,
) -> Result<Audit> {
    let notes = archive.join("workspaces").join(name);
    let workspace = Workspace::read(&notes, name, config, paths)?;
    let mut audit = Audit {
        name: name.into(),
        directory: workspace.directory.clone(),
        items: Vec::new(),
        repos: Vec::new(),
    };
    environment(&mut audit, &notes)?;
    if !workspace.directory.is_dir() {
        audit.notice(
            None,
            "problem",
            format!("{} does not exist", config::short(&workspace.directory)),
        );
    }
    for component in RESERVED_REPO_FOLDERS {
        let target = notes.join(component);
        if enabled_file(agents, component) && target.exists() {
            audit.link(
                archive,
                &target,
                &workspace.directory.join(component),
                None,
                component,
                false,
            );
        }
    }
    if agent(agents, "claude")
        && workspace.directory.join("CLAUDE.md").is_file()
        && notes.join(".claude/CLAUDE.md").is_file()
    {
        audit.notice(None, "problem", "stale CLAUDE.md in the workspace directory: Claude would load the rules twice (delete it by hand)");
    }
    if agents.claude_memory {
        let claude = config::directory("ENGRAMMA_CLAUDE_HOME", ".claude");
        let choice = storage::read_optional(&notes.join("workspace-memory.txt"))?;
        let scopes = std::iter::once(("_workspace", workspace.directory.clone()))
            .filter(|_| manifest(&choice).next() != Some("off"))
            .chain(
                workspace
                    .repos
                    .iter()
                    .map(|repo| (repo.folder.as_str(), workspace.directory.join(&repo.folder))),
            );
        for (scope, root) in scopes {
            let target = notes.join("memory").join(scope);
            let link = memory_link(&claude, &root);
            let label = if scope == "_workspace" {
                "workspace memory".into()
            } else {
                format!("memory of {scope}")
            };
            if target.is_dir()
                || link.is_symlink()
                || fs::read_dir(&link).is_ok_and(|mut dir| dir.next().is_some())
            {
                audit.link(archive, &target, &link, None, &label, true);
            }
        }
    }
    for repo in workspace.repos {
        repository(
            &mut audit,
            archive,
            &notes,
            &repo.folder,
            &workspace.directory.join(&repo.folder),
            agents,
        )?;
    }
    Ok(audit)
}
