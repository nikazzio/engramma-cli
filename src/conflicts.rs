//! Files, and single settings of merged files, that exist in two versions: one in the
//! archive and one on this computer.
//! The CLI and the app list the same files and keep a version in the same way.
use crate::{
    Error, Result, archive,
    config::{self, Config},
    global_settings::{self, MergedFile},
    json_merge::{Choice, Choices, Kind, Side, Versions},
    picker::{
        self, Button, Line, Pane, TextStyle,
        changes::{self, Diff, Item, Review},
    },
    profile::ComputerProfile,
    project_destinations,
    storage::Snapshot,
    style::Style,
    workspace_checks::{Inspector, Mode},
    workspace_environment::SshProbes,
};
use std::{
    fs,
    io::{self, BufRead, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) struct Conflict {
    archive: PathBuf,
    computer: PathBuf,
    setting: Option<Setting>,
}

/// One key of a merged file, changed on both sides.
struct Setting {
    file: MergedFile,
    key: String,
    versions: Versions,
}

impl Conflict {
    /// Name to show, and to give back after `--keep`.
    fn name(&self) -> String {
        let file = config::short(&self.computer);
        match &self.setting {
            Some(setting) if !setting.key.is_empty() => {
                format!("{file}:{}", shown_key(&setting.key))
            }
            _ => file,
        }
    }

    /// Whether `<file>` or `<file>:<key>` selects this conflict.
    fn selected(&self, word: &str) -> bool {
        let same_file = |file: &str| {
            std::path::absolute(file)
                .is_ok_and(|file| file == self.computer || file == self.archive)
        };
        same_file(word)
            || self.setting.as_ref().is_some_and(|setting| {
                [setting.key.clone(), shown_key(&setting.key)]
                    .iter()
                    .filter_map(|key| word.strip_suffix(key.as_str())?.strip_suffix(':'))
                    .any(same_file)
            })
    }

    fn snapshots(&self) -> Result<[Snapshot; 2]> {
        Ok([
            Snapshot::read(&self.archive)?,
            Snapshot::read(&self.computer)?,
        ])
    }
}

/// Reads the same findings as a check of the workspace or of this computer.
fn collect(dir: &Path, target: &str, config: &Config, style: &Style) -> Result<Vec<Conflict>> {
    let profile = ComputerProfile::load(dir, config, style)?;
    let audit = if target == "shared" {
        crate::workstation::linked_files(dir, &profile)?
    } else {
        if !archive::valid_workspace(target) || !dir.join("workspaces").join(target).is_dir() {
            return Err(Error::usage(
                "conflicts",
                archive::unknown_workspace(dir, target, true)?,
            ));
        }
        let paths = config::workspace_paths()?;
        let validation = project_destinations::validate_selected(
            dir,
            &[target],
            config,
            &paths,
            &profile.agents,
            None,
        )?;
        if !validation.problems.is_empty() {
            return Err(Error::fail(validation.problems.join("\n")));
        }
        Inspector {
            archive: dir,
            config,
            paths: &paths,
            agents: &profile.agents,
            probes: &SshProbes::default(),
            mode: Mode::Check,
            blocked: &validation.checkouts,
        }
        .workspace(target, None)?
    };
    let mut conflicts = audit
        .items
        .into_iter()
        .flat_map(|item| item.conflicts)
        .filter(|(archive, computer)| archive.is_file() && computer.is_file())
        .map(|(archive, computer)| Conflict {
            archive,
            computer,
            setting: None,
        })
        .collect::<Vec<_>>();
    if target == "shared" {
        // A check reports the files that cannot be merged at all.
        let files = global_settings::merged_files(dir, &profile)?
            .into_iter()
            .filter_map(|(_, file)| file.ok());
        for file in files {
            for (key, versions) in file.conflicts(dir) {
                conflicts.push(Conflict {
                    archive: file.archive.clone(),
                    computer: file.computer.clone(),
                    setting: Some(Setting {
                        file: file.clone(),
                        key,
                        versions,
                    }),
                });
            }
        }
    }
    Ok(conflicts)
}

/// Keeps one side of a file, or of the given keys of a merged file.
/// Returns the backup folder.
fn keep_side(
    dir: &Path,
    conflicts: &[&Conflict],
    side: Side,
    reviewed: [Snapshot; 2],
    config: &Config,
    style: &Style,
) -> Result<PathBuf> {
    let settings = conflicts
        .iter()
        .filter_map(|conflict| conflict.setting.as_ref())
        .collect::<Vec<_>>();
    let Some(first) = settings.first() else {
        return keep_version(conflicts[0], side, reviewed);
    };
    let choices = settings
        .iter()
        .map(|setting| {
            let reviewed = setting.versions.clone();
            (setting.key.clone(), Choice { side, reviewed })
        })
        .collect::<Choices>();
    let profile = ComputerProfile::load(dir, config, style)?;
    let (backup, events) = first.file.resolve(dir, &profile, &choices)?;
    let expected = match side {
        Side::Archive => Kind::Applied,
        Side::Computer => Kind::Adopted,
    };
    let kept = |key: &String| {
        events
            .iter()
            .any(|event| &event.path == key && event.kind == expected)
    };
    if !choices.keys().all(kept) {
        return Err(Error::fail(
            "The settings changed meanwhile. Compare them again.",
        ));
    }
    Ok(backup)
}

pub(crate) fn run(
    explicit: Option<&str>,
    words: &[&str],
    config: &Config,
    style: &Style,
    interactive: bool,
) -> Result<()> {
    let usage = "Usage: eng conflicts <workspace | shared> [--keep archive|computer <file[:key]>]";
    let (target, keep) = match words {
        [target] if !target.starts_with('-') => (*target, None),
        [target, "--keep", side, file] | ["--keep", side, target, file] => {
            let side = match *side {
                "archive" => Side::Archive,
                "computer" => Side::Computer,
                _ => {
                    return Err(Error::usage(
                        "conflicts",
                        "--keep needs archive or computer",
                    ));
                }
            };
            (*target, Some((side, *file)))
        }
        _ => return Err(Error::usage("conflicts", usage)),
    };
    let dir = archive::select(explicit)?;
    let _guard = archive::lock(&dir)?;
    let conflicts = collect(&dir, target, config, style)?;
    if let Some((side, file)) = keep {
        let Some(first) = conflicts.iter().find(|conflict| conflict.selected(file)) else {
            return Err(Error::fail(format!(
                "{file} has no conflict in {target}. Run eng conflicts {target} to list them"
            )));
        };
        let selected = conflicts
            .iter()
            .filter(|conflict| conflict.computer == first.computer && conflict.selected(file))
            .collect::<Vec<_>>();
        let reviewed = first.snapshots()?;
        let backup = keep_side(&dir, &selected, side, reviewed, config, style)?;
        println!(
            " {} Kept the version {}. Both originals are in {}",
            style.ok(style.ok_icon()),
            describe(side),
            config::short(&backup)
        );
        return Ok(());
    }
    if conflicts.is_empty() {
        println!(" {} No conflicts in {target}", style.ok(style.ok_icon()));
        return Ok(());
    }
    println!(
        " {} {} in {target}, each with a version in the archive and another on this computer",
        style.warning(),
        count(&conflicts)
    );
    for conflict in &conflicts {
        println!("   {}", style.file(&conflict.name()));
    }
    let mut left = conflicts.len();
    if interactive {
        for conflict in &conflicts {
            println!("\n {}", style.title(&conflict.name()));
            let mut tty = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open("/dev/tty")?;
            let reviewed = conflict.snapshots()?;
            match &conflict.setting {
                Some(setting) => show_values(&mut tty, &setting.versions, style)?,
                None => show_diff(&mut tty, &conflict.archive, &conflict.computer, style)?,
            }
            write!(
                tty,
                "{} ",
                style.command("Keep [a]rchive, [c]omputer or [Enter] skip?")
            )?;
            tty.flush()?;
            let mut answer = String::new();
            {
                let _timer = crate::timing::input();
                io::BufReader::new(&tty).read_line(&mut answer)?;
            }
            let side = match answer.trim().to_ascii_lowercase().as_str() {
                "a" => Side::Archive,
                "c" => Side::Computer,
                _ => continue,
            };
            match keep_side(&dir, &[conflict], side, reviewed, config, style) {
                Ok(backup) => {
                    left -= 1;
                    println!(
                        " {} Original copies saved in {}",
                        style.ok(style.ok_icon()),
                        backup.display()
                    );
                }
                Err(error) => eprintln!(" {} {}", style.error(style.error_icon()), error.message),
            }
        }
        if left < conflicts.len() {
            println!("\n next: {}", style.command(&format!("eng sync {target}")));
        }
    } else {
        println!(
            "\n Choose one: {}",
            style.command(&format!(
                "eng conflicts {target} --keep archive|computer <file[:key]>"
            ))
        );
    }
    if left == 0 {
        Ok(())
    } else {
        Err(Error::fail(""))
    }
}

fn describe(side: Side) -> &'static str {
    match side {
        Side::Archive => "from the archive",
        Side::Computer => "from this computer",
    }
}

/// Compares the versions side by side and keeps the chosen one.
pub(crate) fn app(dir: &Path, target: &str, config: &Config, style: &Style) -> Result<()> {
    let _scope = picker::scope("Conflicts", None, None);
    let mut position = 0;
    let mut notice = None;
    loop {
        let conflicts = collect(dir, target, config, style)?;
        let items = conflicts
            .iter()
            .map(|conflict| Item {
                group: format!("{} Two versions · {target}", style.warning_icon()),
                mark: (Style::warn as TextStyle, "~".into()),
                label: match &conflict.setting {
                    Some(setting) if !setting.key.is_empty() => shown_key(&setting.key),
                    _ => conflict
                        .computer
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                },
                title: conflict.name(),
                note: None,
            })
            .collect::<Vec<_>>();
        let buttons = |_: usize| {
            if conflicts.is_empty() {
                Vec::new()
            } else {
                vec![
                    Button::new("a", "Keep archive version", Side::Archive),
                    Button::new("c", "Keep this computer's version", Side::Computer),
                ]
            }
        };
        // The picker caches the current diff. Retain the same pair until confirmation.
        let reviewed = std::cell::Cell::new(None);
        let load = |index: usize| {
            let conflict = &conflicts[index];
            reviewed.set(None);
            match conflict.snapshots() {
                Ok(pair) => {
                    reviewed.set(Some(pair));
                    difference(conflict)
                }
                Err(error) => vec![Diff::Note(error.message)],
            }
        };
        let view = Review {
            title: "Conflicts",
            hint: "Each row has two versions. Compare them and choose one.",
            empty: "No conflicts left. Sync does the rest.",
            sides: ("Archive", "This computer"),
            flow: &|_| Vec::new(),
            items: &items,
            buttons: &buttons,
            load: &load,
        };
        let Some((side, index)) = changes::review(&view, &mut position, notice.take(), style)?
        else {
            return Ok(());
        };
        let Some(pair) = reviewed.take() else {
            return Err(Error::fail("Cannot read both versions. Nothing replaced."));
        };
        let conflict = &conflicts[index];
        let effects = [Pane {
            title: format!("Keep the version {}", describe(side)),
            lines: vec![
                (Style::file as TextStyle, conflict.name()),
                (
                    Style::text,
                    "The other version is replaced. A copy of both files is saved on this computer."
                        .into(),
                ),
            ],
        }];
        let label = format!("Keep version {}", describe(side));
        if !picker::plan::confirm("Choose version", &effects, &label, style)? {
            continue;
        }
        let outcome = archive::lock(dir)
            .and_then(|_guard| keep_side(dir, &[conflict], side, pair, config, style));
        let line: Line = match outcome {
            Ok(backup) => (
                Style::ok,
                format!(
                    "{} Kept the version {}. Both originals are in {}",
                    style.ok_icon(),
                    describe(side),
                    config::short(&backup)
                ),
            ),
            Err(error) => (
                Style::warn,
                format!("{} {}", style.warning_icon(), error.message),
            ),
        };
        notice = Some(line);
    }
}

fn count(conflicts: &[Conflict]) -> String {
    let settings = conflicts
        .iter()
        .filter(|conflict| conflict.setting.is_some())
        .count();
    [(conflicts.len() - settings, "file"), (settings, "setting")]
        .into_iter()
        .filter(|(number, _)| *number > 0)
        .map(|(number, noun)| crate::report::plural(number, noun))
        .collect::<Vec<_>>()
        .join(" and ")
}

/// Compares the two values of a setting line by line, from both ends towards the change.
fn compare_values(versions: &Versions) -> Vec<Diff> {
    let lines = |value: &Option<serde_json::Value>| {
        let text = value
            .as_ref()
            .map_or_else(|| "(not set)".into(), |value| format!("{value:#}"));
        text.lines().map(escape).collect::<Vec<_>>()
    };
    let (archive, computer) = (lines(&versions.archive), lines(&versions.computer));
    let shortest = archive.len().min(computer.len());
    let equal = |pair: &(&String, &String)| pair.0 == pair.1;
    let start = archive.iter().zip(&computer).take_while(equal).count();
    let end = archive
        .iter()
        .rev()
        .zip(computer.iter().rev())
        .take(shortest - start)
        .take_while(equal)
        .count();
    let same = |from: usize, new: usize, length: usize| {
        (0..length)
            .map(|index| {
                Diff::Same(
                    from + index + 1,
                    new + index + 1,
                    archive[from + index].clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    let numbered = |lines: &[String], change: fn(usize, String) -> Diff| {
        (start..lines.len() - end)
            .map(|index| change(index + 1, lines[index].clone()))
            .collect::<Vec<_>>()
    };
    [
        same(0, 0, start),
        numbered(&archive, Diff::Removed),
        numbered(&computer, Diff::Added),
        same(archive.len() - end, computer.len() - end, end),
    ]
    .concat()
}

fn difference(conflict: &Conflict) -> Vec<Diff> {
    if let Some(setting) = &conflict.setting {
        return compare_values(&setting.versions);
    }
    let output = Command::new("git")
        .args([
            "diff",
            "--no-index",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--",
        ])
        .args([&conflict.archive, &conflict.computer])
        .output();
    match output {
        // Git exits with 1 when it finds a difference.
        Ok(output) if output.status.code().is_some_and(|code| code <= 1) => {
            changes::parse(&String::from_utf8_lossy(&output.stdout))
        }
        _ => vec![Diff::Note("Git could not compare these files.".into())],
    }
}

/// Copies the archive and computer files into a new backup folder.
pub(crate) fn save_originals(originals: &[Snapshot; 2]) -> Result<PathBuf> {
    let root = config::directory("XDG_STATE_HOME", ".local/state").join("engramma/backup");
    fs::create_dir_all(&root)?;
    let folder = tempfile::Builder::new()
        .prefix("resolved-")
        .tempdir_in(&root)?;
    for (name, original) in ["archive", "computer"].into_iter().zip(originals) {
        let mut file = fs::File::create_new(folder.path().join(name))?;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        file.write_all(original.bytes().unwrap_or_default())?;
        file.sync_all()?;
    }
    Ok(folder.keep())
}

/// Saves both versions, then replaces the other one. Returns the backup folder.
fn keep_version(conflict: &Conflict, side: Side, originals: [Snapshot; 2]) -> Result<PathBuf> {
    let changed =
        || Error::fail("The files changed meanwhile. Nothing replaced. Compare them again.");
    if !crate::checkout::personal_destination(&conflict.computer)? {
        return Err(Error::fail(
            "This file belongs to the project or to Git, so it is left alone.",
        ));
    }
    let paths = [&conflict.archive, &conflict.computer];
    if conflict.snapshots()? != originals {
        return Err(changed());
    }
    let backup = save_originals(&originals)?;
    for (path, original) in paths.into_iter().zip(&originals) {
        if &Snapshot::read(path)? != original {
            return Err(changed());
        }
    }
    let [archive_copy, computer_copy] = originals;
    let (source, destination, replaced) = match side {
        Side::Archive => (archive_copy, computer_copy, paths[1]),
        Side::Computer => (computer_copy, archive_copy, paths[0]),
    };
    // Retain the old inode for editors holding an open descriptor. Linking before
    // publication also leaves the destination intact if the backup cannot be made.
    let previous = backup.join("displaced");
    fs::hard_link(replaced, &previous)?;
    if !Snapshot::read(&previous)?.same_file(&destination) {
        return Err(changed());
    }
    let contents = source
        .bytes()
        .ok_or_else(|| Error::fail("Missing source file"))?;
    destination.publish(contents).map_err(|error| {
        Error::fail(format!(
            "Cannot replace the other version ({error}). Copies preserved in {}",
            config::short(&backup)
        ))
    })?;
    Ok(backup)
}

fn show_values(tty: &mut fs::File, versions: &Versions, style: &Style) -> Result<()> {
    for line in compare_values(versions) {
        let line = match line {
            Diff::Same(_, _, text) => format!("  {text}"),
            Diff::Removed(_, text) => style.error(&format!("- {text}")),
            Diff::Added(_, text) => style.ok(&format!("+ {text}")),
            Diff::Gap | Diff::Note(_) => continue,
        };
        writeln!(tty, "{line}")?;
    }
    Ok(())
}

/// A key on one line, as a person reads it and gives it back.
pub(crate) fn shown_key(key: &str) -> String {
    escape(key).replace('\n', "\\n").replace('\t', "\\t")
}

/// Shows control characters as codes, so that they cannot act on the terminal.
fn escape(text: &str) -> String {
    use std::fmt::Write as _;
    let mut output = String::new();
    for ch in text.chars() {
        if ch.is_control() && !matches!(ch, '\t' | '\n') {
            // Control characters end at U+009F.
            let _ = write!(output, "\\x{:02x}", u32::from(ch));
        } else {
            output.push(ch);
        }
    }
    output
}

fn show_diff(tty: &mut fs::File, archive: &Path, local: &Path, style: &Style) -> Result<()> {
    let result = Command::new("diff")
        .args(["-u", "--text", "--label"])
        .arg(archive)
        .arg("--label")
        .arg(local)
        .arg("--")
        .arg(archive)
        .arg(local)
        .output()?;
    if !matches!(result.status.code(), Some(0 | 1)) {
        return Err(Error::fail("cannot compare the files"));
    }
    let escaped = result
        .stdout
        .utf8_chunks()
        .map(|chunk| {
            let mut output = escape(chunk.valid());
            for &byte in chunk.invalid() {
                use std::fmt::Write as _;
                let _ = write!(output, "\\x{byte:02x}");
            }
            output
        })
        .collect::<String>();
    for line in escaped.lines() {
        let styled = if ["+++", "---", "@@"]
            .iter()
            .any(|prefix| line.starts_with(prefix))
        {
            style.dim(line)
        } else if line.starts_with('+') {
            style.ok(line)
        } else if line.starts_with('-') {
            style.error(line)
        } else {
            line.to_owned()
        };
        writeln!(tty, "{styled}")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflicts_reject_edits_made_during_review() {
        let dir = tempfile::tempdir().unwrap();
        let conflict = Conflict {
            archive: dir.path().join("archive"),
            computer: dir.path().join("computer"),
            setting: None,
        };
        fs::write(&conflict.archive, "remote").unwrap();
        fs::write(&conflict.computer, "local").unwrap();
        let reviewed = conflict.snapshots().unwrap();
        fs::write(&conflict.computer, "new edit").unwrap();
        let error = keep_version(&conflict, Side::Archive, reviewed).unwrap_err();
        assert!(error.message.contains("changed meanwhile"));
        assert_eq!(fs::read_to_string(conflict.computer).unwrap(), "new edit");
        assert_eq!(fs::read_to_string(conflict.archive).unwrap(), "remote");
    }

    #[test]
    fn a_key_with_control_characters_stays_on_one_harmless_line() {
        assert_eq!(shown_key("a\u{1b}[2J\nb\tc"), "a\\x1b[2J\\nb\\tc");
        assert_eq!(shown_key("env.EDITOR"), "env.EDITOR");
    }

    #[test]
    fn values_are_compared_from_both_ends_and_escaped() {
        let versions = Versions {
            archive: Some(serde_json::json!(["a", "b", "z"])),
            computer: Some(serde_json::json!(["a", "\u{9b}", "c", "z"])),
        };
        assert_eq!(
            compare_values(&versions),
            [
                Diff::Same(1, 1, "[".into()),
                Diff::Same(2, 2, "  \"a\",".into()),
                Diff::Removed(3, "  \"b\",".into()),
                Diff::Added(3, "  \"\\x9b\",".into()),
                Diff::Added(4, "  \"c\",".into()),
                Diff::Same(4, 5, "  \"z\"".into()),
                Diff::Same(5, 6, "]".into()),
            ]
        );
        let removed = Versions {
            archive: None,
            computer: Some(serde_json::json!("(not set)")),
        };
        assert_eq!(
            compare_values(&removed),
            [
                Diff::Removed(1, "(not set)".into()),
                Diff::Added(1, "\"(not set)\"".into()),
            ]
        );
    }
}
