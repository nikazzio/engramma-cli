use crate::{
    Error, Result, config,
    config::Config,
    installation,
    mise::Mise,
    profile::ComputerProfile,
    project_destinations, session, storage,
    workspace_checks::{Audit, Mode, Status, manifest},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

pub(crate) fn shell(audit: &mut Audit, mise: Option<&Mise>, requires: &str) -> Result<()> {
    let shell = config::variable("SHELL").unwrap_or_else(|| "bash".into());
    let rc = match Path::new(&shell).file_name().and_then(|name| name.to_str()) {
        Some("bash") => config::home().join(".bashrc"),
        Some("zsh") => config::home().join(".zshrc"),
        _ => return Ok(()),
    };
    let contents = storage::read_optional(&rc)?;
    let checks = [
        (
            "mise",
            "activate",
            mise.is_some(),
            "the shell may not use the version the project asks for",
        ),
        (
            "zoxide",
            "init",
            manifest(requires).any(|line| line.split_whitespace().next() == Some("zoxide"))
                && mise.is_some_and(|mise| mise.has_program("zoxide")),
            "the z command to change directory is not available",
        ),
    ];
    for (program, subcommand, wanted, reason) in checks {
        if !wanted {
            continue;
        }
        let pattern = regex::Regex::new(&format!(
            r#"^[^#]*{program}["']?\s+{subcommand}(?:[\s)]|$)"#
        ))
        .map_err(|error| Error::fail(error.to_string()))?;
        let location = config::short(&rc);
        if contents.lines().any(|line| pattern.is_match(line)) {
            audit.notice(
                None,
                Status::Fine,
                format!("{program} {subcommand} in {location}"),
            );
        } else {
            audit.notice(
                None,
                Status::Problem,
                format!("{program} not activated in {location}: {reason}"),
            );
            let shell = Path::new(&shell)
                .file_name()
                .and_then(|shell| shell.to_str())
                .unwrap_or("bash");
            if program == "mise"
                && let Some(mise) = mise
            {
                audit.suggest(format!("printf '%s\\n' 'eval \"$({} activate {shell})\"' >> {location}, then open a new terminal", mise.executable().display()));
            } else if program == "zoxide" {
                audit.suggest(format!(
                    "echo 'eval \"$(zoxide init {shell})\"' >> {location}, then open a new terminal"
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn commands(audit: &mut Audit, config: &Config) -> Result<()> {
    let bin = config::home().join(".local/bin");
    if bin.join("engramma").is_symlink()
        && !std::env::var_os("PATH")
            .is_some_and(|path| std::env::split_paths(&path).any(|present| present == bin))
    {
        audit.notice(
            None,
            Status::Warning,
            format!(
                "{} is not in PATH: eng and engramma cannot be found",
                config::short(&bin)
            ),
        );
    }
    let zsh = config::variable("SHELL").is_some_and(|path| {
        Path::new(&path)
            .file_name()
            .is_some_and(|name| name == "zsh")
    });
    let completions =
        config::directory("XDG_DATA_HOME", ".local/share").join("zsh/site-functions/_eng");
    if zsh && completions.is_symlink() {
        let mut present = false;
        for rc in [".zshenv", ".zprofile", ".zshrc"] {
            let text = storage::read_optional(&config::home().join(rc))?;
            present |= text.lines().any(|line| {
                line.split('#').next().is_some_and(|line| {
                    line.split_once("fpath")
                        .is_some_and(|(_, rest)| rest.contains("zsh/site-functions"))
                })
            });
        }
        if present {
            audit.notice(None, Status::Fine, "completion of eng in fpath");
        } else {
            audit.notice(
                None,
                Status::Problem,
                "completion of eng not in fpath: Tab does not complete the commands of eng in zsh",
            );
            audit.suggest(r#"printf '%s\n' 'fpath=("${XDG_DATA_HOME:-$HOME/.local/share}/zsh/site-functions" $fpath)' >> ~/.zshenv, then open a new terminal"#);
        }
    }
    for problem in config.problems() {
        audit.notice(None, Status::Warning, format!("configuration: {problem}"));
    }
    Ok(())
}

pub(crate) fn claude_settings(
    audit: &mut Audit,
    archive: &Path,
    profile: &ComputerProfile,
    merge_ok: bool,
) -> Result<()> {
    if !project_destinations::agent(&profile.agents, "claude") {
        return Ok(());
    }
    let file = config::directory("ENGRAMMA_CLAUDE_HOME", ".claude").join("settings.json");
    let list = storage::read_optional(&archive.join("global/links.txt"))?;
    let source = manifest(&list).find_map(|line| {
        let mut fields = line.split_whitespace();
        let (source, target) = (fields.next()?, fields.next()?);
        (target == "${CLAUDE_HOME}/settings.json")
            .then_some((source, fields.next() == Some("merge")))
    });
    let shared = source.map(|(source, _)| archive.join("global").join(source));
    clause_hooks(audit, archive, profile, &[Some(file.clone()), shared])?;
    if !merge_ok || !file.is_file() || file.is_symlink() || !source.is_some_and(|(_, merge)| merge)
    {
        return Ok(());
    }
    let update = |file: &Path| -> Result<bool> {
        let snapshot = storage::Snapshot::read(file)?;
        let mut settings: Value = serde_json::from_slice(snapshot.bytes().unwrap_or(b"{}"))
            .map_err(|_| Error::fail("Claude Code settings are not readable as JSON"))?;
        let root = settings
            .as_object_mut()
            .ok_or_else(|| Error::fail("Claude Code settings are not an object"))?;
        let permissions = root
            .entry("permissions")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or_else(|| Error::fail("Claude Code permissions are not an object"))?;
        let locations = permissions
            .entry("additionalDirectories")
            .or_insert_with(|| json!([]));
        if !locations.is_array() {
            *locations = json!([]);
        }
        let folders = locations
            .as_array_mut()
            .ok_or_else(|| Error::fail("Cannot read Claude Code directories"))?;
        let entry = json!(archive);
        if folders.contains(&entry) {
            return Ok(false);
        }
        if audit.mode == Mode::Apply {
            folders.push(entry);
            let mut bytes = serde_json::to_vec_pretty(&settings)
                .map_err(|_| Error::fail("Cannot write Claude Code settings"))?;
            bytes.push(b'\n');
            snapshot.publish(&bytes)?;
        }
        Ok(true)
    };
    let before = installation::fingerprint(&file).ok().flatten();
    let result = if audit.mode == Mode::Apply {
        let _guard = session::lock_settings(&file)?;
        update(&file)
    } else {
        update(&file)
    };
    match result {
        Ok(false) => audit.notice(None, Status::Fine, "Claude Code can read the archive through the workspace links"),
        Ok(true) if audit.mode == Mode::Apply => {
            audit.notice(None, Status::Done, "archive folder added to Claude Code permissions.additionalDirectories (this computer only)");
            if installation::record(&file, archive, &profile.archive_key, before.as_deref()).is_err() {
                audit.notice(None, Status::Warning, format!("cannot record {} for the uninstall", config::short(&file)));
            }
        }
        Ok(true) if audit.mode == Mode::Dry => audit.notice(None, Status::Planned, format!("archive folder → Claude Code permissions.additionalDirectories ({})", config::short(archive))),
        Ok(true) => audit.notice(None, Status::Problem, "Claude Code asks before reading the workspace notes: the archive folder is not in permissions.additionalDirectories"),
        Err(_) => audit.notice(None, Status::Problem, format!("cannot add the archive folder to {}", config::short(&file))),
    }
    Ok(())
}

fn clause_hooks(
    audit: &mut Audit,
    archive: &Path,
    profile: &ComputerProfile,
    files: &[Option<PathBuf>],
) -> Result<()> {
    let required = storage::read_optional(&archive.join("global/requires.txt"))?;
    let integrations = storage::read_optional(&archive.join("global/integrations.txt"))?;
    let owners = manifest(&required)
        .filter_map(|line| line.split_whitespace().next())
        .collect::<Vec<_>>();
    let hooks = manifest(&integrations)
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let name = fields.next()?;
            let key = fields
                .find_map(|field| field.strip_prefix("hooks="))
                .unwrap_or(name);
            Some((name, key))
        })
        .collect::<Vec<_>>();
    let home = config::home();
    let pattern = regex::Regex::new(&format!(
        r#"(?:\$HOME|~|{})/[^"' :\\]+"#,
        regex::escape(&home.to_string_lossy())
    ))
    .map_err(|error| Error::fail(error.to_string()))?;
    let mut paths = BTreeSet::new();
    for file in files.iter().flatten() {
        let Ok(raw) = fs::read(file) else {
            continue;
        };
        let Ok(settings) = serde_json::from_slice::<Value>(&raw) else {
            continue;
        };
        let mut commands = Vec::new();
        hook_commands(&settings, &mut commands);
        for command in commands {
            if command.contains("engramma session-start") || command.contains("eng session-start") {
                continue;
            }
            if hooks
                .iter()
                .any(|(name, key)| !profile.integration_active(name) && command.contains(key))
            {
                continue;
            }
            for found in pattern.find_iter(command) {
                let found = found.as_str();
                let path = found
                    .strip_prefix("~/")
                    .or_else(|| found.strip_prefix("$HOME/"))
                    .map_or_else(|| PathBuf::from(found), |path| home.join(path));
                if !path.exists() {
                    paths.insert(path);
                }
            }
        }
    }
    for path in paths {
        let text = path.to_string_lossy();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let owner = hooks
            .iter()
            .find_map(|(name, key)| text.contains(key).then_some(*name))
            .or_else(|| {
                owners.iter().copied().find(|owner| {
                    text.contains(&format!("/{owner}/"))
                        || name
                            .strip_prefix(owner)
                            .is_some_and(|suffix| suffix.starts_with(['-', '_', '.']))
                })
            });
        let reason = match owner {
            Some(owner) if crate::agents::installed(owner) => format!("{owner} installs it"),
            Some(owner) => format!("it comes with {owner}"),
            None => "every event will fail".into(),
        };
        audit.notice(
            None,
            Status::Problem,
            format!(
                "Claude Code hook to {}: file does not exist, {reason}",
                config::short(&path)
            ),
        );
        if let Some(owner) = owner
            && let Some(hint) = integrations
                .lines()
                .chain(required.lines())
                .find_map(|line| {
                    let (entry, hint) = line.split_once('#')?;
                    (entry.split_whitespace().next() == Some(owner) && !hint.trim().is_empty())
                        .then(|| hint.trim())
                })
        {
            let action = if crate::agents::installed(owner) {
                "reinstall the hooks of"
            } else {
                "install"
            };
            audit.suggest(format!("{action} {owner}: {hint}"));
        }
    }
    Ok(())
}

fn hook_commands<'a>(value: &'a Value, commands: &mut Vec<&'a str>) {
    if let Some(object) = value.as_object() {
        for (key, value) in object {
            if key == "command"
                && let Some(command) = value.as_str()
            {
                commands.push(command);
            } else {
                hook_commands(value, commands);
            }
        }
    } else if let Some(array) = value.as_array() {
        for value in array {
            hook_commands(value, commands);
        }
    }
}
