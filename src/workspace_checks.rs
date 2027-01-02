use crate::{
    Result,
    config::{self, AgentProfile, Config, Workspace, WorkspacePaths},
    link_install, links,
    manifest::{self, Requirement},
    portability, program,
    project_destinations::{agent, enabled_file},
    repository_context,
    workspace_edit::RESERVED_REPO_FOLDERS,
    workspace_environment::{self, SshProbes},
};
use std::{
    collections::BTreeSet,
    env, fs,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

/// Who can solve a finding. Without a value it needs the user.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fix {
    Sync,
    Repair,
    Conflicts,
}

impl Fix {
    /// Command name, the same in the CLI, in JSON and in the app.
    pub(crate) fn command(self) -> &'static str {
        match self {
            Self::Sync => "sync",
            Self::Repair => "repair",
            Self::Conflicts => "conflicts",
        }
    }
}

/// What a finding says about one item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Problem,
    /// A repository row that could not be read.
    Error,
    Warning,
    Planned,
    Done,
    Fine,
    Info,
    /// Work that exists only on this computer.
    Local,
    Skipped,
    Current,
    Sync,
}

impl Status {
    /// Spelling used in JSON and in the logs.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Problem => "problem",
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Planned => "planned",
            Self::Done => "done",
            Self::Fine => "fine",
            Self::Info => "info",
            Self::Local => "local",
            Self::Skipped => "skipped",
            Self::Current => "current",
            Self::Sync => "sync",
        }
    }
}

#[derive(Clone)]
pub(crate) struct Notice {
    pub(crate) fix: Option<Fix>,
    /// Archive and computer versions of the same file.
    pub(crate) conflicts: Vec<(PathBuf, PathBuf)>,
    pub(crate) missing_checkout: bool,
    pub(crate) memory_index: bool,
    pub(crate) section: Option<&'static str>,
    pub(crate) area: Option<Area>,
    pub(crate) repo: Option<String>,
    pub(crate) status: Status,
    pub(crate) message: String,
    disclosure: Disclosure,
    pub(crate) suggestion: Option<String>,
    /// The suggestion is one command that the user can copy and run as it is.
    pub(crate) runnable: bool,
    /// Command from `[requires]`. It can hold private details, so JSON and logs leave it out.
    pub(crate) by_hand: Option<String>,
    /// Branch that a checkout moves to, or has moved to.
    pub(crate) switched: Option<String>,
    /// Endpoints for showing the changed files in a sync report.
    pub(crate) comparison: Option<(String, String)>,
    /// Workspace, or `shared`, that lists the program or holds the archive files.
    pub(crate) owner: Option<String>,
}

/// Part of this computer that a finding belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Area {
    Program,
    Tools,
    Claude,
    Codex,
    Copilot,
}

impl Area {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Program => "engramma",
            Self::Tools => "tools",
            Self::Claude => "claude code",
            Self::Codex => "codex",
            Self::Copilot => "copilot",
        }
    }
}

#[derive(Clone)]
enum Disclosure {
    Full,
    Redacted(String),
    Hidden,
    // Check JSON includes the broken reference so a caller can locate it.
    ContextReference,
}

impl Notice {
    pub(crate) fn new(repo: Option<&str>, status: Status, message: impl Into<String>) -> Self {
        Self {
            missing_checkout: false,
            memory_index: false,
            fix: None,
            conflicts: Vec::new(),
            section: None,
            area: None,
            repo: repo.map(str::to_owned),
            status,
            message: message.into(),
            disclosure: Disclosure::Full,
            suggestion: None,
            runnable: false,
            by_hand: None,
            switched: None,
            comparison: None,
            owner: None,
        }
    }

    /// Suggests one command that runs as it is.
    pub(crate) fn suggest_command(&mut self, command: impl Into<String>) {
        self.suggestion = Some(command.into());
        self.runnable = true;
    }

    /// The suggestion for JSON. That of a private notice comes from the archive too.
    pub(crate) fn public_suggestion(&self) -> Option<&str> {
        let private = matches!(
            self.disclosure,
            Disclosure::Redacted(_) | Disclosure::Hidden
        );
        self.suggestion.as_deref().filter(|_| !private)
    }

    pub(crate) fn public_message(&self) -> Option<&str> {
        match &self.disclosure {
            Disclosure::Full => Some(&self.message),
            Disclosure::Redacted(text) => Some(text),
            Disclosure::Hidden => None,
            Disclosure::ContextReference => Some("broken context reference"),
        }
    }

    pub(crate) fn check_message(&self) -> Option<&str> {
        match self.disclosure {
            Disclosure::ContextReference => Some(&self.message),
            _ => self.public_message(),
        }
    }

    pub(crate) fn is_public(&self) -> bool {
        matches!(self.disclosure, Disclosure::Full)
    }

    const NO_UPSTREAM: &'static str =
        "no remote branch configured for engramma: automatic update not available";
    pub(crate) fn no_upstream() -> Self {
        Self::new(None, Status::Info, Self::NO_UPSTREAM)
    }

    pub(crate) fn missing_upstream(&self) -> bool {
        self.status == Status::Info && self.message == Self::NO_UPSTREAM
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Check,
    Dry,
    Apply,
}

/// The display name can also be a valid workspace name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuditScope {
    Workspace,
    Computer,
    Archive,
    Programs,
    Destinations,
    /// The finished branches deleted after the last workspace.
    Branches,
    Detach,
}

pub(crate) struct Audit {
    pub(crate) scope: AuditScope,
    pub(crate) mode: Mode,
    pub(crate) name: String,
    pub(crate) directory: PathBuf,
    pub(crate) items: Vec<Notice>,
    pub(crate) repos: Vec<Notice>,
    pub(crate) memory: Vec<crate::memory_inventory::Observation>,
}

impl Audit {
    pub(crate) fn notice(
        &mut self,
        repo: Option<&str>,
        status: Status,
        message: impl Into<String>,
    ) {
        self.items.push(Notice::new(repo, status, message));
    }

    /// A checkout that goes to another branch.
    pub(crate) fn switched(
        &mut self,
        repo: Option<&str>,
        status: Status,
        message: String,
        branch: &str,
    ) {
        let mut item = Notice::new(repo, status, message);
        item.switched = Some(branch.into());
        self.items.push(item);
    }

    pub(crate) fn blocked_checkout(&mut self, repo: &str, blocked: &crate::checkout::Blocked) {
        let mut item = Notice::new(Some(repo), Status::Problem, blocked.message());
        item.fix = blocked.repairable().then_some(Fix::Repair);
        item.suggestion = Some(blocked.suggestion(&self.name, repo));
        self.items.push(item.clone());
        if self.mode == Mode::Check {
            item.status = Status::Error;
            self.repos.push(item);
        }
    }

    /// Name to use after `eng sync` and `eng conflicts`.
    pub(crate) fn target(&self) -> &str {
        if self.scope == AuditScope::Computer {
            "shared"
        } else {
            &self.name
        }
    }

    pub(crate) fn conflict(
        &mut self,
        repo: Option<&str>,
        message: impl Into<String>,
        files: Vec<(PathBuf, PathBuf)>,
    ) {
        let mut item = Notice::new(repo, Status::Problem, message);
        item.fix = Some(Fix::Conflicts);
        item.suggestion = Some(format!("eng conflicts {}", self.target()));
        item.conflicts = files;
        self.items.push(item);
    }

    /// A problem that `eng sync` solves for this workspace.
    pub(crate) fn sync_solves(&mut self, repo: Option<&str>, message: impl Into<String>) {
        let mut item = Notice::new(repo, Status::Problem, message);
        item.fix = Some(Fix::Sync);
        item.suggestion = Some(repo.map_or_else(
            || format!("eng sync {}", self.target()),
            |repo| format!("eng sync {} --repo {repo}", self.name),
        ));
        self.items.push(item);
    }

    /// New commits that `eng sync` receives. Nothing is wrong on this computer.
    pub(crate) fn sync_updates(&mut self, repo: Option<&str>, message: impl Into<String>) {
        self.sync_solves(repo, message);
        if let Some(item) = self.items.last_mut() {
            item.status = Status::Planned;
        }
    }

    pub(crate) fn mark_area(&mut self, start: usize, area: Area) {
        for notice in &mut self.items[start..] {
            notice.area = Some(area);
        }
    }

    pub(crate) fn suggest(&mut self, suggestion: impl Into<String>) {
        if let Some(item) = self.items.last_mut() {
            item.suggestion = Some(suggestion.into());
        }
    }

    pub(crate) fn suggest_command(&mut self, command: impl Into<String>) {
        if let Some(item) = self.items.last_mut() {
            item.suggest_command(command);
        }
    }

    pub(crate) fn broken_reference(&mut self, message: String, suggestion: String) {
        let mut item = Notice::new(None, Status::Warning, message);
        item.disclosure = Disclosure::ContextReference;
        item.suggestion = Some(suggestion);
        self.items.push(item);
    }

    pub(crate) fn private_problem(&mut self, message: String, safe_message: String) {
        self.private(None, Status::Problem, message, Some(safe_message));
    }

    pub(crate) fn private(
        &mut self,
        repo: Option<&str>,
        status: Status,
        message: String,
        safe: Option<String>,
    ) {
        let mut item = Notice::new(repo, status, message);
        item.disclosure = safe.map_or(Disclosure::Hidden, Disclosure::Redacted);
        self.items.push(item);
    }

    pub(crate) fn stopped(&self) -> bool {
        self.mode == Mode::Apply && crate::cancellation::interrupted()
    }

    pub(crate) fn link(
        &mut self,
        archive: &Path,
        target: &Path,
        link: &Path,
        repo: Option<&str>,
        label: &str,
        adopt: bool,
    ) {
        let _timer = crate::timing::phase("Filesystem links");
        if self.stopped() {
            return;
        }
        match links::inspect(archive, target, link) {
            Ok(state) => {
                let replaceable = match &state {
                    links::State::Missing | links::State::Orphan | links::State::IdenticalFile => {
                        true
                    }
                    links::State::Directory {
                        new_files,
                        different,
                    } => different.is_empty() && (adopt || *new_files == 0),
                    _ => false,
                };
                if self.stopped() {
                    return;
                }
                if replaceable && self.mode == Mode::Apply {
                    match link_install::apply(archive, target, link, &state, adopt) {
                        Ok(()) => self.notice(
                            repo,
                            Status::Done,
                            format!(
                                "{label} → symlink created ({})",
                                config::short(if target.starts_with(archive.join("shared")) {
                                    link
                                } else {
                                    target
                                })
                            ),
                        ),
                        Err(error) => self.notice(
                            repo,
                            Status::Problem,
                            format!(
                                "{label}: cannot create the link {} ({error})",
                                config::short(link)
                            ),
                        ),
                    }
                } else if replaceable && self.mode == Mode::Dry {
                    self.notice(
                        repo,
                        Status::Planned,
                        format!("{label} → symlink to {}", config::short(target)),
                    );
                } else {
                    let suggestion = match &state {
                        links::State::Checkout(Some(origin)) => link.parent().map(|parent| {
                            let name = crate::project_destinations::suggested_repo_folder(origin);
                            format!(
                                "mv {} {}, then in {} add under [repos]: \"{name}\" = \"{}\"",
                                crate::style::shell_path(link),
                                crate::style::shell_path(&parent.join(&name)),
                                config::short(
                                    &archive
                                        .join("workspaces")
                                        .join(&self.name)
                                        .join(manifest::WORKSPACE)
                                ),
                                crate::checkout::display_url(origin),
                            )
                        }),
                        _ => None,
                    };
                    let conflicts = match &state {
                        links::State::Divergent => vec![(target.to_owned(), link.to_owned())],
                        links::State::Directory { different, .. } => different
                            .iter()
                            .map(|file| (target.join(file), link.join(file)))
                            .collect(),
                        _ => Vec::new(),
                    };
                    let (ok, message) = links::describe(state, label, link, adopt);
                    if !conflicts.is_empty() {
                        self.conflict(repo, message, conflicts);
                    } else if replaceable && !ok && self.mode == Mode::Check {
                        self.sync_solves(repo, message);
                    } else {
                        self.notice(
                            repo,
                            if ok { Status::Fine } else { Status::Problem },
                            message,
                        );
                    }
                    if let Some(suggestion) = suggestion {
                        self.suggest(suggestion);
                    }
                }
            }
            Err(_) => self.notice(
                repo,
                Status::Problem,
                format!(
                    "{label}: cannot read the local destination {}",
                    config::short(link)
                ),
            ),
        }
    }
}

pub(crate) fn files(directory: &Path) -> Vec<PathBuf> {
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

fn environment(audit: &mut Audit, manifest: &manifest::Workspace) {
    let path = env::var_os("PATH");
    let git = Requirement {
        name: "git".into(),
        optional: false,
        detail: String::new(),
    };
    let declared = manifest.requires.iter();
    for entry in std::iter::once(&git).chain(declared.filter(|entry| entry.name != "git")) {
        let (command, purpose) = (entry.name.as_str(), &entry.detail);
        if program::find(command, path.as_deref()).is_some() {
            audit.notice(None, Status::Fine, command);
        } else if entry.optional {
            audit.notice(None, Status::Fine, format!("{command} missing, optional"));
        } else {
            let missing = format!("{command} not installed");
            if purpose.is_empty() {
                audit.notice(None, Status::Problem, missing);
            } else {
                audit.private_problem(format!("{missing} · {purpose}"), missing);
            }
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
    for hostname in &manifest.hosts {
        let present = contents
            .lines()
            .filter(|line| !line.starts_with('#'))
            .any(|line| {
                line.split_whitespace()
                    .skip(1)
                    .any(|field| field == hostname)
            });
        if present {
            audit.notice(None, Status::Fine, format!("{hostname} in the hosts file"));
        } else {
            audit.notice(None, Status::Problem, format!("{hostname} is not in the hosts file ({}): add 127.0.0.1 {hostname} as administrator", config::short(&hosts)));
        }
    }
}

pub(crate) fn report_lock(audit: &mut Audit, repo: Option<&str>, directory: &Path) {
    if audit.stopped() {
        return;
    }
    let file = directory.join(".git/index.lock");
    if !file.is_file() {
        return;
    }
    match (audit.mode, crate::save::stale_index_lock(directory)) {
        (_, None) => audit.notice(repo, Status::Info, format!("git is working right now ({})", config::short(&file))),
        (Mode::Check, Some(_)) => audit.sync_solves(repo, "git lock left by an interrupted operation: commit and checkout fail (eng sync removes it)"),
        (Mode::Dry, Some(_)) => audit.notice(repo, Status::Planned, format!("git lock left by an interrupted operation: would remove {}", config::short(&file))),
        (Mode::Apply, Some(_)) => {
            if audit.stopped() {
                return;
            }
            if crate::save::remove_stale_index_lock(directory) {
                audit.notice(repo, Status::Done, format!("git lock left by an interrupted operation: removed ({})", config::short(&file)));
            } else {
                audit.notice(repo, Status::Problem, format!("cannot remove {}", config::short(&file)));
            }
        }
    }
}

pub(crate) struct Inspector<'a> {
    pub(crate) archive: &'a Path,
    pub(crate) config: &'a Config,
    pub(crate) paths: &'a WorkspacePaths,
    pub(crate) agents: &'a AgentProfile,
    pub(crate) probes: &'a SshProbes,
    pub(crate) mode: Mode,
    /// Checkouts that may be another project. Nothing is read from or written to them.
    pub(crate) blocked: &'a crate::project_destinations::BlockedCheckouts,
}

impl Inspector<'_> {
    pub(crate) fn workspace(&self, name: &str, selected_repo: Option<&str>) -> Result<Audit> {
        self.workspace_with_activity(name, selected_repo, &|_, _| {})
    }

    pub(crate) fn workspace_with_activity(
        &self,
        name: &str,
        selected_repo: Option<&str>,
        activity: &dyn Fn(&str, &str),
    ) -> Result<Audit> {
        let _timer = crate::timing::phase("Workspace inspection");
        let Self {
            archive,
            config,
            paths,
            agents,
            probes,
            mode,
            blocked,
        } = *self;
        let notes = archive.join("workspaces").join(name);
        let manifest = manifest::Workspace::load(&notes)?;
        let mut workspace = Workspace {
            directory: Workspace::place(&manifest, name, config, paths),
            repos: manifest.repos.clone(),
        };
        if let Some(folder) = selected_repo {
            workspace.repos.retain(|entry| entry.folder == folder);
        }
        let mut audit = Audit {
            scope: crate::workspace_checks::AuditScope::Workspace,
            mode,
            name: name.into(),
            directory: workspace.directory.clone(),
            items: Vec::new(),
            repos: Vec::new(),
            memory: Vec::new(),
        };
        // Their archive files stay registered, so only the checkout is left out.
        let registered = workspace
            .repos
            .iter()
            .map(|repo| repo.folder.clone())
            .collect::<Vec<_>>();
        workspace.repos.retain(|repo| {
            let Some(blocked) = blocked.get(&format!("{name}/{}", repo.folder)) else {
                return true;
            };
            if mode == Mode::Check {
                audit.blocked_checkout(&repo.folder, blocked);
            }
            false
        });
        let blocked_items = audit.items.len();
        let mut reported = 0;
        let mut stage = |task: &str, audit: &Audit| {
            for item in &audit.items[reported..] {
                let detail = item.public_message().unwrap_or_default();
                activity(task, detail);
            }
            reported = audit.items.len();
            activity(task, "");
        };
        let section = |audit: &mut Audit, start: usize, title| {
            for item in &mut audit.items[start..] {
                item.section = Some(title);
            }
        };
        stage("environment", &audit);
        if mode == Mode::Check {
            for key in &manifest.unknown {
                audit.notice(None, Status::Warning, key);
            }
        }
        environment(&mut audit, &manifest);
        workspace_environment::node(&mut audit, &workspace.repos)?;
        probes.report(&mut audit, &workspace.repos);
        section(&mut audit, blocked_items, "environment");
        stage("notes", &audit);
        if audit.stopped() {
            return Ok(audit);
        }
        let notes_start = audit.items.len();
        if selected_repo.is_none() {
            if !workspace.directory.is_dir() {
                let path = config::short(&workspace.directory);
                match mode {
                    Mode::Check => audit.sync_solves(None, format!("{path} does not exist")),
                    Mode::Dry => audit.notice(None, Status::Planned, format!("mkdir {path}")),
                    Mode::Apply if audit.stopped() => return Ok(audit),
                    Mode::Apply => match fs::create_dir_all(&workspace.directory) {
                        Ok(()) => audit.notice(None, Status::Done, format!("mkdir {path}")),
                        Err(_) => {
                            audit.notice(None, Status::Problem, format!("cannot create {path}"));
                            section(&mut audit, notes_start, "notes");
                            return Ok(audit);
                        }
                    },
                }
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
            // Claude can skip relative imports across symlinks. Expose the same
            // source directly, without copying rules or replacing a personal file.
            let local = workspace.directory.join("CLAUDE.local.md");
            let rules = notes.join("AGENTS.md");
            if crate::project_destinations::workspace_rules_for_claude(agents, &notes) {
                if local.symlink_metadata().is_ok()
                    && !fs::read_link(&local).is_ok_and(|p| p == rules)
                {
                    audit.notice(None, Status::Problem, "CLAUDE.local.md already exists: left untouched; Claude may miss the workspace rules");
                } else {
                    audit.link(
                        archive,
                        &rules,
                        &local,
                        None,
                        "workspace Claude rules",
                        false,
                    );
                }
            } else if fs::read_link(&local).is_ok_and(|p| p == rules) {
                crate::link_install::retire_workspace_rules(&mut audit, &local, &rules)?;
            }
            if agent(agents, "claude")
                && workspace.directory.join("CLAUDE.md").is_file()
                && notes.join(".claude/CLAUDE.md").is_file()
            {
                audit.notice(None, Status::Problem, "stale CLAUDE.md in the workspace directory: Claude would load the rules twice (delete it by hand)");
            }
        }
        section(&mut audit, notes_start, "notes");
        stage("Claude memory", &audit);
        if audit.stopped() {
            return Ok(audit);
        }
        let memory_start = audit.items.len();
        let memory = notes.join("memory");
        if selected_repo.is_none() {
            if manifest.claude_memory {
                crate::memory_inventory::scope(
                    &mut audit,
                    archive,
                    &memory.join("_workspace"),
                    &workspace.directory,
                    "_workspace",
                    agents.claude_memory,
                );
            }
            let registered = std::iter::once("_workspace")
                .chain(registered.iter().map(String::as_str))
                .collect();
            crate::memory_inventory::unregistered(&mut audit, &memory, &registered);
        }
        for repo in &workspace.repos {
            if audit.stopped() {
                break;
            }
            crate::memory_inventory::scope(
                &mut audit,
                archive,
                &memory.join(&repo.folder),
                &workspace.directory.join(&repo.folder),
                &repo.folder,
                agents.claude_memory,
            );
        }
        section(&mut audit, memory_start, "Claude memory");
        stage("context health", &audit);
        if audit.stopped() {
            return Ok(audit);
        }
        let context_start = audit.items.len();
        let mut codex = portability::CodexLimit::load(agents);
        if selected_repo.is_none() {
            portability::report(
                &mut audit,
                archive,
                std::slice::from_ref(&notes),
                &BTreeSet::new(),
            )?;
            codex.report(
                &mut audit,
                None,
                &notes.join("AGENTS.md"),
                "workspace AGENTS.md",
            );
        }
        for repo in &workspace.repos {
            if audit.stopped() {
                section(&mut audit, context_start, "context health");
                return Ok(audit);
            }
            stage(&repo.folder, &audit);
            let checkout = workspace.directory.join(&repo.folder);
            repository_context::inspect(
                &mut audit,
                archive,
                &notes,
                &repo.folder,
                &checkout,
                agents,
            )?;
            if let Some(file) = ["AGENTS.override.md", "AGENTS.md", "CLAUDE.md"]
                .into_iter()
                .find(|file| checkout.join(file).is_file())
            {
                codex.report(&mut audit, Some(&repo.folder), &checkout.join(file), file);
            }
        }
        if audit.stopped() {
            section(&mut audit, context_start, "context health");
            return Ok(audit);
        }
        stage("context health", &audit);
        crate::context_health::report(
            &mut audit,
            archive,
            &notes,
            &workspace.repos,
            agents,
            config,
            selected_repo,
        );
        section(&mut audit, context_start, "context health");
        stage("context health", &audit);
        Ok(audit)
    }
}
