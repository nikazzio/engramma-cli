//! Programs that the archive lists and mise installs. Check reports the missing
//! ones and sync installs them. Everything outside mise is only reported.
use crate::{
    Error, Result, archive,
    cancellation::Cancellation,
    config::{self, Config, Workspace},
    log::RunLog,
    mise::{Mise, Tool},
    style::Style,
    workspace_checks::{Audit, AuditScope, Fix, Mode, Notice, Status},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

pub(crate) const MISE_INSTALL: &str = "curl https://mise.run | sh";
pub(crate) const SHARED: &str = "shared";

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Program {
    name: String,
    version: String,
}

impl Program {
    fn request(&self) -> String {
        format!("{}@{}", self.name, self.version)
    }

    fn label(&self) -> String {
        format!("{} {}", self.name, self.version)
    }
}

/// One mise file of the archive.
pub(crate) struct List {
    /// Workspace name. None for the list shared by every computer.
    workspace: Option<String>,
    file: PathBuf,
    /// Where mise reads the list together with the settings of the user.
    directory: PathBuf,
}

impl List {
    pub(crate) fn shared(archive: &Path) -> Self {
        let file = archive.join("shared/mise/config.toml");
        // Before its link exists mise reads the list from the archive.
        let directory = if shared_link(&file) {
            config::home()
        } else {
            archive.join("shared")
        };
        Self {
            workspace: None,
            file,
            directory,
        }
    }

    pub(crate) fn workspace(archive: &Path, name: &str, directory: &Path) -> Self {
        let notes = archive.join("workspaces").join(name);
        let file = notes.join("mise.toml");
        let linked = same_file(&directory.join("mise.toml"), &file);
        Self {
            workspace: Some(name.into()),
            directory: if linked { directory.into() } else { notes },
            file,
        }
    }

    fn area(&self) -> &str {
        self.workspace.as_deref().unwrap_or(SHARED)
    }

    fn read(&self, mise: &Mise) -> Result<Vec<Tool>> {
        if self.file.is_file() {
            mise.list(&self.file, &self.directory)
        } else {
            Ok(Vec::new())
        }
    }

    pub(crate) fn missing(&self, mise: &Mise) -> Result<Vec<Program>> {
        Ok(self
            .read(mise)?
            .into_iter()
            .filter(|tool| !tool.installed)
            .map(|tool| Program {
                name: tool.name,
                version: tool.version,
            })
            .collect())
    }
}

fn same_file(link: &Path, file: &Path) -> bool {
    file.canonicalize()
        .is_ok_and(|file| link.canonicalize().is_ok_and(|link| link == file))
}

fn shared_link(file: &Path) -> bool {
    let root = config::directory("XDG_CONFIG_HOME", ".config").join("mise");
    let fragments = std::fs::read_dir(root.join("conf.d"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path());
    std::iter::once(root.join("config.toml"))
        .chain(fragments)
        .any(|link| same_file(&link, file))
}

/// Findings of the lists and the programs that a sync would install.
pub(crate) struct Inventory {
    pub(crate) audit: Audit,
    lists: Vec<(List, Vec<Program>)>,
}

impl Inventory {
    /// The shared list and those of the workspaces with a folder on this computer.
    pub(crate) fn everything(archive: &Path, config: &Config, mode: Mode) -> Result<Self> {
        let paths = config::workspace_paths()?;
        let mut lists = vec![List::shared(archive)];
        let mut unreadable = Vec::new();
        for name in archive::workspaces(archive)? {
            let notes = archive.join("workspaces").join(&name);
            match Workspace::directory(&notes, &name, config, &paths) {
                Ok(directory) if directory.is_dir() => {
                    lists.push(List::workspace(archive, &name, &directory));
                }
                Ok(_) => {}
                Err(error) => unreadable.push(error.message),
            }
        }
        let mut inventory = Self::new(archive, lists, mode, false);
        for message in unreadable {
            inventory.audit.notice(None, Status::Problem, message);
        }
        Ok(inventory)
    }

    /// `computer` says that the findings of this computer already cover mise.
    pub(crate) fn new(archive: &Path, lists: Vec<List>, mode: Mode, computer: bool) -> Self {
        let mut inventory = Self {
            audit: Audit {
                scope: AuditScope::Programs,
                mode,
                name: "programs".into(),
                directory: archive.into(),
                items: Vec::new(),
                repos: Vec::new(),
                memory: Vec::new(),
            },
            lists: Vec::new(),
        };
        let lists = lists
            .into_iter()
            .filter(|list| list.file.is_file())
            .collect::<Vec<_>>();
        if lists.is_empty() {
            return inventory;
        }
        let Some(mise) = Mise::load() else {
            if !computer {
                inventory.audit.notice(
                    None,
                    Status::Problem,
                    "mise not installed: it installs the programs of the archive",
                );
                inventory.audit.suggest_command(MISE_INSTALL);
            }
            return inventory;
        };
        for list in lists {
            match list.read(&mise) {
                Ok(tools) => {
                    let mut missing = Vec::new();
                    for tool in tools {
                        let installed = tool.installed;
                        let program = Program {
                            name: tool.name,
                            version: tool.version,
                        };
                        inventory.found(&list, &program, installed);
                        if !installed {
                            missing.push(program);
                        }
                    }
                    inventory.lists.push((list, missing));
                }
                Err(error) => inventory.unreadable(&list, &error.message),
            }
        }
        inventory
    }

    fn push(&mut self, list: &List, mut item: Notice) {
        item.owner = Some(list.area().into());
        self.audit.items.push(item);
    }

    fn found(&mut self, list: &List, program: &Program, installed: bool) {
        let label = program.label();
        let item = if installed {
            Notice::new(None, Status::Fine, label)
        } else {
            match self.audit.mode {
                Mode::Check => {
                    let mut item =
                        Notice::new(None, Status::Problem, format!("{label} not installed"));
                    item.fix = Some(Fix::Sync);
                    item.suggestion = Some(format!(
                        "eng sync {}",
                        list.workspace.as_deref().unwrap_or("shared")
                    ));
                    item
                }
                Mode::Dry => Notice::new(None, Status::Planned, format!("install {label}")),
                // The installation reports its own outcome.
                Mode::Apply => return,
            }
        };
        self.push(list, item);
    }

    fn unreadable(&mut self, list: &List, reason: &str) {
        let file = config::short(&list.file);
        let mut item = Notice::new(
            None,
            Status::Problem,
            format!("cannot read the programs in {file}: {reason}"),
        );
        if reason.contains("not trusted") {
            item.suggest_command(format!(
                "mise trust {}",
                crate::style::shell_path(&list.file)
            ));
        }
        self.push(list, item);
    }

    /// Programs missing for one workspace.
    pub(crate) fn of(&self, workspace: &str) -> Vec<Program> {
        self.lists
            .iter()
            .find(|(list, _)| list.workspace.as_deref() == Some(workspace))
            .map_or_else(Vec::new, |(_, programs)| programs.clone())
    }

    /// Programs to install, each one once.
    pub(crate) fn missing(&self) -> Vec<Program> {
        self.lists
            .iter()
            .flat_map(|(_, programs)| programs)
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// Installs what is missing, each program once. A failed program never stops
    /// the others, a signal stops them all.
    pub(crate) fn install(&mut self, cancel: &Cancellation, progress: &dyn Fn(&str)) {
        let Some(mise) = (!self.missing().is_empty()).then(Mise::load).flatten() else {
            return;
        };
        let mut outcomes = BTreeMap::new();
        for (list, programs) in std::mem::take(&mut self.lists) {
            let new = programs
                .iter()
                .filter(|program| !outcomes.contains_key(*program))
                .cloned()
                .collect::<Vec<_>>();
            if !new.is_empty() {
                let names = new
                    .iter()
                    .map(|program| program.name.as_str())
                    .collect::<Vec<_>>();
                progress(&names.join(", "));
                outcomes.extend(install(&mise, &list, new, cancel));
            }
            for program in programs {
                let label = program.label();
                let item = match &outcomes[&program] {
                    Ok(()) => Notice::new(None, Status::Done, format!("installed {label}")),
                    Err(reason) => {
                        let mut item = Notice::new(
                            None,
                            Status::Problem,
                            format!("cannot install {label}: {reason}"),
                        );
                        item.suggestion = Some(format!("mise install {}", program.request()));
                        item
                    }
                };
                self.push(&list, item);
            }
        }
    }

    /// Leaves the installation to a later sync, without a failure.
    pub(crate) fn postpone(&mut self) {
        for item in &mut self.audit.items {
            if item.fix == Some(Fix::Sync) {
                item.status = Status::Warning;
            }
        }
    }

    pub(crate) fn failed(&self) -> bool {
        self.audit
            .items
            .iter()
            .any(|item| item.status == Status::Problem)
    }

    pub(crate) fn print(&self, style: &Style, width: usize, verbose: bool) {
        let items = self
            .audit
            .items
            .iter()
            .filter(|item| verbose || item.status != Status::Fine)
            .collect::<Vec<_>>();
        if items.is_empty() {
            return;
        }
        crate::report::section("PROGRAMS", style, width);
        let mut area = None;
        for item in items {
            if item.owner != area {
                area.clone_from(&item.owner);
                println!("   {}", style.repo(area.as_deref().unwrap_or("mise")));
            }
            crate::report::status_line("     ", &item.message, item.status, style, width, verbose);
        }
    }

    pub(crate) fn log(&self, log: &mut RunLog) {
        if !self.audit.items.is_empty() {
            crate::report::log_audit(&self.audit, log);
        }
    }
}

fn install(
    mise: &Mise,
    list: &List,
    programs: Vec<Program>,
    cancel: &Cancellation,
) -> Vec<(Program, std::result::Result<(), String>)> {
    let attempt = |programs: &[Program]| {
        let requests = programs.iter().map(Program::request).collect::<Vec<_>>();
        mise.install(&list.directory, &requests)
    };
    let mut errors = BTreeMap::new();
    let first = attempt(&programs);
    // Only the list tells what is installed: mise can also succeed without installing.
    let mut missing = list.missing(mise);
    if let [program] = programs.as_slice() {
        errors.extend(first.err().map(|reason| (program.clone(), reason)));
    } else if let Ok(left) = &missing {
        // One failure can stop the whole request.
        let mut retried = false;
        for program in programs.iter().filter(|program| left.contains(program)) {
            if cancel.stopped() {
                break;
            }
            retried = true;
            if let Err(reason) = attempt(std::slice::from_ref(program)) {
                errors.insert(program.clone(), reason);
            }
        }
        if retried {
            missing = list.missing(mise);
        }
    }
    programs
        .into_iter()
        .map(|program| {
            let outcome = match &missing {
                Ok(missing) if !missing.contains(&program) => Ok(()),
                Err(error) => Err(error.message.clone()),
                Ok(_) => Err(errors.remove(&program).unwrap_or_else(|| {
                    if cancel.stopped() {
                        "interrupted".into()
                    } else {
                        "mise did not install it".into()
                    }
                })),
            };
            (program, outcome)
        })
        .collect()
}

/// Reads the last useful line of a failed mise command.
pub(crate) fn reason(output: &[u8]) -> String {
    let text = crate::log::sanitize(&String::from_utf8_lossy(output));
    let lines = text
        .lines()
        .map(|line| line.trim().trim_start_matches("mise ERROR").trim())
        .filter(|line| {
            !line.is_empty()
                && !line.starts_with("Version:")
                && !line.starts_with("Run with --verbose")
        })
        .collect::<Vec<_>>();
    lines
        .iter()
        .find(|line| line.contains("not trusted"))
        .or(lines.last())
        .map_or_else(|| "mise failed".into(), |line| (*line).to_owned())
}

/// `shared` and `tools` never mix with other targets.
pub(crate) fn alone(command: &str, names: &[&str]) -> Result<()> {
    match names
        .iter()
        .find(|name| matches!(**name, "shared" | "tools"))
    {
        Some(name) if names.len() != 1 => Err(Error::usage(
            command,
            format!("{name} must be used alone: eng {command} {name}"),
        )),
        _ => Ok(()),
    }
}
