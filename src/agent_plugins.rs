use crate::{
    Error, Result, config, installation, manifest,
    profile::ComputerProfile,
    session, storage,
    workspace_checks::{Audit, Mode, Status},
    workstation_agents::{action, json_output},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

fn marketplace_names() -> BTreeSet<String> {
    json_output("60", "claude", &["plugin", "marketplace", "list", "--json"])
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|value| value.get("name")?.as_str().map(str::to_owned))
        .collect()
}

pub(crate) fn claude(
    audit: &mut Audit,
    archive: &Path,
    profile: &ComputerProfile,
    file: &Path,
) -> Result<()> {
    let _timer = crate::timing::phase("Claude plugins");
    let Ok(data) = fs::read(file) else {
        return Ok(());
    };
    let Ok(settings) = serde_json::from_slice::<Value>(&data) else {
        return Ok(());
    };
    let markets = settings
        .get("extraKnownMarketplaces")
        .and_then(Value::as_object);
    let enabled = settings.get("enabledPlugins").and_then(Value::as_object);
    if markets.is_none_or(|value| value.is_empty()) && enabled.is_none_or(|value| value.is_empty())
    {
        return Ok(());
    }
    let mut registered = marketplace_names();
    let mut failed = BTreeSet::new();
    if let Some(markets) = markets {
        for (name, entry) in markets {
            if !registered.contains(name) {
                match audit.mode {
                    Mode::Dry => audit.notice(
                        None,
                        Status::Planned,
                        format!("marketplace {name}: would register it in Claude Code"),
                    ),
                    Mode::Check => {
                        let message = format!(
                            "marketplace {name} declared in settings.json but not registered in Claude Code"
                        );
                        if marketplace_source(entry).is_some() {
                            audit.sync_solves(None, message);
                        } else {
                            failed.insert(name.as_str());
                            audit.notice(
                                None,
                                Status::Problem,
                                format!("{message}: its source has no address"),
                            );
                        }
                    }
                    Mode::Apply => {
                        if add_claude(audit, archive, profile, file, name, entry)? {
                            registered.insert(name.clone());
                        } else {
                            failed.insert(name.as_str());
                        }
                    }
                }
            } else if entry.get("autoUpdate").and_then(Value::as_bool) == Some(true) {
                audit.notice(
                    None,
                    Status::Fine,
                    format!("marketplace {name} · automatic update"),
                );
            } else {
                audit.notice(None, Status::Info, format!("marketplace {name}: automatic update off (updates only with /plugin marketplace update {name})"));
            }
        }
    }
    let Some(enabled) = enabled else {
        return Ok(());
    };
    let listed = json_output("60", "claude", &["plugin", "list", "--json"])
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default();
    for (plugin, enabled) in enabled {
        if enabled.as_bool() != Some(true) {
            continue;
        }
        if let Some(item) = listed
            .iter()
            .find(|item| item.get("id").and_then(Value::as_str) == Some(plugin.as_str()))
        {
            let detail = item
                .get("errors")
                .and_then(|value| {
                    value
                        .as_array()
                        .and_then(|errors| errors.first())
                        .or_else(|| {
                            value
                                .as_str()
                                .filter(|value| !value.is_empty())
                                .map(|_| value)
                        })
                })
                .and_then(|error| error.get("message").unwrap_or(error).as_str());
            if let Some(detail) = detail {
                audit.private_problem(
                    format!("{plugin}: {detail}"),
                    format!("{plugin}: Claude Code reports a plugin error"),
                );
            } else {
                audit.notice(None, Status::Fine, plugin);
            }
        } else {
            let market = plugin
                .split_once('@')
                .map_or(plugin.as_str(), |(_, market)| market);
            let installable = !failed.contains(market) && !plugin.starts_with('-');
            match audit.mode {
                Mode::Dry => audit.notice(
                    None,
                    Status::Planned,
                    format!("claude plugin install {plugin}"),
                ),
                Mode::Check => {
                    let message = format!("{plugin}: enabled in settings.json, not installed");
                    if installable {
                        audit.sync_solves(None, message);
                    } else {
                        audit.notice(None, Status::Problem, message);
                    }
                }
                Mode::Apply => {
                    if installable {
                        action(
                            audit,
                            "300",
                            "claude",
                            &["plugin", "install", plugin],
                            &format!(
                                "{plugin} installed (active after /reload-plugins or in the next session)"
                            ),
                        );
                    }
                }
            }
        }
    }
    Ok(())
}

/// Address to register a marketplace from. Without one a sync cannot add it.
fn marketplace_source(entry: &Value) -> Option<&str> {
    let source = entry.get("source")?;
    ["url", "repo", "path"].into_iter().find_map(|key| {
        source
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty() && !value.starts_with('-'))
    })
}

fn add_claude(
    audit: &mut Audit,
    archive: &Path,
    profile: &ComputerProfile,
    file: &Path,
    name: &str,
    entry: &Value,
) -> Result<bool> {
    let Some(source) = marketplace_source(entry) else {
        return Ok(true);
    };
    let actual = file.canonicalize()?;
    let _guard = session::lock_settings(&actual)?;
    let before = installation::fingerprint(&actual)?;
    if !action(
        audit,
        "300",
        "claude",
        &["plugin", "marketplace", "add", source],
        &format!("marketplace {name} registered in Claude Code"),
    ) {
        return Ok(false);
    }
    let restore = || -> Result<()> {
        if file.canonicalize()? != actual {
            return Err(Error::fail("the settings path changed"));
        }
        let snapshot = storage::Snapshot::read(&actual)?;
        let mut value: Value = serde_json::from_slice(snapshot.bytes().unwrap_or_default())
            .map_err(|_| Error::fail("invalid marketplace settings"))?;
        let root = value
            .as_object_mut()
            .ok_or_else(|| Error::fail("invalid marketplace settings"))?;
        let markets = root
            .entry("extraKnownMarketplaces")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or_else(|| Error::fail("invalid marketplace settings"))?;
        if markets.get(name) != Some(entry) {
            markets.insert(name.to_owned(), entry.clone());
            let mut raw = serde_json::to_vec_pretty(&value)
                .map_err(|_| Error::fail("invalid marketplace settings"))?;
            raw.push(b'\n');
            snapshot.publish(&raw)?;
        }
        installation::record(&actual, archive, &profile.archive_key, before.as_deref())
    };
    if restore().is_err() {
        audit.notice(
            None,
            Status::Problem,
            format!("cannot restore the settings for marketplace {name}"),
        );
        return Ok(false);
    }
    Ok(true)
}

type Names = BTreeSet<String>;

fn codex_state<'a>(wanted: impl Iterator<Item = &'a str>) -> Option<(Names, Names)> {
    let data = json_output("15", "codex", &["plugin", "marketplace", "list", "--json"])?;
    let mut markets = BTreeSet::new();
    for market in data.get("marketplaces")?.as_array()? {
        let name = market
            .get("name")?
            .as_str()
            .filter(|value| !value.is_empty() && value.lines().count() == 1)?;
        markets.insert(name.to_owned());
    }
    let mut plugins = BTreeSet::new();
    for market in wanted.collect::<BTreeSet<_>>() {
        if !markets.contains(market) {
            continue;
        }
        let data = json_output("15", "codex", &["plugin", "list", "--json", "-m", market])?;
        for entry in data.get("installed")?.as_array()? {
            let id = entry
                .get("pluginId")?
                .as_str()
                .filter(|value| !value.is_empty() && value.lines().count() == 1)?;
            if entry.get("installed")?.as_bool()? {
                plugins.insert(id.to_owned());
            }
        }
    }
    Some((markets, plugins))
}

pub(crate) fn codex(
    audit: &mut Audit,
    declared: &manifest::Codex,
    home: &Path,
    interactive: bool,
) -> Result<()> {
    let _timer = crate::timing::phase("Codex plugins");
    codex_plugins(audit, &declared.plugins);
    for part in &declared.skills {
        let present = || {
            [home.join("skills"), config::home().join(".agents/skills")]
                .iter()
                .any(|skills| skills.join(&part.name).is_dir())
        };
        let label = format!("skill {}", part.name);
        let missing = format!("{label} missing in Codex");
        codex_part(audit, part, label, missing, present, interactive)?;
    }
    for part in &declared.paths {
        let present = || {
            let name = &part.name;
            name.strip_prefix("~/")
                .map_or_else(|| PathBuf::from(name), |name| config::home().join(name))
                .exists()
        };
        let label = part.name.clone();
        let missing = format!("{label} not found: cannot confirm the Codex component is installed");
        codex_part(audit, part, label, missing, present, interactive)?;
    }
    Ok(())
}

fn marketplace(plugin: &str) -> &str {
    plugin.split_once('@').map_or(plugin, |(_, market)| market)
}

fn codex_plugins(audit: &mut Audit, declared: &[(String, String)]) {
    if declared.is_empty() {
        return;
    }
    let Some((markets, plugins)) = codex_state(declared.iter().map(|(name, _)| marketplace(name)))
    else {
        audit.notice(None, Status::Warning, "Codex plugins not checked: incomplete response or timeout (15s) (nothing installed or reinstalled)");
        return;
    };
    let mut touched = BTreeSet::new();
    let mut unavailable = BTreeSet::new();
    for (name, address) in declared {
        let market = marketplace(name);
        let shown = crate::checkout::display_url(address);
        if !markets.contains(market) && touched.insert(market) {
            match audit.mode {
                Mode::Check => {
                    let message = format!("marketplace {market} not registered in Codex");
                    if address.is_empty() {
                        unavailable.insert(market);
                        audit.notice(
                            None,
                            Status::Problem,
                            format!("{message}: {} has no address for it", manifest::ARCHIVE),
                        );
                    } else {
                        audit.sync_solves(None, message);
                    }
                    continue;
                }
                Mode::Dry => audit.notice(
                    None,
                    Status::Planned,
                    format!("codex plugin marketplace add {shown}"),
                ),
                Mode::Apply => {
                    if address.is_empty()
                        || !action(
                            audit,
                            "180",
                            "codex",
                            &["plugin", "marketplace", "add", address],
                            &format!("codex plugin marketplace add {shown}"),
                        )
                    {
                        continue;
                    }
                }
            }
        }
        if plugins.contains(name) {
            audit.notice(None, Status::Fine, name);
            continue;
        }
        match audit.mode {
            Mode::Check => {
                let message = format!("{name} not installed in Codex");
                if unavailable.contains(market) {
                    audit.notice(None, Status::Problem, message);
                } else {
                    audit.sync_solves(None, message);
                }
            }
            Mode::Dry => audit.notice(None, Status::Planned, format!("codex plugin add {name}")),
            Mode::Apply => {
                action(
                    audit,
                    "180",
                    "codex",
                    &["plugin", "add", name],
                    &format!("codex plugin add {name}"),
                );
            }
        }
    }
}

fn codex_part(
    audit: &mut Audit,
    part: &manifest::CodexPart,
    label: String,
    missing: String,
    present: impl Fn() -> bool,
    interactive: bool,
) -> Result<()> {
    if present() {
        audit.notice(None, Status::Fine, label);
        return Ok(());
    }
    let (command, note) = (&part.install, &part.note);
    if audit.mode == Mode::Apply
        && interactive
        && !audit.stopped()
        && !command.is_empty()
        && matches!(
            crate::terminal_prompt::read(&format!(
                "{label} is missing in Codex. Run: {command} ? [y/N]"
            ))?
            .as_str(),
            "y" | "yes"
        )
    {
        let output = process_install(command)?;
        if !output.is_empty() {
            audit.private(None, Status::Info, output, None);
        }
        if present() {
            audit.notice(None, Status::Done, format!("{label} installed"));
            if !note.is_empty() {
                audit.private(None, Status::Info, note.clone(), None);
            }
            return Ok(());
        }
    }
    // The texts of the archive are private: JSON and logs leave them out.
    audit.private_problem(missing.clone(), missing);
    if !command.is_empty() {
        if note.is_empty() {
            audit.suggest_command(command);
        } else {
            audit.suggest(format!("{command} · {note}"));
        }
    }
    Ok(())
}

fn process_install(command: &str) -> Result<String> {
    let output = crate::cancellation::output(
        std::process::Command::new("timeout").args(["600", "bash", "-c", command]),
    )?;
    Ok(
        String::from_utf8_lossy(&[output.stdout, output.stderr].concat())
            .trim_end()
            .to_owned(),
    )
}
