use super::{Event, Kind, Options, hook_settings, plan, values, without_local};
use crate::{
    Error, Result, config, destination,
    storage::{self, Prepared, Snapshot},
};
use serde_json::Value;
use std::{
    fs::{self, OpenOptions},
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Dry,
    Run,
    Convert,
}

pub(crate) fn destination_state(computer: &Path, state: &Path) -> Result<PathBuf> {
    let parent = computer
        .parent()
        .ok_or_else(|| Error::fail("cannot access the merge state"))?;
    let name = computer
        .file_name()
        .ok_or_else(|| Error::fail("cannot access the merge state"))?;
    let local = destination::resolve(parent)?.join(name);
    Ok(state.join("merge").join(storage::path_hash(&local)?))
}

pub(super) fn state_path(
    archive: &Path,
    source: &Path,
    computer: &Path,
    state: &Path,
) -> Result<PathBuf> {
    let archive = destination::resolve(archive)?;
    let source = destination::resolve(source)?;
    let directory = destination_state(computer, state)?;
    let base = |source: &Path| -> Result<PathBuf> {
        let mut identity = archive.as_os_str().as_bytes().to_vec();
        identity.push(0);
        identity.extend_from_slice(source.as_os_str().as_bytes());
        Ok(directory.join(format!("{}.json", storage::hash(&identity)?)))
    };
    let current = base(&source)?;
    // The base of a file merged when the folder was called `global` is still its own.
    if !current.exists()
        && let Ok(relative) = source.strip_prefix(archive.join("shared"))
    {
        let former = base(&archive.join("global").join(relative))?;
        if former.exists() {
            return Ok(former);
        }
    }
    Ok(current)
}

fn event(kind: Kind, detail: impl Into<String>) -> Vec<Event> {
    vec![Event {
        kind,
        path: String::new(),
        detail: detail.into(),
        versions: None,
    }]
}

fn load(snapshot: &Snapshot) -> serde_json::Result<Option<Value>> {
    snapshot.bytes().map(serde_json::from_slice).transpose()
}

fn publish(changes: Vec<(&str, Snapshot, Vec<u8>)>) -> Result<()> {
    publish_with(changes, |_, file| file.publish())
}

pub(super) fn publish_with(
    changes: Vec<(&str, Snapshot, Vec<u8>)>,
    mut install: impl FnMut(&str, Prepared) -> std::io::Result<()>,
) -> Result<()> {
    let mut prepared: Vec<(&str, Prepared)> = Vec::new();
    for (label, original, bytes) in changes {
        let next = original
            .prepare_merge(&bytes)
            .map_err(|_| Error::fail("original copies kept"))?;
        prepared.push((label, next));
    }
    let mut published = Vec::new();
    for (label, file) in prepared {
        if install(label, file).is_err() {
            return Err(if published.is_empty() {
                Error::fail("original copies kept")
            } else {
                Error::fail(format!("already updated: {}", published.join(", ")))
            });
        }
        published.push(label);
    }
    Ok(())
}

fn encode(value: &Value) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|_| Error::fail("cannot encode merged settings"))?;
    bytes.push(10);
    Ok(bytes)
}

pub(crate) fn merge_file(
    archive: &Path,
    source: &Path,
    computer: &Path,
    legacy_base: &Path,
    mode: Mode,
    options: &Options<'_>,
) -> Result<Vec<Event>> {
    let state = config::directory("XDG_STATE_HOME", ".local/state").join("engramma");
    let base = state_path(archive, source, computer, &state)
        .map_err(|_| Error::fail("cannot access the merge state"))?;
    merge_at(source, computer, &base, Some(legacy_base), mode, options)
}

pub(super) fn merge_at(
    source: &Path,
    computer: &Path,
    base: &Path,
    legacy_base: Option<&Path>,
    mode: Mode,
    options: &Options<'_>,
) -> Result<Vec<Event>> {
    let parent = base
        .parent()
        .ok_or_else(|| Error::fail("cannot access the merge state"))?;
    let _locked = if mode == Mode::Dry || legacy_base.is_none() {
        None
    } else {
        let lock = (|| {
            fs::create_dir_all(parent)?;
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .mode(0o600)
                .open(parent.join("lock"))?;
            storage::lock(file, 0)
        })()
        .map_err(|_| Error::fail("cannot access the merge state"))?;
        Some(lock)
    };
    let source_copy = Snapshot::read(source).map_err(|_| Error::fail("cannot read the copies"))?;
    let base_copy = Snapshot::read(base).map_err(|_| Error::fail("cannot read the copies"))?;
    let computer_copy = if mode == Mode::Convert {
        Snapshot::read_link_to(computer, source).map_err(|_| Error::fail("the link has changed"))?
    } else {
        Snapshot::read(computer).map_err(|_| Error::fail("cannot read the copies"))?
    };
    let snapshots = [source_copy, computer_copy, base_copy];
    let [Ok(source_data), Ok(computer_data), Ok(base_data)] = snapshots.each_ref().map(load) else {
        return Ok(event(Kind::Invalid, "file not readable as JSON"));
    };
    let Some(source_data) = source_data else {
        return Ok(event(
            Kind::Invalid,
            format!("{} does not exist", source.display()),
        ));
    };
    if let Some(legacy_base) = legacy_base
        && base_data.is_none()
    {
        if let Ok(entries) = fs::read_dir(parent)
            && entries.flatten().any(|entry| {
                entry.path() != base && entry.path().extension().is_some_and(|ext| ext == "json")
            })
        {
            return Ok(event(
                Kind::Blocked,
                "settings already managed from another source; choose a separate destination",
            ));
        }
        if legacy_base.symlink_metadata().is_ok()
            && mode != Mode::Convert
            && computer_data.is_some()
            && !values::equal(computer_data.as_ref(), Some(&source_data))
        {
            return Ok(event(
                Kind::Blocked,
                "previous base without a verifiable source; compare and align the two copies",
            ));
        }
    }
    if mode == Mode::Convert {
        let [source_copy, computer_copy, base_copy] = snapshots;
        let excluded = |command: &str| {
            options
                .excluded
                .iter()
                .any(|text| !text.is_empty() && command.contains(text))
        };
        let visible = without_local(if options.excluded.is_empty() {
            Some(source_data.clone())
        } else {
            hook_settings::without(Some(&source_data), &excluded)
        })
        .ok_or_else(|| Error::fail("cannot read the archive copy"))?;
        let encoded = encode(&visible)?;
        let converted = if values::equal(Some(&visible), Some(&source_data)) {
            source_copy.bytes().unwrap_or_default().to_vec()
        } else {
            encoded.clone()
        };
        publish(vec![
            ("base", base_copy, encoded),
            ("computer", computer_copy, converted),
        ])?;
        return Ok(Vec::new());
    }
    let before = [
        Some(&source_data),
        computer_data.as_ref(),
        base_data.as_ref(),
    ];
    let (after, events) = plan(before, options);
    if mode == Mode::Run {
        let mut changes = Vec::new();
        for ((label, original), (before, after)) in ["archive", "computer", "base"]
            .into_iter()
            .zip(snapshots)
            .zip(before.into_iter().zip(after))
        {
            if let Some(after) = after
                && !values::equal(before, Some(&after))
            {
                changes.push((label, original, encode(&after)?));
            }
        }
        publish(changes)?;
    }
    Ok(events)
}
