use super::{
    Choice, Choices, Event, Kind, Mode, Options, Side, Versions, destination_state,
    files::{merge_at, publish_with, state_path},
    plan,
};
use crate::storage::Snapshot;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    path::PathBuf,
};

struct Fixture {
    dir: tempfile::TempDir,
    paths: [PathBuf; 3],
}

impl Fixture {
    fn new(input: [Option<Value>; 3]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let paths =
            ["archive.json", "computer.json", "base.json"].map(|name| dir.path().join(name));
        for (path, value) in paths.iter().zip(input) {
            if let Some(value) = value {
                fs::write(path, value.to_string()).unwrap();
            }
        }
        Self { dir, paths }
    }

    fn merge(&self, excluded: &[String], choices: Choices) -> Vec<Event> {
        let [archive, computer, base] = &self.paths;
        merge_at(
            archive,
            computer,
            base,
            None,
            Mode::Run,
            &Options {
                excluded,
                choices: &choices,
            },
        )
        .unwrap_or_else(|error| panic!("{}", error.message))
    }

    fn run(&self) -> Vec<Event> {
        self.merge(&[], BTreeMap::new())
    }

    fn data(&self, index: usize) -> Value {
        serde_json::from_slice(&fs::read(&self.paths[index]).unwrap()).unwrap()
    }
}

fn hook(command: &str) -> Value {
    json!({"type": "command", "command": command})
}

fn archive_hooks() -> Value {
    json!({
        "theme": "dark",
        "hooks": {
            "SessionStart": [
                {"hooks": [hook("notify.sh")]},
                {"matcher":"startup","hooks":[hook("bash ~/.claude/hooks/other-agent-state.sh")]}
            ],
            "PreToolUse": [{"matcher":"*","hooks":[hook("~/.other/agent-hooks/hook.sh"),hook("guard.sh")]}],
            "Stop": [{"hooks":[hook("~/.other/agent-hooks/hook.sh")]}]
        }
    })
}

fn visible_hooks() -> Value {
    json!({
        "theme":"dark",
        "hooks":{
            "SessionStart":[{"hooks":[hook("notify.sh")]}],
            "PreToolUse":[{"matcher":"*","hooks":[hook("guard.sh")]}]
        }
    })
}

fn exclude(fixture: &Fixture) -> Vec<Event> {
    fixture.merge(
        &["other-agent-state".into(), "/.other/agent-hooks/".into()],
        BTreeMap::new(),
    )
}

const SESSION: &str = "[ ! -x ~/.local/bin/engramma ] || ~/.local/bin/engramma session-start";

fn local_hook(mut shared: Value) -> Value {
    shared["hooks"] = json!({"SessionStart":[{"hooks":[hook(SESSION)]}]});
    shared
}

#[test]
fn choice_follows_key() {
    let fixture = Fixture::new([
        Some(json!({"x":1,"y":1})),
        Some(json!({"x":2,"y":2})),
        Some(json!({"x":0,"y":0})),
    ]);
    fixture.merge(&[], keep_computer("y", json!(1), json!(2)));
    assert_eq!(fixture.data(0), json!({"x":1,"y":2}));
    assert_eq!(fixture.data(1), json!({"x":2,"y":2}));
}

fn keep_computer(key: &str, archive: Value, computer: Value) -> Choices {
    let reviewed = Versions {
        archive: Some(archive),
        computer: Some(computer),
    };
    BTreeMap::from([(
        key.into(),
        Choice {
            side: Side::Computer,
            reviewed,
        },
    )])
}

#[test]
fn choice_does_not_cover_a_value_changed_after_the_review() {
    let fixture = Fixture::new([
        Some(json!({"x":3})),
        Some(json!({"x":2})),
        Some(json!({"x":0})),
    ]);
    let events = fixture.merge(&[], keep_computer("x", json!(1), json!(2)));
    assert!(matches!(
        events[..],
        [Event {
            kind: Kind::Conflict,
            ..
        }]
    ));
    assert_eq!(fixture.data(0), json!({"x":3}));
    assert_eq!(fixture.data(1), json!({"x":2}));
}

#[test]
fn empty_computer_does_not_empty_archive() {
    let shared = json!({"a":1,"b":2});
    let fixture = Fixture::new([Some(shared.clone()), Some(json!({})), Some(shared.clone())]);
    assert!(
        fixture
            .run()
            .iter()
            .any(|event| event.kind == Kind::Applied)
    );
    assert_eq!(fixture.data(0), shared);
    assert_eq!(fixture.data(1), shared);
}

#[test]
fn removed_key_is_adopted() {
    let before = json!({"a":1,"b":2});
    let after = json!({"a":1});
    let fixture = Fixture::new([Some(before.clone()), Some(after.clone()), Some(before)]);
    fixture.run();
    assert_eq!(fixture.data(0), after);
}

#[test]
fn partial_publication_keeps_original_base_and_retries() {
    let before = [
        json!({"archived":1,"local":0}),
        json!({"archived":0,"local":2}),
        json!({"archived":0,"local":0}),
    ];
    let fixture = Fixture::new(before.clone().map(Some));
    let choices = BTreeMap::new();
    let (after, _) = plan(
        before.each_ref().map(Some),
        &Options {
            excluded: &[],
            choices: &choices,
        },
    );
    let changes = ["archive", "computer", "base"]
        .into_iter()
        .zip(&fixture.paths)
        .zip(after)
        .map(|((name, path), value)| {
            (
                name,
                Snapshot::read(path).unwrap(),
                value.unwrap().to_string().into_bytes(),
            )
        })
        .collect();
    let error = publish_with(changes, |name, prepared| {
        if name == "computer" {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        prepared.publish()
    })
    .err()
    .unwrap();
    assert_eq!(error.message, "already updated: archive");
    assert_eq!(fixture.data(0), json!({"archived":1,"local":2}));
    assert_eq!(fixture.data(1), before[1]);
    assert_eq!(fixture.data(2), before[2]);
    assert_eq!(fs::read_dir(fixture.dir.path()).unwrap().count(), 3);
    fixture.run();
    for (index, _) in before.iter().enumerate() {
        assert_eq!(fixture.data(index), json!({"archived":1,"local":2}));
    }
}

#[test]
fn new_computer_gets_only_visible_hooks() {
    let fixture = Fixture::new([Some(archive_hooks()), None, None]);
    exclude(&fixture);
    assert_eq!(fixture.data(0), archive_hooks());
    assert_eq!(fixture.data(1), visible_hooks());
    assert_eq!(fixture.data(2), visible_hooks());
}

#[test]
fn unchanged_visible_hooks_leave_archive_bytes_unchanged() {
    let fixture = Fixture::new([
        Some(archive_hooks()),
        Some(visible_hooks()),
        Some(visible_hooks()),
    ]);
    let bytes = fs::read(&fixture.paths[0]).unwrap();
    assert!(exclude(&fixture).is_empty());
    assert_eq!(fs::read(&fixture.paths[0]).unwrap(), bytes);
}

#[test]
fn changed_excluded_hooks_do_not_reach_computer() {
    let mut archive = archive_hooks();
    archive["hooks"]["Stop"][0]["hooks"]
        .as_array_mut()
        .unwrap()
        .push(hook("~/.other/agent-hooks/second.sh"));
    let fixture = Fixture::new([
        Some(archive.clone()),
        Some(visible_hooks()),
        Some(visible_hooks()),
    ]);
    assert!(exclude(&fixture).is_empty());
    assert_eq!(fixture.data(0), archive);
    assert_eq!(fixture.data(1), visible_hooks());
}

#[test]
fn computer_changes_keep_excluded_archive_hooks() {
    let mut computer = visible_hooks();
    computer["theme"] = json!("auto");
    computer["hooks"]["PreToolUse"][0]["hooks"]
        .as_array_mut()
        .unwrap()
        .push(hook("lint.sh"));
    let fixture = Fixture::new([
        Some(archive_hooks()),
        Some(computer.clone()),
        Some(visible_hooks()),
    ]);
    exclude(&fixture);
    let mut expected = archive_hooks();
    expected["theme"] = json!("auto");
    expected["hooks"]["PreToolUse"][0]["hooks"]
        .as_array_mut()
        .unwrap()
        .push(hook("lint.sh"));
    assert_eq!(fixture.data(0), expected);
    assert_eq!(fixture.data(1), computer);
}

#[test]
fn removed_visible_hook_keeps_excluded_group_in_place() {
    let mut computer = visible_hooks();
    computer["hooks"]
        .as_object_mut()
        .unwrap()
        .shift_remove("SessionStart");
    let fixture = Fixture::new([Some(archive_hooks()), Some(computer), Some(visible_hooks())]);
    exclude(&fixture);
    let mut expected = archive_hooks();
    expected["hooks"]["SessionStart"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    assert_eq!(fixture.data(0), expected);
}

#[test]
fn excluded_hooks_already_on_computer_are_removed_there_only() {
    let fixture = Fixture::new([
        Some(archive_hooks()),
        Some(archive_hooks()),
        Some(archive_hooks()),
    ]);
    assert!(
        exclude(&fixture)
            .iter()
            .any(|event| event.kind == Kind::Applied && event.path == "hooks")
    );
    assert_eq!(fixture.data(0), archive_hooks());
    assert_eq!(fixture.data(1), visible_hooks());
}

#[test]
fn without_exclusions_hooks_merge_normally() {
    let fixture = Fixture::new([
        Some(archive_hooks()),
        Some(visible_hooks()),
        Some(archive_hooks()),
    ]);
    fixture.run();
    assert_eq!(fixture.data(0), visible_hooks());
}

#[test]
fn computer_session_hook_stays_out_of_archive() {
    let shared = json!({"theme":"dark"});
    let fixture = Fixture::new([
        Some(shared.clone()),
        Some(local_hook(shared.clone())),
        Some(shared.clone()),
    ]);
    assert!(fixture.run().is_empty());
    assert_eq!(fixture.data(0), shared);
    assert_eq!(fixture.data(1), local_hook(shared.clone()));
    assert_eq!(fixture.data(2), shared);
}

#[test]
fn archive_session_hook_does_not_reach_new_computer() {
    let shared = json!({"theme":"dark"});
    let archive = local_hook(shared.clone());
    let fixture = Fixture::new([Some(archive.clone()), None, None]);
    fixture.run();
    assert_eq!(fixture.data(0), archive);
    assert_eq!(fixture.data(1), shared);
}

#[test]
fn deleting_computer_session_hook_does_not_delete_archive_hook() {
    let shared = json!({"theme":"dark"});
    let archive = local_hook(shared.clone());
    let fixture = Fixture::new([
        Some(archive.clone()),
        Some(shared.clone()),
        Some(archive.clone()),
    ]);
    assert!(fixture.run().is_empty());
    assert_eq!(fixture.data(0), archive);
    assert_eq!(fixture.data(1), shared);
}

#[test]
fn shared_changes_keep_each_session_hook() {
    let shared = json!({"theme":"dark"});
    let archive = local_hook(shared.clone());
    let computer = json!({"theme":"dark","hooks":{"SessionStart":[{"hooks":[hook("guard.sh"), hook(SESSION)]}]}});
    let base = json!({"theme":"dark","hooks":{"SessionStart":[{"hooks":[hook("guard.sh")]}]}});
    let fixture = Fixture::new([Some(archive.clone()), Some(computer), Some(base)]);
    fixture.run();
    assert_eq!(fixture.data(0), archive);
    assert_eq!(fixture.data(1), local_hook(shared));
}

#[test]
fn reset_with_only_session_hook_is_restored_from_archive() {
    let shared = json!({"theme":"dark","model":"opus"});
    let fixture = Fixture::new([
        Some(shared.clone()),
        Some(local_hook(json!({}))),
        Some(shared.clone()),
    ]);
    fixture.run();
    assert_eq!(fixture.data(0), shared);
    assert_eq!(fixture.data(1), local_hook(shared));
}

#[test]
fn empty_hook_section_is_removed() {
    let before = json!({"theme":"dark","hooks":{"Stop":[{"hooks":[hook("guard.sh")]}]}});
    let after = json!({"theme":"dark"});
    let fixture = Fixture::new([Some(before.clone()), Some(after.clone()), Some(before)]);
    fixture.run();
    assert_eq!(fixture.data(0), after);
    assert_eq!(fixture.data(1), after);
}

#[test]
fn session_hook_and_file_merge_share_destination_lock() {
    let fixture = Fixture::new([Some(json!({"theme":"dark"})), None, None]);
    let [source, computer, legacy] = &fixture.paths;
    let state = fixture.dir.path().join("state");
    let base = state_path(fixture.dir.path(), source, computer, &state)
        .unwrap_or_else(|error| panic!("{}", error.message));
    let state_dir =
        destination_state(computer, &state).unwrap_or_else(|error| panic!("{}", error.message));
    assert_eq!(base.parent(), Some(state_dir.as_path()));
    fs::create_dir_all(&state_dir).unwrap();
    let lock = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(state_dir.join("lock"))
        .unwrap();
    let _guard = crate::storage::lock(lock, 0).unwrap();
    let choices = BTreeMap::new();
    let result = merge_at(
        source,
        computer,
        &base,
        Some(legacy),
        Mode::Run,
        &Options {
            excluded: &[],
            choices: &choices,
        },
    );
    assert_eq!(
        result.err().unwrap().message,
        "cannot access the merge state"
    );
    assert!(!computer.exists());
}

#[test]
fn a_base_recorded_for_the_former_folder_is_still_used() {
    let fixture = Fixture::new([None, None, None]);
    let archive = fixture.dir.path();
    let state = archive.join("state");
    let computer = &fixture.paths[1];
    let path = |folder: &str| {
        state_path(
            archive,
            &archive.join(folder).join("a.json"),
            computer,
            &state,
        )
        .unwrap_or_else(|error| panic!("{}", error.message))
    };
    let (former, current) = (path("global"), path("shared"));
    assert_ne!(former, current);
    fs::create_dir_all(former.parent().unwrap()).unwrap();
    fs::write(&former, "{}").unwrap();
    assert_eq!(path("shared"), former);
    fs::write(&current, "{}").unwrap();
    assert_eq!(path("shared"), current);
}
