use crate::{
    Error, Result, archive,
    config::{self, AgentProfile, Config, Workspace},
    mise::Mise,
    profile::ComputerProfile,
    storage,
    style::Style,
};
use std::path::{Path, PathBuf};

struct Area {
    name: String,
    config: PathBuf,
    directory: PathBuf,
    requirements: PathBuf,
}

#[derive(Default)]
struct Inventory {
    installed: usize,
    missing: usize,
    directories: Vec<(PathBuf, Vec<String>)>,
    tool_names: Vec<String>,
    hints: Vec<(String, String)>,
}

impl Inventory {
    fn include_mise(&mut self, area: &Area, name: String, version: &str) {
        self.missing += 1;
        let version = format!("{name}@{version}");
        self.tool_names.push(name);
        if let Some((_, commands)) = self
            .directories
            .iter_mut()
            .find(|(path, _)| path == &area.directory)
        {
            commands.push(version);
        } else {
            self.directories
                .push((area.directory.clone(), vec![version]));
        }
    }

    fn show_hints(&self, style: &Style) {
        for (hint, program) in &self.hints {
            println!(
                "   {}  {}",
                style.command(hint),
                style.dim(&format!("(install {program}, outside mise)"))
            );
        }
    }
}

fn row(style: &Style, marker: String, name: &str, description: &str) {
    println!(
        "   {marker} {} {}",
        style.text(&format!("{name:20}")),
        style.dim(description)
    );
}

fn inspect(
    area: &Area,
    mise: &Mise,
    agents: &AgentProfile,
    style: &Style,
    show: bool,
    inventory: &mut Inventory,
) -> Result<()> {
    if show {
        println!(
            "\n {}  {}",
            style.repo(&area.name),
            style.dim(&config::short(&area.config))
        );
    }
    let mut declared = false;
    if area.config.is_file() {
        let tools = mise.list(&area.config, &area.directory).map_err(|_| {
            Error::fail(format!(
                " {} {}: cannot read the mise programs for {}",
                style.error(style.error_icon()),
                area.name,
                style.file(&config::short(&area.config))
            ))
        })?;
        for tool in tools {
            declared = true;
            if tool.installed {
                inventory.installed += 1;
                if show {
                    row(style, style.ok(style.present()), &tool.name, &tool.version);
                }
            } else {
                if show {
                    row(
                        style,
                        style.error(style.absent()),
                        &tool.name,
                        &format!("{} · to install", tool.version),
                    );
                }
                inventory.include_mise(area, tool.name, &tool.version);
            }
        }
    }
    if area.requirements.is_file() {
        let entries = storage::read_optional(&area.requirements)?;
        let mut metadata = std::collections::BTreeMap::new();
        for line in entries.lines() {
            let (entry, hint) = line.split_once('#').unwrap_or((line, ""));
            let mut fields = entry.split_whitespace();
            let Some(name) = fields.next() else {
                continue;
            };
            if area.name == "global"
                && matches!(name, "claude" | "codex" | "copilot")
                && agents
                    .selected
                    .as_ref()
                    .is_some_and(|agents| !agents.split(',').any(|agent| agent == name))
            {
                continue;
            }
            let (optional, hint) = *metadata
                .entry(name)
                .or_insert((fields.next() == Some("optional"), hint.trim_start()));
            declared = true;
            if mise.has_program(name) {
                inventory.installed += 1;
                if show {
                    row(style, style.ok(style.present()), name, "requires.txt");
                }
            } else if optional {
                if show {
                    row(
                        style,
                        style.dim(style.absent()),
                        name,
                        "requires.txt · optional",
                    );
                }
            } else {
                inventory.missing += 1;
                if show {
                    row(
                        style,
                        style.error(style.absent()),
                        name,
                        "requires.txt · to install",
                    );
                }
                let hint = if area.name == "global" && !hint.is_empty() {
                    hint.to_owned()
                } else {
                    format!("install {name} by hand")
                };
                inventory.hints.push((hint, name.to_owned()));
            }
        }
    }
    if show && !declared {
        println!("   {}", style.dim("no programs declared"));
    }
    Ok(())
}

fn areas(dir: &Path, names: &[&str], config: &Config) -> Result<Vec<Area>> {
    let mut result = Vec::new();
    if names.is_empty() || names == ["global"] {
        result.push(Area {
            name: "global".into(),
            config: dir.join("global/mise/config.toml"),
            directory: config::home(),
            requirements: dir.join("global/requires.txt"),
        });
    } else if names.contains(&"global") {
        return Err(Error::usage(
            "tools",
            "global must be used alone: eng tools global",
        ));
    }
    if names == ["global"] {
        return Ok(result);
    }
    let paths = config::workspace_paths()?;
    let available = archive::workspaces(dir)?;
    let workspaces = if names.is_empty() {
        available.iter().map(String::as_str).collect::<Vec<_>>()
    } else {
        names.to_vec()
    };
    for name in workspaces {
        let manifest = dir.join("workspaces").join(name);
        if !names.is_empty() && (!archive::valid_workspace(name) || !manifest.is_dir()) {
            let available = if available.is_empty() {
                "none".into()
            } else {
                available.join(" ")
            };
            return Err(Error::usage(
                "tools",
                format!("Unknown workspace: '{name}' (available: {available})"),
            ));
        }
        let directory = Workspace::directory(&manifest, name, config, &paths)?;
        let present = directory.is_dir();
        if names.is_empty() && !present {
            continue;
        }
        result.push(Area {
            name: name.into(),
            config: manifest.join("mise.toml"),
            requirements: manifest.join("requires.txt"),
            directory: if present { directory } else { manifest },
        });
    }
    Ok(result)
}

pub(crate) fn run(dir: &Path, args: &[&str], config: &Config, style: &Style) -> Result<()> {
    let install = args.first() == Some(&"install");
    let is_dry = |word: &&str| matches!(*word, "-n" | "--dry-run");
    let dry = args.iter().any(is_dry);
    if dry && !install {
        return Err(Error::usage("tools", "--dry-run works with tools install"));
    }
    let names = args
        .iter()
        .copied()
        .skip(usize::from(install))
        .filter(|word| !is_dry(word))
        .collect::<Vec<_>>();
    let names = names.as_slice();
    let profile = ComputerProfile::load(dir, config, style)?;
    let areas = areas(dir, names, config)?;
    let Some(mise) = Mise::load() else {
        eprintln!(
            " {} mise not installed: it is needed for the programs and versions of each workspace",
            style.error(style.error_icon())
        );
        println!(
            "   {} {}",
            style.dim("then:"),
            style.command("curl https://mise.run | sh")
        );
        return Err(Error::fail(""));
    };
    let mut inventory = Inventory::default();
    let mut failed = false;
    for area in &areas {
        if let Err(error) = inspect(
            area,
            &mise,
            &profile.agents,
            style,
            !install,
            &mut inventory,
        ) {
            eprintln!("{}", error.message);
            failed = true;
        }
    }
    if failed {
        return Err(Error::fail(""));
    }
    if !install {
        println!(
            "\n {}",
            style.bold(&format!(
                "{} installed · {} missing",
                inventory.installed, inventory.missing
            ))
        );
        if !inventory.tool_names.is_empty() {
            println!(
                "   {}  {}",
                style.command("eng tools install"),
                style.dim(&format!(
                    "install with mise: {}",
                    inventory.tool_names.join(", ")
                ))
            );
        }
        inventory.show_hints(style);
        return if inventory.missing == 0 {
            Ok(())
        } else {
            Err(Error::fail(""))
        };
    }
    if inventory.directories.is_empty() {
        println!(" {}", style.dim("nothing to install with mise"));
    }
    if dry {
        for (directory, versions) in &inventory.directories {
            println!(
                " would install with mise in {}: {}",
                config::short(directory),
                versions.join(" ")
            );
        }
        if !inventory.hints.is_empty() {
            println!(" {} to install by hand:", inventory.hints.len());
            inventory.show_hints(style);
        }
        println!(" Nothing changed.");
        return Ok(());
    }
    for (directory, versions) in &inventory.directories {
        if mise.install(directory, versions).is_ok() {
            println!(
                " {} installed with mise: {}",
                style.ok(style.ok_icon()),
                versions.join(" ")
            );
        } else {
            eprintln!(
                " {} mise install {} failed",
                style.error(style.error_icon()),
                versions.join(" ")
            );
            failed = true;
        }
    }
    if !inventory.hints.is_empty() {
        println!(" {} to install by hand:", inventory.hints.len());
        inventory.show_hints(style);
        failed = true;
    }
    if failed { Err(Error::fail("")) } else { Ok(()) }
}
