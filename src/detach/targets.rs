use super::links::Detacher;
use crate::{
    Error, Result, config,
    config::Workspace,
    global_settings::Homes,
    link_install,
    project_destinations::memory_link,
    storage,
    workspace_checks::{Mode, Notice, Status, files, manifest},
    workspace_edit::RESERVED_REPO_FOLDERS,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Folders of this computer with the skills of each agent.
pub(super) fn skill_folders() -> [(&'static str, PathBuf); 3] {
    let claude = config::directory("ENGRAMMA_CLAUDE_HOME", ".claude");
    let copilot = config::directory("COPILOT_HOME", ".copilot");
    [
        ("claude", claude.join("skills")),
        ("codex", config::home().join(".agents/skills")),
        ("copilot", copilot.join("skills")),
    ]
}

/// A folder of `repos.txt` has to be a direct child of the workspace.
pub(super) fn check_folder(folder: &str) -> Result<()> {
    if folder.contains('/') || matches!(folder, ".." | "." | ".git") {
        return Err(Error::fail(format!("invalid repo directory: {folder}")));
    }
    Ok(())
}

impl Detacher<'_> {
    pub(super) fn workspace(&mut self, name: &str, workspace: &Workspace) -> Result<()> {
        let notes = self.archive.join("workspaces").join(name);
        let root = &workspace.directory;
        let claude = config::directory("ENGRAMMA_CLAUDE_HOME", ".claude");
        let notes_start = self.audit.items.len();
        link_install::retire_workspace_rules(
            &mut self.audit,
            &root.join("CLAUDE.local.md"),
            &notes.join("AGENTS.md"),
        )?;
        for entry in RESERVED_REPO_FOLDERS {
            self.link(&root.join(entry), entry, Some(&notes.join(entry)), None)?;
        }
        for item in &mut self.audit.items[notes_start..] {
            item.section = Some("notes");
        }
        let memory_start = self.audit.items.len();
        self.link(
            &memory_link(&claude, root),
            "workspace memory",
            Some(&notes.join("memory/_workspace")),
            None,
        )?;
        for repo in &workspace.repos {
            let path = root.join(&repo.folder);
            self.link(
                &memory_link(&claude, &path),
                &format!("memory of {}", repo.folder),
                Some(&notes.join("memory").join(&repo.folder)),
                None,
            )?;
            if path.join(".git").exists() {
                self.repository(&path, &notes, &repo.folder)?;
            }
        }
        for item in &mut self.audit.items[memory_start..] {
            if item.repo.is_none() {
                item.section = Some("Claude memory");
            }
        }
        Ok(())
    }

    /// Detaches the personal files inside a checkout.
    fn repository(&mut self, path: &Path, notes: &Path, folder: &str) -> Result<()> {
        let start = self.audit.items.len();
        self.note(path, notes, folder)?;
        for (file, label) in [
            (".engramma-notes.md", "personal note for agents"),
            (".engramma-workspace.md", "workspace rules"),
        ] {
            self.link(&path.join(file), label, None, Some(path))?;
        }
        for root in [".agents", ".claude"] {
            self.repo_skills(path, &notes.join("skills").join(folder), root)?;
        }
        for file in files(&notes.join("repo-files").join(folder)) {
            if let Some(name) = file.file_name()
                && file.exists()
            {
                let label = name.to_string_lossy();
                self.link(&path.join(name), &label, Some(&file), Some(path))?;
            }
        }
        for item in &mut self.audit.items[start..] {
            item.repo = Some(folder.to_owned());
        }
        if self.audit.stopped() {
            return Ok(());
        }
        let changes = &self.audit.items[start..];
        let status = if changes.iter().any(|item| item.status == Status::Problem) {
            Status::Error
        } else if self.audit.mode == Mode::Dry && !changes.is_empty() {
            Status::Planned
        } else {
            Status::Fine
        };
        self.audit.repos.push(Notice::new(Some(folder), status, ""));
        Ok(())
    }

    pub(super) fn shared(&mut self) -> Result<()> {
        for (_, folder) in skill_folders() {
            self.skills(&folder, "")?;
        }
        self.shared_links(|_, _, _| true)
    }

    /// Detaches the chosen rows of `shared/links.txt`.
    pub(super) fn shared_links(
        &mut self,
        chosen: impl Fn(&Homes, &str, &Path) -> bool,
    ) -> Result<()> {
        let homes = Homes::load();
        let rows = storage::read_optional(&self.archive.join("shared/links.txt"))?;
        for row in manifest(&rows) {
            let mut fields = row.split_whitespace();
            if let (Some(source), Some(target)) = (fields.next(), fields.next())
                && let Some(local) = homes.expand(target)
                && chosen(&homes, source, &local)
            {
                self.link(&local, source, None, None)?;
            }
        }
        Ok(())
    }

    /// Detaches every memory still linked, also of projects that left their workspace.
    pub(super) fn previous_memories(&mut self) -> Result<()> {
        let claude = config::directory("ENGRAMMA_CLAUDE_HOME", ".claude");
        let workspaces = self.archive.join("workspaces");
        let mut memories: Vec<_> = files(&claude.join("projects"))
            .into_iter()
            .map(|project| project.join("memory"))
            .collect();
        memories.sort_unstable_by(|a, b| a.as_os_str().cmp(b.as_os_str()));
        for memory in memories {
            let managed = fs::read_link(&memory).is_ok_and(|target| {
                target.strip_prefix(&workspaces).is_ok_and(|relative| {
                    let mut fields = relative.components();
                    fields.next().is_some()
                        && fields
                            .next()
                            .is_some_and(|part| part.as_os_str() == "memory")
                        && fields.next().is_some()
                })
            });
            if managed {
                let label = format!("Claude memory in {}", config::short(&memory));
                self.link(&memory, &label, None, None)?;
            }
        }
        Ok(())
    }

    pub(super) fn detach_commands(&mut self) -> Result<()> {
        let executable = std::env::current_exe()?;
        let home = config::home();
        let data = config::directory("XDG_DATA_HOME", ".local/share");
        let mut links = vec![
            (home.join(".local/bin/eng"), executable.clone()),
            (home.join(".local/bin/engramma"), executable.clone()),
        ];
        if let Some(program) = executable
            .ancestors()
            .skip(1)
            .find(|path| path.join("completions/eng.bash").is_file())
        {
            links.extend([
                (
                    data.join("bash-completion/completions/eng"),
                    program.join("completions/eng.bash"),
                ),
                (
                    data.join("bash-completion/completions/engramma"),
                    program.join("completions/eng.bash"),
                ),
                (
                    data.join("zsh/site-functions/_eng"),
                    program.join("completions/_eng"),
                ),
            ]);
        }
        for (link, target) in links {
            if !self.keep.contains(&link)
                && fs::read_link(&link).is_ok_and(|actual| actual == target)
            {
                let shown = config::short(&link);
                if self.dry() {
                    self.notice(Status::Planned, format!("would remove {shown}"));
                } else if fs::remove_file(&link).is_ok() {
                    self.notice(Status::Done, format!("removed {shown}"));
                } else {
                    self.notice(Status::Problem, format!("cannot remove {shown}"));
                }
            }
        }
        Ok(())
    }
}
