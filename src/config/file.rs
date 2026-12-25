//! Settings as they are written: the file of this computer and the shared table
//! of the archive. Both keep the comments and the order of the user.
use super::{SETTINGS, Setting};
use crate::{Error, Result};
use std::collections::BTreeMap;
use toml_edit::{DocumentMut, Item, Table, Value};

#[derive(Default)]
pub(super) struct Values {
    values: BTreeMap<String, Value>,
    /// Why the file could not be read.
    error: Option<String>,
}

fn parse(text: &str) -> Result<DocumentMut> {
    text.parse::<DocumentMut>().map_err(|error| {
        let line = error
            .span()
            .map_or(1, |span| text[..span.start].matches('\n').count() + 1);
        Error::fail(format!("line {line}: {}", error.message()))
    })
}

fn read(text: &str, table: impl FnOnce(&DocumentMut) -> Option<&Table>) -> Values {
    match parse(text) {
        Ok(document) => Values {
            values: table(&document)
                .into_iter()
                .flat_map(Table::iter)
                .map(|(key, item)| {
                    // A nested table is never the value of a setting.
                    let value = item.as_value().cloned().unwrap_or_else(|| "[table]".into());
                    (key.to_owned(), value)
                })
                .collect(),
            error: None,
        },
        Err(error) => Values {
            values: BTreeMap::new(),
            error: Some(error.message),
        },
    }
}

pub(super) fn computer(text: &str) -> Values {
    read(text, |document| Some(document.as_table()))
}

/// The archive reports a file that cannot be read.
pub(super) fn shared(text: &str) -> Values {
    let mut values = read(text, |document| document.get("settings")?.as_table());
    values.error = None;
    values
}

/// Text of a value of the type that the setting has.
fn text(setting: &Setting, value: &Value) -> Option<String> {
    if setting.numeric() {
        value.as_integer().map(|number| number.to_string())
    } else if setting.choices() == ["true", "false"] {
        value.as_bool().map(|flag| flag.to_string())
    } else {
        value.as_str().map(str::to_owned)
    }
}

impl Values {
    pub(super) fn contains(&self, key: &str) -> bool {
        self.values.contains_key(key)
    }

    pub(super) fn valid(&self, setting: &Setting) -> Option<String> {
        text(setting, self.values.get(setting.key)?).filter(|value| setting.accepts(value))
    }

    /// `used` tells the value in use instead of an invalid one.
    pub(super) fn problems(&self, file: &str, used: impl Fn(&Setting) -> String) -> Vec<String> {
        let mut problems = Vec::new();
        if let Some(error) = &self.error {
            problems.push(format!("{file}, {error}. None of its settings is in use"));
        }
        for (key, value) in &self.values {
            match SETTINGS.iter().find(|setting| setting.key == key) {
                None => problems.push(format!("unknown key '{key}' in {file}")),
                Some(setting) if self.valid(setting).is_none() => {
                    let mut value = value.clone();
                    value.decor_mut().clear();
                    problems.push(format!(
                        "{key} = {value} in {file} is not valid (expected {}): using {}",
                        setting.expected,
                        used(setting)
                    ));
                }
                Some(_) => {}
            }
        }
        // Names and values come from a file: they must not act on the terminal.
        problems
            .iter()
            .map(|problem| crate::conflicts::shown_key(problem))
            .collect()
    }
}

/// Changes one line of the settings of this computer. The template keeps every
/// key as a comment: setting it uses that line, and unsetting it restores it.
pub(super) fn rewrite(text: &str, setting: &Setting, value: Option<&str>) -> Result<String> {
    parse(text)?;
    let names = |line: &str| {
        line.split_once('=')
            .is_some_and(|(key, _)| key.trim().trim_matches('"') == setting.key)
    };
    let lines = text.lines().collect::<Vec<_>>();
    let active = lines.iter().position(|line| names(line));
    let commented = || {
        lines
            .iter()
            .position(|line| line.strip_prefix('#').is_some_and(names))
    };
    let target = active.or_else(|| value.and_then(|_| commented()));
    let entry = |line: &str| {
        let entry = format!(
            "{}{} = {}",
            if value.is_some() { "" } else { "# " },
            setting.key,
            setting.literal(value.unwrap_or(setting.default))
        );
        match comment(line.strip_prefix('#').unwrap_or(line)) {
            Some(comment) => format!("{entry:<34} {comment}"),
            None => entry,
        }
    };
    let mut updated = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            if Some(index) == target {
                entry(line)
            } else {
                (*line).to_owned()
            }
        })
        .collect::<Vec<_>>();
    if target.is_none() && value.is_some() {
        // Before the first table, so that the key stays a setting.
        let end = lines
            .iter()
            .position(|line| line.trim_start().starts_with('['))
            .unwrap_or(lines.len());
        updated.insert(end, entry(""));
    }
    let mut updated = updated.join("\n");
    updated.push('\n');
    parse(&updated)?;
    Ok(updated)
}

/// Comment after the value of a line, with its mark.
fn comment(line: &str) -> Option<String> {
    let document = line.parse::<DocumentMut>().ok()?;
    let (_, item) = document.iter().next()?;
    let suffix = item
        .as_value()?
        .decor()
        .suffix()?
        .as_str()?
        .trim()
        .to_owned();
    (!suffix.is_empty()).then_some(suffix)
}

/// Changes one key of the shared settings and nothing else of the archive file.
pub(super) fn share(text: &str, setting: &Setting, value: Option<&str>) -> Result<String> {
    let mut document = parse(text)?;
    let table = document
        .entry("settings")
        .or_insert(Item::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| Error::fail("settings is not a table"))?;
    match value {
        Some(value) => {
            let mut value = setting.literal(value);
            if let Some(old) = table.get(setting.key).and_then(Item::as_value) {
                *value.decor_mut() = old.decor().clone();
            }
            table[setting.key] = Item::Value(value);
        }
        None => {
            table.remove(setting.key);
            if table.is_empty() {
                document.remove("settings");
            }
        }
    }
    Ok(document.to_string())
}
