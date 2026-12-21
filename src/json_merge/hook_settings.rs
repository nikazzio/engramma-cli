use super::values::equal;
use regex::Regex;
use serde_json::{Map, Value};
use std::sync::OnceLock;

pub(super) fn is_session_hook(command: &str) -> bool {
    static HOOK: OnceLock<Option<Regex>> = OnceLock::new();
    HOOK.get_or_init(|| Regex::new(r"\b(?:engramma|eng) session-start\b").ok())
        .as_ref()
        .is_some_and(|pattern| pattern.is_match(command))
}

fn events(settings: &Value) -> Option<&Map<String, Value>> {
    let hooks = settings.get("hooks")?.as_object()?;
    valid_events(hooks).then_some(hooks)
}

fn valid_events(hooks: &Map<String, Value>) -> bool {
    hooks.values().all(|groups| {
        groups.as_array().is_some_and(|groups| {
            groups.iter().all(|group| {
                group
                    .as_object()
                    .and_then(|group| group.get("hooks"))
                    .is_some_and(Value::is_array)
            })
        })
    })
}

fn hidden(hook: &Value, matches: &impl Fn(&str) -> bool) -> bool {
    hook.get("command")
        .and_then(Value::as_str)
        .is_some_and(matches)
}

pub(super) fn without(settings: Option<&Value>, matches: &impl Fn(&str) -> bool) -> Option<Value> {
    let settings = settings?;
    let Some(events) = events(settings) else {
        return Some(settings.clone());
    };
    let mut visible = events.clone();
    visible.retain(|_, groups| {
        let Some(groups) = groups.as_array_mut() else {
            return true;
        };
        groups.retain_mut(|group| {
            let Some(hooks) = group.get_mut("hooks").and_then(Value::as_array_mut) else {
                return true;
            };
            hooks.retain(|hook| !hidden(hook, matches));
            !hooks.is_empty()
        });
        !groups.is_empty()
    });
    let mut result = settings.clone();
    if let Some(result) = result.as_object_mut() {
        if visible.is_empty() {
            result.shift_remove("hooks");
        } else {
            result.insert("hooks".into(), Value::Object(visible));
        }
    }
    Some(result)
}

fn group_keys_equal(first: &Map<String, Value>, second: &Map<String, Value>) -> bool {
    first.len() == second.len()
        && first
            .iter()
            .all(|(key, value)| key == "hooks" || equal(Some(value), second.get(key)))
}

fn matching_group(
    groups: &[Value],
    original: &Map<String, Value>,
    visible: &[&Value],
) -> Option<usize> {
    if visible.is_empty() {
        return None;
    }
    let mut best = None;
    let mut best_count = 0;
    for (index, group) in groups.iter().enumerate() {
        let Some(group) = group
            .as_object()
            .filter(|group| group_keys_equal(group, original))
        else {
            continue;
        };
        let Some(hooks) = group.get("hooks").and_then(Value::as_array) else {
            continue;
        };
        if hooks.len() == visible.len()
            && hooks
                .iter()
                .zip(visible)
                .all(|(a, b)| equal(Some(a), Some(*b)))
        {
            return Some(index);
        }
        let count = visible
            .iter()
            .filter(|hook| {
                hooks
                    .iter()
                    .any(|candidate| equal(Some(candidate), Some(**hook)))
            })
            .count();
        if count > best_count {
            best = Some(index);
            best_count = count;
        }
    }
    best
}

pub(super) fn restore(
    mut merged: Option<Value>,
    original: Option<&Value>,
    matches: &impl Fn(&str) -> bool,
) -> Option<Value> {
    let Some(original) = original else {
        return merged;
    };
    let Some(original_events) = events(original) else {
        return merged;
    };
    if merged.is_none() {
        return merged;
    }
    if equal(merged.as_ref(), without(Some(original), matches).as_ref()) {
        return Some(original.clone());
    }
    let Some(root) = merged.as_mut().and_then(Value::as_object_mut) else {
        return merged;
    };
    let mut result_events = match root.get("hooks") {
        Some(Value::Object(hooks)) if valid_events(hooks) => hooks.clone(),
        None => Map::new(),
        _ => return merged,
    };
    let mut restored = false;
    for (event, groups) in original_events {
        let Some(groups) = groups.as_array() else {
            continue;
        };
        for (position, group) in groups.iter().enumerate() {
            let Some(group) = group.as_object() else {
                continue;
            };
            let Some(hooks) = group.get("hooks").and_then(Value::as_array) else {
                continue;
            };
            let mut hidden_hooks = Vec::new();
            let mut visible = Vec::new();
            for (index, hook) in hooks.iter().enumerate() {
                if hidden(hook, matches) {
                    hidden_hooks.push((index, hook));
                } else {
                    visible.push(hook);
                }
            }
            if hidden_hooks.is_empty() {
                continue;
            }
            let Some(target_groups) = result_events
                .entry(event.clone())
                .or_insert_with(|| Value::Array(Vec::new()))
                .as_array_mut()
            else {
                continue;
            };
            restored = true;
            let target = matching_group(target_groups, group, &visible)
                .and_then(|index| target_groups.get_mut(index))
                .and_then(|group| group.get_mut("hooks"))
                .and_then(Value::as_array_mut);
            if let Some(target) = target {
                for (index, hook) in hidden_hooks {
                    target.insert(index.min(target.len()), hook.clone());
                }
            } else {
                let mut new_group = group.clone();
                new_group.insert(
                    "hooks".into(),
                    Value::Array(
                        hidden_hooks
                            .into_iter()
                            .map(|(_, hook)| hook.clone())
                            .collect(),
                    ),
                );
                target_groups.insert(position.min(target_groups.len()), Value::Object(new_group));
            }
        }
    }
    if restored {
        root.insert("hooks".into(), Value::Object(result_events));
    }
    merged
}
