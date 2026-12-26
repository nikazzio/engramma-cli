//! Settings as they are written: the file of this computer and the shared table
//! of the archive. Both keep the comments and the order of the user.
use super::{SETTINGS, Setting};
use crate::{Error, Result};
use std::collections::BTreeMap;
use toml_edit::{Document, DocumentMut, Item, Table, TableLike, Value};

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

fn read(text: &str, table: impl FnOnce(&DocumentMut) -> Option<&dyn TableLike>) -> Values {
    match parse(text) {
        Ok(document) => Values {
            values: table(&document)
                .into_iter()
                .flat_map(|table| table.iter())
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
    let mut values = read(text, |document| document.get("settings")?.as_table_like());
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

type Lines = std::ops::RangeInclusive<usize>;

/// Lines of the keys of a table that hold a value.
fn value_lines<'a>(text: &str, table: &'a Table) -> Vec<(&'a str, Lines)> {
    let line = |offset: usize| text[..offset].matches('\n').count();
    table
        .iter()
        .filter_map(|(name, item)| {
            let start = table.key(name)?.span()?.start;
            let end = item.as_value()?.span()?.end;
            Some((name, line(start)..=line(end)))
        })
        .collect()
}

/// Changes one key of the settings of this computer. The template keeps every
/// key as a comment: setting it uses that line, and unsetting it restores it.
pub(super) fn rewrite(text: &str, setting: &Setting, value: Option<&str>) -> Result<String> {
    parse(text)?;
    let document = Document::parse(text).map_err(|error| Error::fail(error.message()))?;
    let values = value_lines(text, document.as_table());
    let lines = text.lines().collect::<Vec<_>>();
    let free = |index: &usize| !values.iter().any(|(_, range)| range.contains(index));
    // The settings end at the first table.
    let end = (0..lines.len())
        .filter(free)
        .find(|&index| lines[index].trim_start().starts_with('['))
        .unwrap_or(lines.len());
    let commented = |index: &usize| {
        lines[*index]
            .strip_prefix('#')
            // A note that starts like the setting is not a value.
            .and_then(|line| parse(line).ok())
            .is_some_and(|line| line.contains_key(setting.key))
    };
    let active = values
        .iter()
        .find(|(name, _)| *name == setting.key)
        .map(|(_, range)| range.clone());
    let target = match (active, value) {
        (Some(range), _) => *range.start()..range.end() + 1,
        (None, None) => return Ok(text.to_owned()),
        // A new key goes before the first table, so that it stays a setting.
        (None, Some(_)) => (0..end)
            .filter(free)
            .find(commented)
            .map_or(end..end, |index| index..index + 1),
    };
    let old = lines[target.clone()].join("\n");
    let mut entry = format!(
        "{}{} = {}",
        if value.is_some() { "" } else { "# " },
        setting.key,
        setting.literal(value.unwrap_or(setting.default))
    );
    if let Some(comment) = comment(old.strip_prefix('#').unwrap_or(&old)) {
        entry = format!("{entry:<34} {comment}");
    }
    let mut updated = [&lines[..target.start], &[&entry], &lines[target.end..]]
        .concat()
        .join("\n");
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
    let Some(value) = value else {
        return unshare(text, setting);
    };
    let table = document
        .entry("settings")
        .or_insert(Item::Table(Table::new()))
        .as_table_like_mut()
        .ok_or_else(|| Error::fail("settings is not a table"))?;
    let mut value = setting.literal(value);
    if let Some(old) = table.get(setting.key).and_then(Item::as_value) {
        *value.decor_mut() = old.decor().clone();
    }
    table.insert(setting.key, Item::Value(value));
    Ok(document.to_string())
}

/// Removes the lines of the key. The comments around it stay, with their table.
fn unshare(text: &str, setting: &Setting) -> Result<String> {
    let document = Document::parse(text).map_err(|error| Error::fail(error.message()))?;
    let Some(item) = document.get("settings") else {
        return Ok(text.to_owned());
    };
    let Some(table) = item.as_table() else {
        // `settings = { … }` has everything on its line.
        let mut updated = parse(text)?;
        updated["settings"]
            .as_table_like_mut()
            .ok_or_else(|| Error::fail("settings is not a table"))?
            .remove(setting.key);
        return Ok(updated.to_string());
    };
    let Some((_, range)) = value_lines(text, table)
        .into_iter()
        .find(|(name, _)| *name == setting.key)
    else {
        return Ok(text.to_owned());
    };
    let comments = |prefix: Option<&toml_edit::RawString>| {
        prefix
            .and_then(|prefix| prefix.span())
            .is_some_and(|span| text[span].contains('#'))
    };
    let explained = comments(table.decor().prefix())
        || comments(
            table
                .key(setting.key)
                .and_then(|key| key.leaf_decor().prefix()),
        );
    let kept = text
        .split_inclusive('\n')
        .enumerate()
        .filter(|(index, _)| !range.contains(index))
        .map(|(_, line)| line)
        .collect::<String>();
    let mut updated = parse(&kept)?;
    let empty = updated
        .get("settings")
        .and_then(Item::as_table)
        .is_some_and(Table::is_empty);
    if empty && !explained {
        updated.remove("settings");
        return Ok(updated.to_string());
    }
    Ok(kept)
}
