mod file;
mod terminal;
mod workspace;
pub(crate) use workspace::{
    Repository as ProjectRepository, Workspace, WorkspacePaths, workspace_paths,
};

use crate::{Error, Result, session, storage, style::Style};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

struct Setting {
    key: &'static str,
    default: &'static str,
    expected: &'static str,
    description: &'static str,
}

const SETTINGS: &[Setting] = &[
    Setting {
        key: "threads",
        default: "3",
        expected: "a number from 1",
        description: "repos cloned or updated at the same time",
    },
    Setting {
        key: "parallel",
        default: "true",
        expected: "true or false",
        description: "false updates one repo at a time",
    },
    Setting {
        key: "icons",
        default: "auto",
        expected: "auto, nerd, unicode or ascii",
        description: "symbols of the results; auto: unicode in a terminal, ascii elsewhere",
    },
    Setting {
        key: "theme",
        default: "auto",
        expected: "auto, mocha, light or basic",
        description: "colors; auto: mocha on truecolor terminals, basic elsewhere",
    },
    Setting {
        key: "color",
        default: "auto",
        expected: "auto, always or never",
        description: "colors; auto: only in a terminal; NO_COLOR, FORCE_COLOR and --color override it",
    },
    Setting {
        key: "density",
        default: "compact",
        expected: "compact or detailed",
        description: "detailed shows every check, as -v does",
    },
    Setting {
        key: "width",
        default: "100",
        expected: "a number from 40 to 999",
        description: "maximum width of the output lines",
    },
    Setting {
        key: "progress",
        default: "live",
        expected: "live or plain",
        description: "live: progress zone at the bottom of the terminal; plain: lines as they come",
    },
    Setting {
        key: "courier",
        default: "false",
        expected: "true or false",
        description: "show the archive courier during interactive pushes",
    },
    Setting {
        key: "layout",
        default: "auto",
        expected: "auto, compact, split or triple",
        description: "dashboard columns for navigation, changes and preview",
    },
    Setting {
        key: "prune",
        default: "ask",
        expected: "ask or never",
        description: "ask: sync asks to delete finished branches; never: it only lists them",
    },
    Setting {
        key: "fetch_timeout",
        default: "20",
        expected: "seconds, from 1",
        description: "seconds to wait for the archive remote",
    },
    Setting {
        key: "default_agents",
        default: "archive",
        expected: "archive, none, or claude, codex, copilot separated by commas",
        description: "agents of a computer without its own choice; archive: [agents] in engramma.toml",
    },
    Setting {
        key: "session_start",
        default: "off",
        expected: "off, check or update",
        description: "Claude Code hook at session start; off: no hook, check: fetch and report, update: also apply",
    },
    Setting {
        key: "workspaces_root",
        default: "~/workspace",
        expected: "an absolute path or one starting with ~/",
        description: "where the directories of the workspaces are created",
    },
    Setting {
        key: "logs_keep",
        default: "20",
        expected: "a number from 1",
        description: "how many run logs are kept",
    },
    Setting {
        key: "context_budget_bytes",
        default: "32768",
        expected: "bytes, from 1",
        description: "warning threshold in bytes for combined agent instruction files",
    },
];

impl Setting {
    /// Values that only make sense on one computer. The archive has its own list
    /// of agents.
    fn shareable(&self) -> bool {
        !matches!(
            self.key,
            "threads" | "icons" | "width" | "layout" | "session_start" | "default_agents"
        )
    }

    fn numeric(&self) -> bool {
        matches!(
            self.key,
            "threads" | "logs_keep" | "fetch_timeout" | "context_budget_bytes" | "width"
        )
    }

    fn choices(&self) -> &'static [&'static str] {
        match self.key {
            "layout" => &["auto", "compact", "split", "triple"],
            "parallel" | "courier" => &["true", "false"],
            "icons" => &["auto", "nerd", "unicode", "ascii"],
            "theme" => &["auto", "mocha", "light", "basic"],
            "color" => &["auto", "always", "never"],
            "density" => &["compact", "detailed"],
            "progress" => &["live", "plain"],
            "prune" => &["ask", "never"],
            "session_start" => &["off", "check", "update"],
            _ => &[],
        }
    }

    fn accepts(&self, value: &str) -> bool {
        match self.key {
            "threads" | "logs_keep" | "fetch_timeout" | "context_budget_bytes" => positive(value),
            "width" => {
                positive(value) && value.parse::<u16>().is_ok_and(|v| (40..=999).contains(&v))
            }
            "workspaces_root" => {
                (value.starts_with('/') || value.starts_with("~/"))
                    && value == value.trim()
                    && !value.contains(char::is_control)
            }
            "default_agents" => matches!(value, "archive" | "none") || valid_agents(value),
            _ => self.choices().contains(&value),
        }
    }

    fn verify(&self, value: Option<&str>) -> Result<()> {
        match value {
            Some(v) if !self.accepts(v) => Err(Error::usage(
                "config",
                format!(
                    "Invalid value for {}: '{v}' (expected {})",
                    self.key, self.expected
                ),
            )),
            _ => Ok(()),
        }
    }

    /// The value as TOML: a number, a boolean or a string.
    fn literal(&self, value: &str) -> toml_edit::Value {
        if self.numeric()
            && let Ok(number) = value.parse::<i64>()
        {
            number.into()
        } else if self.choices() == ["true", "false"] {
            (value == "true").into()
        } else {
            value.into()
        }
    }

    fn variable(&self) -> String {
        format!("ENGRAMMA_{}", self.key.to_ascii_uppercase())
    }
}

/// A number from 1 that TOML can hold.
fn positive(v: &str) -> bool {
    !v.starts_with('0') && v.bytes().all(|c| c.is_ascii_digit()) && v.parse::<i64>().is_ok()
}

pub(crate) fn valid_agents(value: &str) -> bool {
    let mut seen = 0;
    for name in value.split(',') {
        let bit = match name {
            "claude" => 1,
            "codex" => 2,
            "copilot" => 4,
            _ => return false,
        };
        if seen & bit != 0 {
            return false;
        }
        seen |= bit;
    }
    true
}

pub(crate) fn variable(name: &str) -> Option<String> {
    env::var(name).ok().filter(|v| !v.is_empty())
}

pub(crate) fn home() -> PathBuf {
    env::var_os("HOME").unwrap_or_default().into()
}

pub(crate) fn directory(name: &str, fallback: &str) -> PathBuf {
    env::var_os(name)
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(fallback))
}

pub(crate) fn root() -> PathBuf {
    directory("XDG_CONFIG_HOME", ".config").join("engramma")
}

pub(crate) fn short(path: &Path) -> String {
    match path.strip_prefix(home()) {
        Ok(relative) => Path::new("~").join(relative).display().to_string(),
        Err(_) => path.display().to_string(),
    }
}

/// Where a value in use comes from, by precedence.
enum Source {
    Variable(String),
    Computer,
    Shared,
    Default,
}

impl std::fmt::Display for Source {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.pad(match self {
            Self::Variable(name) => name,
            Self::Computer => "this computer",
            Self::Shared => "shared",
            Self::Default => "default",
        })
    }
}

pub(crate) struct Config {
    computer: file::Values,
    /// Values that every computer takes from the archive.
    shared: file::Values,
}

pub(crate) struct AgentProfile {
    pub(crate) selected: Option<String>,
    pub(crate) claude_memory: bool,
}

impl Config {
    pub(crate) fn workspaces_root(&self) -> PathBuf {
        let configured = self.get("workspaces_root");
        configured.strip_prefix("~/").map_or_else(
            || PathBuf::from(&configured),
            |suffix| home().join(suffix.trim_start_matches('/')),
        )
    }

    pub(crate) fn agent_profile(
        &self,
        archive: &Path,
        archive_key: &str,
        style: &Style,
    ) -> Result<AgentProfile> {
        let selected = root().join("agent-profiles").join(archive_key);
        if !selected.exists() {
            let defaults = crate::manifest::Archive::load(archive)?.agents;
            let configured = self.get("default_agents");
            return Ok(if configured == "archive" {
                AgentProfile {
                    claude_memory: defaults.as_ref().is_none_or(|agents| agents.claude_memory),
                    selected: defaults.map(|agents| agents.selected),
                }
            } else {
                let claude = configured.split(',').any(|agent| agent == "claude");
                AgentProfile {
                    claude_memory: claude && defaults.is_none_or(|agents| agents.claude_memory),
                    selected: Some(configured),
                }
            });
        }
        let invalid = |message| {
            Error::fail(format!(
                " {} {message} in {}",
                style.error("✗"),
                selected.display()
            ))
        };
        let text = fs::read_to_string(&selected)
            .map_err(|_| invalid("cannot read the agent selection"))?;
        let mut lines = text.lines();
        let line = lines
            .next()
            .filter(|_| lines.next().is_none())
            .ok_or_else(|| invalid("cannot read the agent selection"))?;
        let mut words = line.split_whitespace();
        let (Some(agents), Some(mode), None) = (words.next(), words.next(), words.next()) else {
            return Err(invalid("invalid agent selection"));
        };
        let claude = agents.split(',').any(|agent| agent == "claude");
        if !(agents == "none" || valid_agents(agents))
            || !matches!(mode, "on" | "off")
            || mode == "on" && !claude
        {
            return Err(invalid("invalid agent selection"));
        }
        Ok(AgentProfile {
            selected: Some(agents.to_owned()),
            claude_memory: mode == "on",
        })
    }

    pub(crate) fn load(explicit: Option<&str>) -> Result<Self> {
        let computer = file::computer(&storage::read_optional(&path())?);
        // Without an archive this computer has only its own values.
        let shared = crate::archive::locate(explicit)
            .ok()
            .and_then(|dir| storage::read_optional(&dir.join(crate::manifest::ARCHIVE)).ok())
            .map(|text| file::shared(&text))
            .unwrap_or_default();
        Ok(Self { computer, shared })
    }

    fn resolve(&self, s: &Setting) -> (String, Source) {
        let name = s.variable();
        if let Some(value) = variable(&name).filter(|v| s.accepts(v)) {
            return (value, Source::Variable(name));
        }
        if let Some(value) = self.computer.valid(s) {
            return (value, Source::Computer);
        }
        if let Some(value) = self.shared.valid(s).filter(|_| s.shareable()) {
            return (value, Source::Shared);
        }
        (s.default.into(), Source::Default)
    }

    pub(crate) fn get(&self, key: &str) -> String {
        SETTINGS
            .iter()
            .find(|s| s.key == key)
            .map(|s| self.resolve(s).0)
            .unwrap_or_default()
    }

    /// Whether this computer has its own value, different from a missing or invalid one.
    pub(crate) fn chosen(&self, key: &str) -> bool {
        SETTINGS
            .iter()
            .find(|s| s.key == key)
            .is_some_and(|s| !matches!(self.resolve(s).1, Source::Default))
    }

    pub(crate) fn problems(&self) -> Vec<String> {
        let mut errors = self.computer.problems(&short(&path()), |s| {
            // The next level that has a valid value.
            self.shared
                .valid(s)
                .filter(|_| s.shareable())
                .unwrap_or_else(|| s.default.into())
        });
        let shared = format!("{} of the archive", crate::manifest::ARCHIVE);
        errors.extend(self.shared.problems(&shared, |s| s.default.into()));
        for s in SETTINGS {
            let key = s.key;
            if !s.shareable() && self.shared.contains(key) {
                errors.push(format!(
                    "{key} in {shared} has no effect: each computer has its own"
                ));
            }
            let name = s.variable();
            if let Some(v) = variable(&name).filter(|v| !s.accepts(v)) {
                errors.push(format!("{name}={v} is not valid (expected {})", s.expected));
            }
        }
        errors
    }

    pub(crate) fn save_session(mode: &str, style: &Style) -> Result<String> {
        let setting = SETTINGS
            .iter()
            .find(|setting| setting.key == "session_start")
            .expect("session setting");
        Self::load(None)?.persist(setting, Some(mode), style)
    }

    fn persist(&self, s: &Setting, value: Option<&str>, style: &Style) -> Result<String> {
        let key = s.key;
        let path = path();
        let shown = short(&path);
        s.verify(value)?;
        fs::create_dir_all(root())?;
        let _lock = storage::lock(fs::File::open(root())?, 5)?;
        let original = storage::Snapshot::read(&path)?;
        let template = template();
        let updated = file::rewrite(original.text()?.unwrap_or(&template), s, value)
            .map_err(|error| Error::fail(format!("{shown}: {}", error.message)))?;
        original.publish(updated.as_bytes()).map_err(|error| {
            Error::fail(format!(
                " {} cannot write {shown}: {error}",
                style.error("✗")
            ))
        })?;
        Ok(match value {
            Some(v) => format!("{key} = {v} in {shown}"),
            None => match self.shared.valid(s).filter(|_| s.shareable()) {
                Some(shared) => format!("{key} removed from {shown}: shared value {shared}"),
                None => format!("{key} removed from {shown}: default {}", s.default),
            },
        })
    }

    /// Writes a value for every computer. It reaches them with the archive.
    fn share(
        &self,
        explicit: Option<&str>,
        s: &Setting,
        value: Option<&str>,
        style: &Style,
    ) -> Result<String> {
        let key = s.key;
        if !s.shareable() {
            return Err(Error::usage(
                "config",
                format!("{key} belongs to each computer and cannot be shared"),
            ));
        }
        s.verify(value)?;
        let archive = crate::archive::select(explicit)?;
        let _lock = crate::archive::lock(&archive)?;
        let path = archive.join(crate::manifest::ARCHIVE);
        let original = storage::Snapshot::read(&path)?;
        let shown = short(&path);
        let updated = file::share(original.text()?.unwrap_or_default(), s, value)
            .map_err(|error| Error::fail(format!("{shown}: {}", error.message)))?;
        original.publish(updated.as_bytes())?;
        let change = match value {
            Some(value) => format!("{key} = {value} shared in {shown}"),
            None => format!("{key} no longer shared in {shown}"),
        };
        let own = self
            .computer
            .valid(s)
            .map(|own| format!("\n   this computer keeps its own value: {own}"))
            .unwrap_or_default();
        Ok(format!(
            "{change}{own}\n   send it to the other computers: {}",
            style.command("eng sync shared")
        ))
    }

    fn show_selection(&self, archive: Option<&str>, style: &Style) -> Result<()> {
        let title = style.title("workstation");
        let archive = match crate::archive::select(archive) {
            Ok(archive) => archive,
            Err(error) => {
                println!(" {title}");
                println!("   archive       {}", error.message);
                return Ok(());
            }
        };
        let profile = crate::profile::ComputerProfile::load(&archive, self, style)?;
        let agents = match profile.agents.selected.as_deref() {
            Some(agents) => agents,
            None if crate::agents::implicit_codex(&archive, &profile.agents)? => "claude,codex",
            None => "claude",
        };
        let integrations = profile.active_integrations().collect::<Vec<_>>().join(", ");
        let memory = if profile.agents.claude_memory {
            "on"
        } else {
            "off"
        };
        println!(" {title}");
        println!("   archive       {}", short(&archive));
        println!("   agents        {agents}");
        println!("   Claude memory {memory}");
        println!(
            "   integrations  {}",
            if integrations.is_empty() {
                "none"
            } else {
                &integrations
            }
        );
        let workspaces = crate::archive::workspaces(&archive)?;
        let paths = workspace_paths()?;
        println!(" {}", style.title("workspace path overrides"));
        let mut found = false;
        for (workspace, path) in paths
            .iter()
            .filter(|(workspace, _)| workspaces.contains(workspace))
        {
            found = true;
            println!("   {workspace}  {}", short(path));
        }
        if !found {
            println!("   none");
        }
        Ok(())
    }

    pub(crate) fn command(
        &self,
        args: &[&str],
        style: &Style,
        archive: Option<&str>,
    ) -> Result<()> {
        let path = path();
        let shown = short(&path);
        let print_problems = |c: &Config| {
            let errors = c.problems();
            for issue in &errors {
                println!(" {} {issue}", style.warning());
            }
            errors.is_empty()
        };
        // `--shared` can stand anywhere after the action.
        let shared = matches!(args.first(), Some(&("set" | "unset"))) && args.contains(&"--shared");
        let args = args
            .iter()
            .copied()
            .filter(|word| !shared || *word != "--shared")
            .collect::<Vec<_>>();
        let (key, change) = match args.as_slice() {
            [] | ["--all"] => {
                if args == ["--all"] {
                    self.show_selection(archive, style)?;
                    println!();
                }
                println!(" {}  {}", style.title("configuration"), style.dim(&shown));
                for s in SETTINGS {
                    let (value, source) = self.resolve(s);
                    println!(
                        "   {} {} {} {}",
                        style.reference(&format!("{:<16}", s.key)),
                        style.text(&format!("{value:<14}")),
                        style.dim(&format!("{source:<14}")),
                        s.description
                    );
                }
                print_problems(self);
                return Ok(());
            }
            ["path"] => {
                println!("{}", path.display());
                return Ok(());
            }
            ["edit"] => {
                storage::create_if_missing(&path, template().as_bytes())?;
                let editor = variable("VISUAL")
                    .or_else(|| variable("EDITOR"))
                    .unwrap_or_else(|| "vi".into());
                let mut words = editor.split_whitespace();
                let program = words.next().ok_or_else(|| Error::fail("empty editor"))?;
                if !std::process::Command::new(program)
                    .args(words)
                    .arg(&path)
                    .status()?
                    .success()
                {
                    return Err(Error::fail(format!(
                        " {} the editor {program} exited with an error",
                        style.error("✗")
                    )));
                }
                if !print_problems(&Self::load(archive)?) {
                    return Err(Error::fail(""));
                }
                println!(" {} settings checked: {shown}", style.ok(style.ok_icon()));
                return Ok(());
            }
            ["get", k] => (*k, None),
            ["unset", k] => (*k, Some(None)),
            ["set", k, v] => (*k, Some(Some(*v))),
            _ => {
                return Err(Error::usage(
                    "config",
                    "Usage: eng config [--all | path | get <key> | set <key> <value> [--shared] | unset <key> [--shared] | edit]",
                ));
            }
        };
        let s = SETTINGS.iter().find(|s| s.key == key).ok_or_else(|| {
            Error::usage(
                "config",
                format!(
                    "Unknown setting: {key} (settings: {})",
                    SETTINGS.iter().map(|s| s.key).collect::<Vec<_>>().join(" ")
                ),
            )
        })?;
        let Some(value) = change else {
            println!("{}", self.resolve(s).0);
            return Ok(());
        };
        if shared {
            let message = self.share(archive, s, value, style)?;
            println!(" {} {message}", style.ok(style.ok_icon()));
            return Ok(());
        }
        let message = self.persist(s, value, style)?;
        println!(" {} {message}", style.ok(style.ok_icon()));
        if key == "session_start" {
            session::apply(&Self::load(archive)?.get(key), style)?;
        }
        let name = s.variable();
        if let Some(v) = variable(&name) {
            println!(
                " {}",
                style.dim(&format!("{name}={v} in this shell still overrides it"))
            );
        }
        Ok(())
    }
}

/// Settings of this computer.
fn path() -> PathBuf {
    root().join("config.toml")
}

pub(crate) fn completion_candidates(args: &[&str]) -> Result<()> {
    match args {
        [] => {
            for setting in SETTINGS {
                println!("{}", setting.key);
            }
        }
        [key] => {
            if let Some(setting) = SETTINGS.iter().find(|setting| setting.key == *key) {
                for choice in setting.choices() {
                    println!("{choice}");
                }
            }
        }
        _ => return Err(Error::invalid("Usage: eng --config-candidates [key]")),
    }
    Ok(())
}

pub(crate) fn template() -> String {
    let mut out = String::from(
        "# Engramma settings of this computer, in TOML. They win over the shared ones.\n# eng config shows the values in use, eng config set <key> <value> changes one,\n# eng config unset <key> goes back to the default. ENGRAMMA_<KEY> overrides a key.\n",
    );
    for s in SETTINGS {
        let line = format!("# {} = {}", s.key, s.literal(s.default));
        out.push_str(&format!(
            "{line:<34} # {} ({})\n",
            s.description, s.expected
        ));
    }
    out
}
