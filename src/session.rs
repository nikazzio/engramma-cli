use crate::{
    Error, Result,
    config::{directory, short},
    storage::{self, Snapshot},
    style::Style,
};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    path::Path,
};

const COMMAND: &str = "[ ! -x ~/.local/bin/engramma ] || ~/.local/bin/engramma session-start";

fn update(settings: &mut Value, mode: &str) -> Result<bool> {
    let re = Regex::new(r"\b(?:engramma|eng) session-start\b")
        .map_err(|e| Error::fail(e.to_string()))?;
    let root = settings
        .as_object_mut()
        .ok_or_else(|| Error::fail("does not contain a JSON object"))?;
    let invalid = || Error::fail("hooks are not in the shape documented by Claude Code");
    let mut found = 0;
    let mut installed = false;
    if let Some(events) = root.get_mut("hooks") {
        let events = events.as_object_mut().ok_or_else(invalid)?;
        let mut emptied = Vec::new();
        for (event, groups) in events.iter_mut() {
            let groups = groups.as_array_mut().ok_or_else(invalid)?;
            let empty = groups.is_empty();
            let mut kept = Vec::new();
            for mut group in groups.drain(..) {
                let all = matches!(group.get("matcher"), None | Some(Value::Null))
                    || matches!(group["matcher"].as_str(), Some("" | "*"));
                let hooks = group
                    .get_mut("hooks")
                    .and_then(Value::as_array_mut)
                    .ok_or_else(invalid)?;
                let was_empty = hooks.is_empty();
                hooks.retain(|hook| {
                    let Some(cmd) = hook
                        .get("command")
                        .and_then(Value::as_str)
                        .filter(|c| re.is_match(c))
                    else {
                        return true;
                    };
                    found += 1;
                    installed |= event == "SessionStart"
                        && all
                        && cmd == COMMAND
                        && hook.get("type").is_none_or(|t| t == "command");
                    false
                });
                if was_empty || !hooks.is_empty() {
                    kept.push(group);
                }
            }
            *groups = kept;
            if !empty && groups.is_empty() {
                emptied.push(event.clone());
            }
        }
        for event in emptied {
            events.shift_remove(&event);
        }
        if found > 0 && events.is_empty() {
            root.shift_remove("hooks");
        }
    }
    if mode == "manual" || mode == "off" {
        return Ok(found > 0);
    }
    if installed && found == 1 {
        return Ok(false);
    }
    let events = root
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(invalid)?;
    events
        .entry("SessionStart")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or_else(invalid)?
        .push(json!({"hooks":[{"type":"command","command":COMMAND}]}));
    Ok(true)
}

pub(crate) fn lock_settings(file: &Path) -> Result<File> {
    let state = crate::json_merge::destination_state(
        file,
        &directory("XDG_STATE_HOME", ".local/state").join("engramma"),
    )?;
    fs::create_dir_all(&state)?;
    Ok(storage::lock(
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(state.join("lock"))?,
        10,
    )?)
}

fn change(mode: &str) -> Result<bool> {
    let dir = directory("ENGRAMMA_CLAUDE_HOME", ".claude").canonicalize()?;
    let file = dir.join("settings.json");
    if mode == "manual" {
        let Some(mut settings) = fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
        else {
            return Ok(false);
        };
        return Ok(update(&mut settings, mode).unwrap_or(false));
    }
    // The local hook and the settings merge must share the destination lock.
    let _guard = lock_settings(&file)?;
    if file.is_symlink() {
        return Err(Error::fail(format!(
            "{} is a symbolic link to a shared file: the hook can be set only in a settings file of this computer (merge in global/links.txt)",
            file.display()
        )));
    }
    let snap = Snapshot::read(&file)?;
    let mut settings = serde_json::from_str(snap.text()?.unwrap_or("{}"))
        .map_err(|e| Error::fail(format!("{} is not readable as JSON ({e})", file.display())))?;
    if !update(&mut settings, mode)? {
        return Ok(false);
    }
    let mut bytes = serde_json::to_vec_pretty(&settings).map_err(|e| Error::fail(e.to_string()))?;
    bytes.push(b'\n');
    snap.publish(&bytes)?;
    Ok(true)
}

pub(crate) fn apply(mode: &str, style: &Style) -> Result<()> {
    let dir = directory("ENGRAMMA_CLAUDE_HOME", ".claude");
    let path = short(&dir.join("settings.json"));
    if !dir.is_dir() {
        if mode != "manual" {
            println!(" {}",style.dim(&format!("Claude Code settings not found in {}: eng setup adds the hook once Claude Code is set up",short(&dir))));
        }
    } else if change(mode).map_err(|e| {
        Error::fail(format!(
            " {} session-start hook not changed: {}",
            style.error("✗"),
            e.message
        ))
    })? {
        if mode == "manual" {
            println!(
                " {}",
                style.dim(&format!(
                    "engramma no longer manages the session-start hook: it stays in {path}"
                ))
            );
        } else {
            println!(
                " {} session-start hook {} {path}",
                style.ok("✓"),
                if mode == "off" {
                    "removed from"
                } else {
                    "added to"
                }
            );
        }
    }
    Ok(())
}

pub(crate) fn detach(style: &Style) -> Result<()> {
    let directory = directory("ENGRAMMA_CLAUDE_HOME", ".claude");
    let file = directory.join("settings.json");
    if file.is_file() && !file.is_symlink() && change("manual")? {
        apply("off", style)?;
    }
    Ok(())
}

pub(crate) fn configured() -> bool {
    let file = directory("ENGRAMMA_CLAUDE_HOME", ".claude").join("settings.json");
    fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|mut settings| update(&mut settings, "manual").unwrap_or(false))
}
