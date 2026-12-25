use crate::{
    Error, Result,
    config::{directory, home, short},
    storage::{self, Snapshot},
    style::Style,
    workspace_checks::{Audit, Mode, Status, manifest},
};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
};

const COMMAND: &str = "[ ! -x ~/.local/bin/engramma ] || ~/.local/bin/engramma session-start";

/// Hooks of Engramma taken out of the settings.
struct Removed {
    count: usize,
    /// One of them was the standard hook, in the right place.
    standard: bool,
}

fn invalid_hooks() -> Error {
    Error::fail("hooks are not in the shape documented by Claude Code")
}

fn remove(settings: &mut Value) -> Result<Removed> {
    let re = Regex::new(r"\b(?:engramma|eng) session-start\b")
        .map_err(|e| Error::fail(e.to_string()))?;
    let root = settings
        .as_object_mut()
        .ok_or_else(|| Error::fail("does not contain a JSON object"))?;
    let mut removed = Removed {
        count: 0,
        standard: false,
    };
    let Some(events) = root.get_mut("hooks") else {
        return Ok(removed);
    };
    let events = events.as_object_mut().ok_or_else(invalid_hooks)?;
    let mut emptied = Vec::new();
    for (event, groups) in events.iter_mut() {
        let groups = groups.as_array_mut().ok_or_else(invalid_hooks)?;
        let empty = groups.is_empty();
        let mut kept = Vec::new();
        for mut group in groups.drain(..) {
            let all = matches!(group.get("matcher"), None | Some(Value::Null))
                || matches!(group["matcher"].as_str(), Some("" | "*"));
            let hooks = group
                .get_mut("hooks")
                .and_then(Value::as_array_mut)
                .ok_or_else(invalid_hooks)?;
            let was_empty = hooks.is_empty();
            hooks.retain(|hook| {
                let Some(cmd) = hook
                    .get("command")
                    .and_then(Value::as_str)
                    .filter(|c| re.is_match(c))
                else {
                    return true;
                };
                removed.count += 1;
                removed.standard |= event == "SessionStart"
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
    if removed.count > 0 && events.is_empty() {
        root.shift_remove("hooks");
    }
    Ok(removed)
}

/// Whether the settings hold a session-start hook, in any form.
fn has_hook(settings: &Value) -> Result<bool> {
    Ok(remove(&mut settings.clone())?.count > 0)
}

fn file_has_hook(file: &Path) -> bool {
    fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|settings| has_hook(&settings).unwrap_or(false))
}

/// Settings with only the standard hook, or with none. `None` when they already are.
fn updated(settings: &Value, wanted: bool) -> Result<Option<Value>> {
    let mut next = settings.clone();
    let removed = remove(&mut next)?;
    if !wanted {
        return Ok((removed.count > 0).then_some(next));
    }
    if removed.standard && removed.count == 1 {
        return Ok(None);
    }
    next.as_object_mut()
        .ok_or_else(invalid_hooks)?
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(invalid_hooks)?
        .entry("SessionStart")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or_else(invalid_hooks)?
        .push(json!({"hooks":[{"type":"command","command":COMMAND}]}));
    Ok(Some(next))
}

/// Every value of `session_start` but `off` needs the hook.
fn needs_hook(setting: &str) -> bool {
    setting != "off"
}

fn settings_file() -> PathBuf {
    directory("ENGRAMMA_CLAUDE_HOME", ".claude").join("settings.json")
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

/// Adds or removes the hook. Tells whether the file changed.
fn change(wanted: bool) -> Result<bool> {
    let dir = directory("ENGRAMMA_CLAUDE_HOME", ".claude").canonicalize()?;
    let file = dir.join("settings.json");
    // The local hook and the settings merge must share the destination lock.
    let _guard = lock_settings(&file)?;
    if file.is_symlink() {
        if !wanted && !file_has_hook(&file) {
            return Ok(false);
        }
        return Err(Error::fail(format!(
            "{} is a symbolic link to a shared file: the hook can be set only in a settings file of this computer (merge in shared/links.txt)",
            file.display()
        )));
    }
    let snap = Snapshot::read(&file)?;
    let settings = serde_json::from_str(snap.text()?.unwrap_or("{}"))
        .map_err(|e| Error::fail(format!("{} is not readable as JSON ({e})", file.display())))?;
    let Some(settings) = updated(&settings, wanted)? else {
        return Ok(false);
    };
    let mut bytes = serde_json::to_vec_pretty(&settings).map_err(|e| Error::fail(e.to_string()))?;
    bytes.push(b'\n');
    snap.publish(&bytes)?;
    Ok(true)
}

/// Brings the hook in line with a value just saved by `eng config`.
pub(crate) fn apply(setting: &str, style: &Style) -> Result<()> {
    let wanted = needs_hook(setting);
    let file = settings_file();
    let path = short(&file);
    if !file.parent().is_some_and(Path::is_dir) {
        if wanted {
            println!(
                " {}",
                style.dim("Claude Code settings not found: eng sync shared adds the hook when Claude is among the agents")
            );
        }
        return Ok(());
    }
    let changed = change(wanted).map_err(|e| {
        Error::fail(format!(
            " {} session-start hook not changed: {}",
            style.error("✗"),
            e.message
        ))
    })?;
    if changed {
        println!(
            " {} session-start hook {} {path}",
            style.ok(style.ok_icon()),
            if wanted { "added to" } else { "removed from" }
        );
    }
    Ok(())
}

pub(crate) fn detach(style: &Style) -> Result<()> {
    let file = settings_file();
    if !file.is_symlink() && configured() && change(false)? {
        println!(
            " {} removed the session-start hook from {}",
            style.ok(style.ok_icon()),
            short(&file)
        );
    }
    Ok(())
}

pub(crate) fn configured() -> bool {
    file_has_hook(&settings_file())
}

/// Compares the hook with the setting, and applies the setting in `Mode::Apply`.
pub(crate) fn inspect(audit: &mut Audit, archive: &Path, setting: &str) -> Result<()> {
    let start = audit.items.len();
    compare(audit, archive, setting)?;
    for item in &mut audit.items[start..] {
        item.section = Some("session start");
    }
    Ok(())
}

fn compare(audit: &mut Audit, archive: &Path, setting: &str) -> Result<()> {
    let file = settings_file();
    let path = short(&file);
    let wanted = needs_hook(setting);
    let entries = storage::read_optional(&archive.join("shared/links.txt"))?;
    let merged = manifest(&entries)
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let source = words.next()?;
            (words.next() == Some("${CLAUDE_HOME}/settings.json") && words.next() == Some("merge"))
                .then_some(source)
        })
        .collect::<Vec<_>>();
    // A sync first turns the link of merged settings into a file of this computer.
    let linked = file.is_symlink() && (merged.is_empty() || audit.mode == Mode::Apply);
    if linked && wanted {
        audit.notice(None, Status::Problem, format!("session_start = {setting} needs {path} as a file of this computer, not a link (merge in shared/links.txt)"));
        return Ok(());
    }
    let raw = storage::read_optional(&file)?;
    let settings =
        serde_json::from_str::<Value>(if raw.is_empty() { "{}" } else { &raw }).unwrap_or_default();
    let (Ok(present), Ok(next)) = (has_hook(&settings), updated(&settings, wanted)) else {
        audit.notice(None, Status::Problem, format!("{path} is not valid JSON or its hooks are not in the documented shape: session-start hook not checked"));
        return Ok(());
    };
    if next.is_none() {
        let state = if wanted {
            format!("hook in {path}")
        } else {
            "no hook".into()
        };
        audit.notice(
            None,
            Status::Fine,
            format!("session_start = {setting}: {state}"),
        );
    } else if linked {
        audit.notice(None, Status::Problem, format!("session_start = {setting}, but {path} is linked to the archive and has the session-start hook: delete the hook from the shared file or use merge in shared/links.txt"));
    } else {
        let (action, done) = match (wanted, present) {
            (false, _) => ("remove the session-start hook", "removed"),
            (true, true) => (
                "replace the session-start hook with the standard one",
                "replaced",
            ),
            (true, false) => ("add the session-start hook", "added"),
        };
        match audit.mode {
            Mode::Check => {
                let state = match (wanted, present) {
                    (false, _) => "the session-start hook is still there",
                    (true, true) => "the session-start hook is not the standard one",
                    (true, false) => "the session-start hook is missing",
                };
                audit.sync_solves(None, format!("session_start = {setting}, but {state}"));
            }
            Mode::Dry => audit.notice(
                None,
                Status::Planned,
                format!("would {action} in {path} (session_start = {setting})"),
            ),
            Mode::Apply => {
                let changed = file
                    .parent()
                    .filter(|_| wanted)
                    .map_or(Ok(()), fs::create_dir_all)
                    .map_err(Error::from)
                    .and_then(|()| change(wanted));
                match changed {
                    Ok(_) => audit.notice(
                        None,
                        Status::Done,
                        format!(
                            "{done} the session-start hook in {path} (session_start = {setting})"
                        ),
                    ),
                    Err(error) => audit.notice(
                        None,
                        Status::Problem,
                        format!("session-start hook not changed: {}", error.message),
                    ),
                }
            }
        }
    }
    let command = home().join(".local/bin/engramma");
    if wanted && (present || audit.mode == Mode::Apply) && !crate::program::executable(&command) {
        let message = format!(
            "the session-start hook runs {}, which is missing: the hook does nothing",
            short(&command)
        );
        // A sync links a missing command and leaves any other file alone.
        match audit.mode {
            Mode::Check if !command.exists() => audit.sync_solves(None, message),
            Mode::Dry if !command.exists() => {}
            _ => audit.notice(None, Status::Problem, message),
        }
    }
    for source in merged {
        if file_has_hook(&archive.join("shared").join(source)) {
            audit.notice(
                None,
                Status::Info,
                format!("shared/{source} in the archive still has a session-start hook: the merge ignores it, each computer chooses with session_start (delete it from that file, then eng save shared)"),
            );
        }
    }
    Ok(())
}
