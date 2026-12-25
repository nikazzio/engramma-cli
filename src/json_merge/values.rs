use super::{Event, Kind, Options, Side, Versions};
use serde_json::{Map, Value};
use std::{collections::BTreeMap, fmt::Write as _};

pub(super) fn equal(first: Option<&Value>, second: Option<&Value>) -> bool {
    match (first, second) {
        (None, None) => true,
        (Some(Value::Object(first)), Some(Value::Object(second))) => {
            first.len() == second.len()
                && first
                    .iter()
                    .all(|(key, value)| equal(Some(value), second.get(key)))
        }
        (Some(Value::Array(first)), Some(Value::Array(second))) => {
            first.len() == second.len()
                && first
                    .iter()
                    .zip(second)
                    .all(|(a, b)| equal(Some(a), Some(b)))
        }
        (Some(first), Some(second)) if first == second => true,
        (Some(first), Some(second)) => {
            fn integer(value: &Value) -> Option<i128> {
                value
                    .as_i64()
                    .map(i128::from)
                    .or_else(|| value.as_u64().map(i128::from))
                    .or_else(|| value.as_bool().map(i128::from))
            }
            match (
                integer(first),
                integer(second),
                first.as_f64(),
                second.as_f64(),
            ) {
                (Some(a), Some(b), _, _) => a == b,
                (Some(integer), None, _, Some(float)) | (None, Some(integer), Some(float), _) => {
                    float.fract() == 0.0 && float as i128 == integer
                }
                (None, None, Some(a), Some(b)) => a == b,
                _ => false,
            }
        }
        _ => false,
    }
}

fn ordered_keys<'a>(
    first: Option<&'a Map<String, Value>>,
    second: Option<&'a Map<String, Value>>,
) -> impl Iterator<Item = &'a String> {
    first.into_iter().flat_map(Map::keys).chain(
        second
            .into_iter()
            .flat_map(Map::keys)
            .filter(move |key| first.is_none_or(|map| !map.contains_key(*key))),
    )
}

pub(super) fn describe(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return "missing".into();
    };
    fn write_value(value: &Value, out: &mut String) {
        match value {
            Value::Object(fields) => {
                out.push('{');
                for (index, (key, value)) in fields.iter().enumerate() {
                    if index != 0 {
                        out.push_str(", ");
                    }
                    string(key, out);
                    out.push_str(": ");
                    write_value(value, out);
                }
                out.push('}');
            }
            Value::Array(values) => {
                out.push('[');
                for (index, value) in values.iter().enumerate() {
                    if index != 0 {
                        out.push_str(", ");
                    }
                    write_value(value, out);
                }
                out.push(']');
            }
            Value::String(value) => string(value, out),
            scalar => {
                let _ = write!(out, "{scalar}");
            }
        }
    }
    fn string(value: &str, out: &mut String) {
        let encoded = Value::String(value.to_owned()).to_string();
        for character in encoded.chars() {
            if character < '\u{7f}' {
                out.push(character);
            } else {
                for unit in character.encode_utf16(&mut [0; 2]) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
        }
    }
    let mut output = String::new();
    write_value(value, &mut output);
    if output.len() > 80 {
        output.truncate(77);
        output.push_str("...");
    }
    output
}

pub(super) fn merge(
    input: [Option<&Value>; 3],
    options: &Options<'_>,
    events: &mut Vec<Event>,
) -> [Option<Value>; 3] {
    walk(input, options, events, &mut Vec::new())
}

fn walk<'a>(
    input: [Option<&'a Value>; 3],
    options: &Options<'_>,
    events: &mut Vec<Event>,
    path: &mut Vec<&'a str>,
) -> [Option<Value>; 3] {
    let [archive, computer, base] = input;
    if equal(archive, computer) {
        return [archive.cloned(), computer.cloned(), archive.cloned()];
    }
    let objects = input.map(|v| v.and_then(Value::as_object));
    if let [Some(a), Some(c), b] = objects
        && (base.is_none() || b.is_some())
    {
        let mut new_fields: BTreeMap<&str, [Option<Value>; 3]> = BTreeMap::new();
        let walk_order = ordered_keys(Some(c), Some(a)).collect::<Vec<_>>();
        for &key in &walk_order {
            path.push(key);
            let merged = walk(
                objects.map(|side| side.and_then(|map| map.get(key))),
                options,
                events,
                path,
            );
            path.pop();
            new_fields.insert(key, merged);
        }
        return std::array::from_fn(|side| {
            let order = objects[side].into_iter().flat_map(Map::keys).chain(
                walk_order
                    .iter()
                    .copied()
                    .filter(|key| objects[side].is_none_or(|map| !map.contains_key(*key))),
            );
            let fields = order
                .filter_map(|key| {
                    new_fields
                        .get_mut(key.as_str())
                        .and_then(|values| values[side].take())
                        .map(|value| (key.to_owned(), value))
                })
                .collect();
            Some(Value::Object(fields))
        });
    }
    let name = path.join(".");
    let choose = options
        .choices
        .get(&name)
        .filter(|choice| {
            equal(archive, choice.reviewed.archive.as_ref())
                && equal(computer, choice.reviewed.computer.as_ref())
        })
        .map(|choice| choice.side);
    let decision = if equal(archive, base) {
        Some((Kind::Adopted, computer))
    } else if equal(computer, base) {
        Some((Kind::Applied, archive))
    } else {
        match choose {
            Some(Side::Computer) => Some((Kind::Adopted, computer)),
            Some(Side::Archive) => Some((Kind::Applied, archive)),
            None => None,
        }
    };
    if let Some((kind, value)) = decision {
        events.push(Event {
            kind,
            path: name,
            detail: String::new(),
            versions: None,
        });
        return std::array::from_fn(|_| value.cloned());
    }
    events.push(Event {
        kind: Kind::Conflict,
        path: name,
        detail: String::new(),
        versions: Some(Versions {
            archive: archive.cloned(),
            computer: computer.cloned(),
        }),
    });
    input.map(|entry| entry.cloned())
}
