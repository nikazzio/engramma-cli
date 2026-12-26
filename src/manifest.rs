//! The two files that describe an archive: `engramma.toml` in its root and
//! `workspace.toml` in each workspace. Only this module knows their keys.
mod edit;
mod reader;
#[cfg(test)]
mod tests;

use crate::{
    Error, Result, archive_format, config::valid_agents,
    project_destinations::suggested_repo_folder, workspace_edit::RESERVED_REPO_FOLDERS,
};
pub(crate) use edit::{add_repository, new_workspace};
use reader::{Node, Source, Table};
use std::{
    collections::BTreeSet,
    io,
    path::{Component, Path},
};

/// File of the archive root.
pub(crate) const ARCHIVE: &str = "engramma.toml";
/// File of a workspace.
pub(crate) const WORKSPACE: &str = "workspace.toml";

/// What `engramma.toml` says, apart from the shared settings.
pub(crate) struct Archive {
    pub(crate) ignored_skills: BTreeSet<String>,
    pub(crate) agents: Option<AgentDefaults>,
    pub(crate) links: Vec<Link>,
    pub(crate) requires: Vec<Requirement>,
    pub(crate) integrations: Vec<Integration>,
    pub(crate) codex: Codex,
    /// Keys that this release does not know, each with its place.
    pub(crate) unknown: Vec<String>,
}

/// Choice for a computer that has not made its own.
pub(crate) struct AgentDefaults {
    /// Names separated by commas, or `none`.
    pub(crate) selected: String,
    pub(crate) claude_memory: bool,
}

/// A file of `shared/` used from another place of the computer.
pub(crate) struct Link {
    pub(crate) file: String,
    /// Destination with its placeholders.
    pub(crate) to: String,
    /// Merged by key instead of being a link.
    pub(crate) merge: bool,
    pub(crate) integration: Option<String>,
}

/// A program that mise does not install.
pub(crate) struct Requirement {
    pub(crate) name: String,
    pub(crate) optional: bool,
    /// How to install it, or why a workspace needs it. It can hold private
    /// details, so JSON and logs leave it out.
    pub(crate) detail: String,
}

pub(crate) struct Integration {
    pub(crate) name: String,
    /// Text that marks its Claude Code hooks.
    pub(crate) hooks: String,
    pub(crate) install: String,
}

#[derive(Default)]
pub(crate) struct Codex {
    /// `plugin@marketplace` and the address of the marketplace, empty when unknown.
    pub(crate) plugins: Vec<(String, String)>,
    pub(crate) skills: Vec<CodexPart>,
    pub(crate) paths: Vec<CodexPart>,
}

/// A Codex skill or path to look for.
pub(crate) struct CodexPart {
    pub(crate) name: String,
    pub(crate) install: String,
    pub(crate) note: String,
}

/// What `workspace.toml` says.
pub(crate) struct Workspace {
    pub(crate) location: Option<String>,
    /// Whether Claude memory of the workspace folder is linked.
    pub(crate) claude_memory: bool,
    pub(crate) hosts: Vec<String>,
    pub(crate) repos: Vec<Repository>,
    pub(crate) requires: Vec<Requirement>,
    /// Keys that this release does not know, each with its place.
    pub(crate) unknown: Vec<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Repository {
    pub(crate) folder: String,
    pub(crate) url: String,
    pub(crate) branch: Option<String>,
    /// Patterns for the local excludes of Git.
    pub(crate) exclude: Vec<String>,
}

type Check = std::result::Result<(), &'static str>;

/// Reads a file that has to be part of the archive, not a link to another one.
fn read(file: &Path, name: &str) -> Result<Option<String>> {
    let invalid = |reason: &str| Error::fail(format!("{name}: {reason}"));
    match file.symlink_metadata() {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Err(invalid("is not a regular file")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let bytes = std::fs::read(file).map_err(|error| invalid(&error.to_string()))?;
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| invalid("is not valid UTF-8 text"))
}

/// The format alone. A newer one can have other keys and shapes.
pub(crate) fn declared_format(text: &str) -> Result<i64> {
    let source = Source::new(ARCHIVE, text);
    let document = source.parse()?;
    format(&Table::root(&source, &document))
}

fn format(root: &Table<'_>) -> Result<i64> {
    let message = format!(
        "does not declare a valid format, such as: format = {}",
        archive_format::SUPPORTED
    );
    let format = root.get("format").ok_or_else(|| root.error(&message))?;
    let version = format.number().filter(|version| *version > 0);
    version.ok_or_else(|| format.error(&message))
}

impl Archive {
    pub(crate) fn load(dir: &Path) -> Result<Self> {
        read(&dir.join(ARCHIVE), ARCHIVE)?
            .ok_or_else(|| archive_format::earlier(dir))
            .and_then(|text| Self::parse(&text))
    }

    pub(crate) fn parse(text: &str) -> Result<Self> {
        let source = Source::new(ARCHIVE, text);
        let document = source.parse()?;
        let root = Table::root(&source, &document);
        archive_format::supported(format(&root)?)?;
        root.knows(&[
            "format",
            "ignored_skills",
            "settings",
            "agents",
            "links",
            "requires",
            "integrations",
            "codex",
        ]);
        root.get("settings").map(|node| node.table()).transpose()?;
        let mut archive = Self {
            ignored_skills: texts(&root, "ignored_skills")?.into_iter().collect(),
            agents: root.get("agents").map(|node| agents(&node)).transpose()?,
            links: Vec::new(),
            requires: requirements(&root, "install")?,
            integrations: Vec::new(),
            codex: root
                .get("codex")
                .map(|node| codex(&node))
                .transpose()?
                .unwrap_or_default(),
            unknown: Vec::new(),
        };
        if let Some(links) = root.get("links") {
            archive.links = links.tables()?.iter().map(link).collect::<Result<_>>()?;
        }
        for (name, node) in section(&root, "integrations")? {
            node.check(integration_name(name))?;
            let table = node.table()?;
            table.knows(&["hooks", "install"]);
            let hooks = table.get("hooks").map(|hooks| hooks.argument());
            archive.integrations.push(Integration {
                name: name.into(),
                hooks: hooks.transpose()?.unwrap_or(name).into(),
                install: optional_text(&table, "install")?,
            });
        }
        archive.unknown = source.into_unknown();
        Ok(archive)
    }

    pub(crate) fn requires(&self, program: &str) -> bool {
        self.requires.iter().any(|entry| entry.name == program)
    }
}

/// Path of the file in the archive.
fn workspace_file(workspace: &str) -> String {
    // A folder can have any name, and this one reaches the terminal.
    format!(
        "workspaces/{}/{WORKSPACE}",
        crate::conflicts::shown_key(workspace)
    )
}

impl Workspace {
    pub(crate) fn load(dir: &Path) -> Result<Self> {
        let name = workspace_file(&dir.file_name().unwrap_or_default().to_string_lossy());
        // An empty workspace would hide what the lost file declared.
        let text = read(&dir.join(WORKSPACE), &name)?
            .ok_or_else(|| Error::fail(format!("{name}: is missing")))?;
        Self::parse(&text, &name)
    }

    pub(crate) fn parse(text: &str, name: &str) -> Result<Self> {
        let source = Source::new(name, text);
        let document = source.parse()?;
        let root = Table::root(&source, &document);
        root.knows(&["location", "claude_memory", "hosts", "repos", "requires"]);
        let mut workspace = Self {
            location: root
                .get("location")
                .map(|node| {
                    let value = node.text()?;
                    node.check(check_location(value))?;
                    Ok::<_, Error>(value.to_owned())
                })
                .transpose()?,
            claude_memory: root.flag("claude_memory", true)?,
            hosts: texts(&root, "hosts")?,
            repos: Vec::new(),
            requires: requirements(&root, "note")?,
            unknown: Vec::new(),
        };
        for (folder, node) in section(&root, "repos")? {
            workspace.repos.push(repository(folder, &node)?);
        }
        workspace.unknown = source.into_unknown();
        Ok(workspace)
    }
}

fn section<'a>(root: &Table<'a>, key: &str) -> Result<Vec<(&'a str, Node<'a>)>> {
    Ok(match root.get(key) {
        Some(node) => node.table()?.entries().collect(),
        None => Vec::new(),
    })
}

fn optional_text(table: &Table<'_>, key: &str) -> Result<String> {
    table
        .get(key)
        .map_or(Ok(String::new()), |node| Ok(node.text()?.into()))
}

fn texts(table: &Table<'_>, key: &str) -> Result<Vec<String>> {
    let Some(node) = table.get(key) else {
        return Ok(Vec::new());
    };
    let values = node.texts()?;
    for value in &values {
        node.check(reader::word(value))?;
    }
    Ok(values.into_iter().map(str::to_owned).collect())
}

fn agents(node: &Node<'_>) -> Result<AgentDefaults> {
    let table = node.table()?;
    table.knows(&["default", "claude_memory"]);
    let default = table.required("default")?;
    let names = default.texts()?;
    let selected = if names.is_empty() {
        "none".into()
    } else {
        names.join(",")
    };
    if selected != "none" && !valid_agents(&selected) {
        return Err(default.error("needs claude, codex or copilot, each one once, or [] for none"));
    }
    let claude_memory = table.flag("claude_memory", false)?;
    if claude_memory && !names.contains(&"claude") {
        return Err(table.error("claude_memory needs claude in default"));
    }
    Ok(AgentDefaults {
        selected,
        claude_memory,
    })
}

fn link(table: &Table<'_>) -> Result<Link> {
    table.knows(&["file", "to", "merge", "integration"]);
    let file = table.required("file")?;
    let source = file.argument()?;
    file.check(inside(source))?;
    let integration = table.get("integration").map(|node| {
        let name = node.text()?;
        node.check(integration_name(name))?;
        Ok::<_, Error>(name.to_owned())
    });
    Ok(Link {
        file: source.into(),
        to: table.required("to")?.argument()?.into(),
        merge: table.flag("merge", false)?,
        integration: integration.transpose()?,
    })
}

/// A path that stays in the folder it starts from and names something in it.
fn inside(path: &str) -> Check {
    let mut parts = Path::new(path).components();
    let normal = |part| matches!(part, Component::Normal(_));
    if parts.clone().any(normal) && parts.all(|part| normal(part) || part == Component::CurDir) {
        Ok(())
    } else {
        Err("needs a path inside shared/")
    }
}

/// A folder under the workspaces root.
pub(crate) fn check_location(path: &str) -> Check {
    reader::word(path)?;
    if path.starts_with('/') || path.split('/').any(|part| matches!(part, "." | "..")) {
        return Err("needs a path under the workspaces root, without . or ..");
    }
    Ok(())
}

fn integration_name(name: &str) -> Check {
    if valid_integration(name) {
        Ok(())
    } else {
        Err("an integration name has lowercase letters, digits and -")
    }
}

pub(crate) fn valid_integration(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// `[requires]`: a text alone, or a table with the text under `detail`.
fn requirements(root: &Table<'_>, detail: &str) -> Result<Vec<Requirement>> {
    section(root, "requires")?
        .into_iter()
        .map(|(name, node)| {
            node.check(reader::word(name))?;
            let (detail, optional) = if node.is_text() {
                (node.text()?.into(), false)
            } else {
                let table = node.table()?;
                table.knows(&[detail, "optional"]);
                (
                    optional_text(&table, detail)?,
                    table.flag("optional", false)?,
                )
            };
            Ok(Requirement {
                name: name.into(),
                optional,
                detail,
            })
        })
        .collect()
}

fn codex(node: &Node<'_>) -> Result<Codex> {
    let table = node.table()?;
    table.knows(&["plugins", "skills", "paths"]);
    let plugins = section(&table, "plugins")?.into_iter().map(|(name, node)| {
        node.check(reader::word(name))?;
        let address = node.text()?;
        if !address.is_empty() {
            node.check(reader::argument(address))?;
        }
        Ok((name.to_owned(), address.to_owned()))
    });
    Ok(Codex {
        plugins: plugins.collect::<Result<_>>()?,
        skills: codex_parts(&table, "skills", |name| {
            if name.contains('/') || name.starts_with('.') {
                return Err("needs the name of a skill");
            }
            reader::word(name)
        })?,
        paths: codex_parts(&table, "paths", reader::argument)?,
    })
}

fn codex_parts(codex: &Table<'_>, key: &str, valid: fn(&str) -> Check) -> Result<Vec<CodexPart>> {
    section(codex, key)?
        .into_iter()
        .map(|(name, node)| {
            node.check(valid(name))?;
            let table = node.table()?;
            table.knows(&["install", "note"]);
            Ok(CodexPart {
                name: name.into(),
                install: optional_text(&table, "install")?,
                note: optional_text(&table, "note")?,
            })
        })
        .collect()
}

/// Folder of a repository. The name also reaches the shell completions.
pub(crate) fn check_folder(folder: &str) -> Check {
    let safe = |byte: u8| byte.is_ascii_alphanumeric() || b"._-".contains(&byte);
    if folder.is_empty()
        || folder.starts_with('-')
        || !folder.bytes().all(safe)
        || matches!(folder, "." | ".." | ".git" | "_workspace")
    {
        return Err(
            "not a valid folder name for a repository (letters, digits, . _ - and no - at the start)",
        );
    }
    Ok(())
}

fn repository(folder: &str, node: &Node<'_>) -> Result<Repository> {
    node.check(check_folder(folder))?;
    let mut repository = Repository {
        folder: folder.into(),
        url: String::new(),
        branch: None,
        exclude: Vec::new(),
    };
    if node.is_text() {
        repository.url = node.argument()?.into();
    } else {
        let table = node.table()?;
        table.knows(&["url", "branch", "exclude"]);
        repository.url = table.required("url")?.argument()?.into();
        let branch = table.get("branch").map(|branch| branch.word());
        repository.branch = branch.transpose()?.map(str::to_owned);
        if let Some(exclude) = table.get("exclude") {
            repository.exclude = exclude.texts()?.into_iter().map(str::to_owned).collect();
        }
    }
    if RESERVED_REPO_FOLDERS.contains(&folder) {
        let name = suggested_repo_folder(&repository.url);
        let example = if name.is_empty() || RESERVED_REPO_FOLDERS.contains(&name.as_str()) {
            String::new()
        } else {
            format!(", for example to {name}")
        };
        return Err(node.error(&format!(
            "directory reserved for the workspace notes, repo untouched. Rename the repo directory{example}"
        )));
    }
    Ok(repository)
}

/// Source and destination of the links in one version of `engramma.toml`, even
/// when this release could not use the rest of it.
pub(crate) fn listed_links(text: &str) -> Vec<(String, String)> {
    let Ok(document) = text.parse::<toml_edit::DocumentMut>() else {
        return Vec::new();
    };
    let links = document
        .get("links")
        .and_then(|links| links.as_array_of_tables());
    links
        .into_iter()
        .flatten()
        .filter_map(|link| {
            let field = |key| Some(link.get(key)?.as_str()?.to_owned());
            Some((field("file")?, field("to")?))
        })
        .collect()
}
