mod files;
mod hook_settings;
mod values;

pub(crate) use files::{Mode, destination_state, merge_file};

use serde_json::{Map, Value};
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Applied,
    Adopted,
    Conflict,
    Invalid,
    Blocked,
}

pub(crate) struct Event {
    pub(crate) kind: Kind,
    pub(crate) path: String,
    pub(crate) detail: String,
    /// Both values of a conflicting key.
    pub(crate) versions: Option<Versions>,
}

/// Archive and computer values of one key. They can hold secrets, so they are shown
/// only in a terminal, never in logs or JSON.
#[derive(Clone)]
pub(crate) struct Versions {
    pub(crate) archive: Option<Value>,
    pub(crate) computer: Option<Value>,
}

impl Versions {
    pub(crate) fn summary(&self) -> String {
        format!(
            "engramma {} | computer {}",
            values::describe(self.archive.as_ref()),
            values::describe(self.computer.as_ref())
        )
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Side {
    Archive,
    Computer,
}

/// The side to keep for one key, valid only while both sides hold the reviewed values.
pub(crate) struct Choice {
    pub(crate) side: Side,
    pub(crate) reviewed: Versions,
}

pub(crate) type Choices = BTreeMap<String, Choice>;

pub(crate) struct Options<'a> {
    pub(crate) excluded: &'a [String],
    pub(crate) choices: &'a Choices,
}

fn without_local(mut value: Option<Value>) -> Option<Value> {
    if let Some(root) = value.as_mut().and_then(Value::as_object_mut)
        && let Some(section) = root.get_mut("permissions").and_then(Value::as_object_mut)
        && section.shift_remove("additionalDirectories").is_some()
        && section.is_empty()
    {
        root.shift_remove("permissions");
    }
    value
}

fn with_local(mut merged: Option<Value>, original: Option<&Value>) -> Option<Value> {
    if let Some(root) = merged.as_mut().and_then(Value::as_object_mut)
        && let Some(original) = original
            .and_then(|value| value.get("permissions"))
            .and_then(Value::as_object)
        && let Some(local) = original.get("additionalDirectories")
    {
        let current = root.get("permissions").and_then(Value::as_object);
        let mut section = Map::new();
        for key in original
            .keys()
            .chain(current.into_iter().flat_map(Map::keys))
        {
            if key == "additionalDirectories" {
                section.insert(key.to_owned(), local.clone());
            } else if !section.contains_key(key)
                && let Some(value) = current.and_then(|map| map.get(key))
            {
                section.insert(key.to_owned(), value.clone());
            }
        }
        root.insert("permissions".into(), Value::Object(section));
    }
    merged
}

fn plan(input: [Option<&Value>; 3], options: &Options<'_>) -> ([Option<Value>; 3], Vec<Event>) {
    let [archive, original, original_base] = input;
    let excluded = |command: &str| {
        options
            .excluded
            .iter()
            .any(|text| !text.is_empty() && command.contains(text))
    };
    let hidden = |command: &str| excluded(command) || hook_settings::is_session_hook(command);
    let (computer, base) = if original.is_none() {
        (archive, archive)
    } else {
        let shared = without_local(hook_settings::without(original, &hidden));
        (
            original,
            if shared
                .as_ref()
                .and_then(Value::as_object)
                .is_some_and(Map::is_empty)
            {
                None
            } else {
                original_base
            },
        )
    };
    let visible_computer = if options.excluded.is_empty() {
        computer.cloned()
    } else {
        hook_settings::without(computer, &excluded)
    };
    let visible = [
        without_local(hook_settings::without(archive, &hidden)),
        without_local(hook_settings::without(visible_computer.as_ref(), &hidden)),
        without_local(hook_settings::without(base, &hidden)),
    ];
    let mut events = Vec::new();
    let [new_archive, new_computer, new_base] =
        values::merge(visible.each_ref().map(Option::as_ref), options, &mut events);
    let new_archive = with_local(
        hook_settings::restore(new_archive, archive, &hidden),
        archive,
    );
    let local_hooks = if original.is_some() {
        visible_computer.as_ref()
    } else {
        None
    };
    let new_computer = with_local(
        hook_settings::restore(new_computer, local_hooks, &hook_settings::is_session_hook),
        original,
    );
    if original.is_some() && !values::equal(visible_computer.as_ref(), computer) {
        events.push(Event {
            kind: Kind::Applied,
            path: "hooks".into(),
            detail: "hooks of integrations off on this computer removed".into(),
            versions: None,
        });
    }
    ([new_archive, new_computer, new_base], events)
}

#[cfg(test)]
mod tests;
