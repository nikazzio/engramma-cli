use crate::{
    Error, Result, agents,
    config::{self, AgentProfile},
    storage,
    style::Style,
};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

const KNOWN: &[&str] = &["boost", "caveman", "code-review-graph", "repomix"];

pub(crate) struct Selection(String);

impl Selection {
    pub(crate) fn requested(value: &str) -> Self {
        Self(value.to_owned())
    }

    pub(crate) fn load(archive_key: &str, style: &Style) -> Result<Self> {
        let file = config::root()
            .join("integration-profiles")
            .join(archive_key);
        if !file.exists() {
            return Ok(Self("all".into()));
        }
        let invalid = || {
            Error::fail(format!(
                " {} invalid integration selection in {}",
                style.error("✗"),
                file.display()
            ))
        };
        let value = fs::read_to_string(&file).map_err(|_| invalid())?;
        let value = value.strip_suffix('\n').unwrap_or(&value);
        if !value.split(',').all(|name| {
            !name.is_empty()
                && name.bytes().enumerate().all(|(index, b)| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || (index > 0 && b == b'-')
                })
        }) {
            return Err(invalid());
        }
        Ok(Self(value.to_owned()))
    }

    pub(crate) fn value(&self) -> &str {
        &self.0
    }

    pub(crate) fn includes(&self, name: &str) -> bool {
        self.0 == "all" || (self.0 != "none" && self.0.split(',').any(|entry| entry == name))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Ok,
    Missing,
    Unavailable,
}

impl Part {
    fn checked(present: bool) -> Self {
        if present { Self::Ok } else { Self::Missing }
    }

    fn marker(self, style: &Style) -> String {
        match self {
            Self::Ok => style.ok(style.present()),
            Self::Missing => style.error(style.absent()),
            Self::Unavailable => style.dim("–"),
        }
    }
}

struct Computer {
    claude: bool,
    codex: bool,
    claude_settings: PathBuf,
    codex_home: PathBuf,
}

impl Computer {
    fn new(profile: &AgentProfile) -> Self {
        let enabled = |agent| {
            profile
                .selected
                .as_ref()
                .is_none_or(|names| names.split(',').any(|name| name == agent))
                && agents::installed(agent)
        };
        Self {
            claude: enabled("claude"),
            codex: enabled("codex"),
            claude_settings: config::directory("ENGRAMMA_CLAUDE_HOME", ".claude")
                .join("settings.json"),
            codex_home: config::directory("CODEX_HOME", ".codex"),
        }
    }

    fn claude(&self, name: &str) -> Part {
        if !self.claude {
            return Part::Unavailable;
        }
        let present = match name {
            "boost" => contains(&self.claude_settings, b"boost-hook-claude"),
            "code-review-graph" => contains(
                &config::home().join(".claude.json"),
                b"\"code-review-graph\"",
            ),
            "caveman" | "repomix" => fs::read(&self.claude_settings)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                .and_then(|settings| {
                    settings.get("enabledPlugins")?.as_object().map(|plugins| {
                        plugins.iter().any(|(key, value)| {
                            value.as_bool() == Some(true)
                                && if name == "caveman" {
                                    key.starts_with("caveman@")
                                } else {
                                    key.ends_with("@repomix")
                                }
                        })
                    })
                })
                .unwrap_or(false),
            _ => return Part::Unavailable,
        };
        Part::checked(present)
    }

    fn codex(&self, name: &str) -> Part {
        if !self.codex {
            return Part::Unavailable;
        }
        let present = match name {
            "boost" => self.codex_home.join("BOOST.md").is_file(),
            "caveman" => self.codex_home.join("caveman").is_dir(),
            "code-review-graph" => {
                fs::read(self.codex_home.join("config.toml")).is_ok_and(|bytes| {
                    bytes
                        .split(|&byte| byte == b'\n')
                        .any(|line| line.starts_with(b"[mcp_servers.code-review-graph]"))
                })
            }
            "repomix" => {
                config::home()
                    .join(".agents/skills/repomix-explorer")
                    .is_dir()
                    || self.codex_home.join("skills/repomix-explorer").is_dir()
            }
            _ => return Part::Unavailable,
        };
        Part::checked(present)
    }
}

fn contains(path: &Path, pattern: &[u8]) -> bool {
    fs::read(path).is_ok_and(|bytes| bytes.windows(pattern.len()).any(|window| window == pattern))
}

pub(crate) fn report(
    dir: &Path,
    profile: &AgentProfile,
    selection: &Selection,
    style: &Style,
) -> Result<()> {
    let file = dir.join("global/integrations.txt");
    let entries = storage::read_optional(&file)?;
    let entries: Vec<_> = entries
        .lines()
        .filter_map(|line| {
            let (tokens, hint) = line.split_once('#').unwrap_or((line, ""));
            let name = tokens.split_whitespace().next()?;
            Some((name, hint.trim_start()))
        })
        .collect();
    println!(
        "\n {}  {}",
        style.title("agent integrations"),
        style.dim(&config::short(&file))
    );
    if entries.is_empty() {
        println!("   {}", style.dim("no active integrations"));
    } else {
        println!("   {:20} {:10} {:8} codex", "", "program", "claude");
    }
    let computer = Computer::new(profile);
    let mut incomplete = false;
    for (name, hint) in &entries {
        let label = style.text(&format!("{name:20}"));
        if !selection.includes(name) {
            println!("   {label} {}", style.dim("off on this computer"));
            continue;
        }
        if !KNOWN.contains(name) {
            println!(
                "   {label} {}",
                style.dim("custom: hooks and files of the archive only")
            );
            continue;
        }
        let program = match *name {
            "boost" | "code-review-graph" => Part::checked(agents::installed(name)),
            _ => Part::Unavailable,
        };
        let claude = computer.claude(name);
        let codex = computer.codex(name);
        println!(
            "   {label} {}{:10}{}{:8}{}",
            program.marker(style),
            "",
            claude.marker(style),
            "",
            codex.marker(style)
        );
        if [program, claude, codex].contains(&Part::Missing) {
            incomplete = true;
            let hint = if hint.is_empty() {
                "see docs/agents.md to install it"
            } else {
                hint
            };
            println!("     {}", style.command(hint));
        }
    }
    let available = KNOWN
        .iter()
        .copied()
        .filter(|name| !entries.iter().any(|(entry, _)| entry == name))
        .collect::<Vec<_>>();
    if !available.is_empty() {
        println!(
            "\n {}",
            style.dim(&format!("available, not active: {}", available.join(", ")))
        );
    }
    println!(
        "\n   {} {}{} {}",
        style.ok(style.present()),
        style.dim("ok   "),
        style.error(style.absent()),
        style.dim(if style.ascii_icons() {
            "missing   - not applicable or agent not installed"
        } else {
            "missing   – not applicable or agent not installed"
        })
    );
    if incomplete {
        Err(Error::fail(""))
    } else {
        Ok(())
    }
}
