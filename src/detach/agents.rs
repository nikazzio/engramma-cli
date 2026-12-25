use super::{
    has_problems,
    links::Detacher,
    targets::{check_folder, skill_folders},
};
use crate::{
    Error, Result, agents, archive,
    config::{self, AgentProfile, Config, Workspace},
    link_install,
    log::RunLog,
    project_destinations, storage,
    style::Style,
    workspace_checks::{Audit, AuditScope, Mode, Notice, manifest},
};
use std::{collections::BTreeSet, fs, path::Path};

/// Detaches a shared file that this computer no longer uses. A check only reports it.
pub(crate) fn release_integration(
    audit: &mut Audit,
    archive: &Path,
    file: &Path,
    source: &Path,
    label: &str,
    integration: Option<&str>,
) -> Result<()> {
    if !file.is_absolute()
        || !source.starts_with(archive)
        || !fs::read_link(file).is_ok_and(|target| target == source)
    {
        return Ok(());
    }
    if audit.mode == Mode::Check {
        let reason = integration.map_or_else(
            || "agent disabled on this computer".to_owned(),
            |name| format!("integration {name} off on this computer"),
        );
        audit.sync_solves(
            None,
            format!("{label}: {reason}, still linked in {}", config::short(file)),
        );
        return Ok(());
    }
    let mut detacher = Detacher::new(archive, AuditScope::Detach, String::new(), audit.mode);
    detacher.link(file, label, Some(source), None)?;
    audit.items.extend(detacher.audit.items);
    Ok(())
}

/// What a new selection of agents releases on this computer.
struct Transition {
    disabled: BTreeSet<&'static str>,
    /// No agent is left: the files that every agent reads are released too.
    shared: bool,
    /// Nobody reads the context files written for Codex and Copilot any more.
    context: bool,
    memory: bool,
}

impl Transition {
    fn new(archive: &Path, previous: &AgentProfile, requested: &str, memory: bool) -> Result<Self> {
        let list = storage::read_optional(&archive.join("shared/requires.txt"))?;
        let implicit_codex = previous.selected.is_none()
            && agents::installed("codex")
            && manifest(&list).any(|line| line.split_whitespace().next() == Some("codex"));
        let before = |agent| {
            project_destinations::agent(previous, agent) || (agent == "codex" && implicit_codex)
        };
        let after = |agent| requested.split(',').any(|entry| entry == agent);
        let shared = requested == "none" && previous.selected.as_deref() != Some("none");
        Ok(Self {
            disabled: ["claude", "codex", "copilot"]
                .into_iter()
                .filter(|&agent| before(agent) && !after(agent))
                .collect(),
            shared,
            context: shared || (requested == "claude" && (before("codex") || before("copilot"))),
            memory: previous.claude_memory && !memory,
        })
    }

    fn projects(&self) -> bool {
        !self.disabled.is_empty() || self.shared || self.context
    }

    fn drops(&self, agent: &str) -> bool {
        self.disabled.contains(agent)
    }
}

impl Detacher<'_> {
    fn agent_settings(&mut self, change: &Transition) -> Result<()> {
        self.shared_links(|homes, source, local| {
            homes
                .agent(source, local)
                .is_some_and(|agent| change.drops(agent))
        })?;
        for (agent, folder) in skill_folders() {
            if change.drops(agent) {
                self.skills(&folder, &format!(" ({agent})"))?;
            }
        }
        Ok(())
    }

    fn agent_workspace(
        &mut self,
        change: &Transition,
        notes: &Path,
        work: &Workspace,
    ) -> Result<()> {
        let root = &work.directory;
        if change.drops("claude") {
            link_install::retire_workspace_rules(
                &mut self.audit,
                &root.join("CLAUDE.local.md"),
                &notes.join("AGENTS.md"),
            )?;
            self.link(
                &root.join(".claude"),
                "workspace Claude configuration",
                Some(&notes.join(".claude")),
                None,
            )?;
        }
        if change.shared {
            self.link(
                &root.join("AGENTS.md"),
                "workspace rules",
                Some(&notes.join("AGENTS.md")),
                None,
            )?;
        }
        for repo in &work.repos {
            check_folder(&repo.folder)?;
            let path = root.join(&repo.folder);
            if path.join(".git").exists() {
                self.agent_repository(change, notes, &path, &repo.folder)?;
            }
        }
        Ok(())
    }

    fn agent_repository(
        &mut self,
        change: &Transition,
        notes: &Path,
        path: &Path,
        folder: &str,
    ) -> Result<()> {
        let skills = notes.join("skills").join(folder);
        let mut entries = Vec::new();
        if change.drops("claude") {
            self.note(path, notes, folder)?;
            entries.extend([".claude", "CLAUDE.md", "CLAUDE.local.md"]);
        }
        if change.drops("codex") {
            entries.push(".codex");
        }
        if change.drops("copilot") {
            entries.push(".copilot");
        }
        if change.shared {
            entries.extend([".agents", "AGENTS.md", "AGENTS.override.md"]);
            self.repo_skills(path, &skills, ".agents")?;
        }
        if change.drops("claude") {
            self.repo_skills(path, &skills, ".claude")?;
        }
        let files = notes.join("repo-files").join(folder);
        for file in entries {
            self.link(&path.join(file), file, Some(&files.join(file)), Some(path))?;
        }
        if change.context {
            let note = notes.join("repo-notes").join(format!("{folder}.md"));
            for (file, source) in [
                (".engramma-notes.md", note),
                (".engramma-workspace.md", notes.join("AGENTS.md")),
            ] {
                self.link(&path.join(file), file, Some(&source), Some(path))?;
            }
        }
        Ok(())
    }
}

/// Turns into copies the files of the agents, and the memory, that a new selection
/// leaves out. Fails when one of them stays linked, so the selection is not saved.
pub(crate) fn profile_transition(
    archive: &Path,
    config: &Config,
    style: &Style,
    previous: &AgentProfile,
    requested: &str,
    memory: bool,
    mode: Mode,
) -> Result<Vec<Notice>> {
    let change = Transition::new(archive, previous, requested, memory)?;
    if !change.projects() && !change.memory {
        return Ok(Vec::new());
    }
    let name = "agent selection".to_owned();
    let mut detacher = Detacher::new(archive, AuditScope::Computer, name, mode);
    detacher.agent_settings(&change)?;
    if change.projects() {
        let paths = config::workspace_paths()?;
        for name in archive::workspaces(archive)? {
            let notes = archive.join("workspaces").join(&name);
            let work = Workspace::read(&notes, &name, config, &paths)?;
            detacher.agent_workspace(&change, &notes, &work)?;
        }
    }
    if change.memory {
        detacher.previous_memories()?;
    }
    if detacher.audit.stopped() || has_problems(&detacher.audit) {
        crate::report::audit(&detacher.audit, style, &mut RunLog::disabled(), false);
        return Err(Error::fail("cannot save the agent selection"));
    }
    Ok(detacher.audit.items)
}
