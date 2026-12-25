//! Files that exist in two versions, one in the archive and one on this computer.
//! The CLI and the app list the same files and keep a version in the same way.
use crate::{
    Error, Result, archive,
    config::{self, Config},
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
}

impl Conflict {
    fn snapshots(&self) -> Result<[Snapshot; 2]> {
        Ok([
            Snapshot::read(&self.archive)?,
            Snapshot::read(&self.computer)?,
        ])
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Keep {
    Archive,
    Computer,
}

/// Reads the same findings as a check of the workspace or of this computer.
fn collect(dir: &Path, target: &str, config: &Config, style: &Style) -> Result<Vec<Conflict>> {
    let profile = ComputerProfile::load(dir, config, style)?;
    let audit = if target == "global" {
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
    Ok(audit
        .items
        .into_iter()
        .flat_map(|item| item.conflicts)
        .filter(|(archive, computer)| archive.is_file() && computer.is_file())
        .map(|(archive, computer)| Conflict { archive, computer })
        .collect())
}

pub(crate) fn run(
    explicit: Option<&str>,
    words: &[&str],
    config: &Config,
    style: &Style,
    interactive: bool,
) -> Result<()> {
    let usage = "Usage: eng conflicts <workspace | global> [--keep archive|computer <file>]";
    let (target, keep) = match words {
        [target] if !target.starts_with('-') => (*target, None),
        [target, "--keep", side, file] | ["--keep", side, target, file] => {
            let side = match *side {
                "archive" => Keep::Archive,
                "computer" => Keep::Computer,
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
        let wanted = std::path::absolute(file)?;
        let conflict = conflicts
            .iter()
            .find(|conflict| conflict.computer == wanted || conflict.archive == wanted)
            .ok_or_else(|| {
                Error::fail(format!(
                    "{file} has no conflict in {target}. Run eng conflicts {target} to list them"
                ))
            })?;
        let backup = keep_version(conflict, side, conflict.snapshots()?)?;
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
        crate::report::plural(conflicts.len(), "file")
    );
    for conflict in &conflicts {
        println!("   {}", style.file(&config::short(&conflict.computer)));
    }
    let mut left = conflicts.len();
    if interactive {
        for conflict in &conflicts {
            println!("\n {}", style.title(&config::short(&conflict.computer)));
            let mut tty = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open("/dev/tty")?;
            let reviewed = conflict.snapshots()?;
            show_diff(&mut tty, &conflict.archive, &conflict.computer, style)?;
            write!(
                tty,
                "{} ",
                style.command("Keep [a]rchive, [c]omputer or [Enter] skip?")
            )?;
            tty.flush()?;
            let mut answer = String::new();
            io::BufReader::new(&tty).read_line(&mut answer)?;
            let side = match answer.trim().to_ascii_lowercase().as_str() {
                "a" => Keep::Archive,
                "c" => Keep::Computer,
                _ => continue,
            };
            match keep_version(conflict, side, reviewed) {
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
                "eng conflicts {target} --keep archive|computer <file>"
            ))
        );
    }
    if left == 0 {
        Ok(())
    } else {
        Err(Error::fail(""))
    }
}

fn describe(side: Keep) -> &'static str {
    match side {
        Keep::Archive => "from the archive",
        Keep::Computer => "from this computer",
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
                label: conflict
                    .computer
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                title: config::short(&conflict.computer),
                note: None,
            })
            .collect::<Vec<_>>();
        let buttons = |_: usize| {
            if conflicts.is_empty() {
                Vec::new()
            } else {
                vec![
                    Button::new("a", "Keep archive version", Keep::Archive),
                    Button::new("c", "Keep this computer's version", Keep::Computer),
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
            hint: "The same file has two versions. Compare them and choose one.",
            empty: "No conflicts left. Sync links the files.",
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
                (Style::file as TextStyle, config::short(&conflict.computer)),
                (
                    Style::text,
                    "The other version is replaced. A copy of both is saved on this computer."
                        .into(),
                ),
            ],
        }];
        let label = format!("Keep version {}", describe(side));
        if !picker::plan::confirm("Choose version", &effects, &label, style)? {
            continue;
        }
        let outcome = archive::lock(dir).and_then(|_guard| keep_version(conflict, side, pair));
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

fn difference(conflict: &Conflict) -> Vec<Diff> {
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

/// Saves both versions, then replaces the other one. Returns the backup folder.
fn keep_version(conflict: &Conflict, side: Keep, originals: [Snapshot; 2]) -> Result<PathBuf> {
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
    let root = config::directory("XDG_STATE_HOME", ".local/state").join("engramma/backup");
    fs::create_dir_all(&root)?;
    let folder = tempfile::Builder::new()
        .prefix("resolved-")
        .tempdir_in(&root)?;
    for (name, original) in ["archive", "computer"].into_iter().zip(&originals) {
        let mut file = fs::File::create_new(folder.path().join(name))?;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        file.write_all(original.bytes().unwrap_or_default())?;
        file.sync_all()?;
    }
    let backup = folder.keep();
    for (path, original) in paths.into_iter().zip(&originals) {
        if &Snapshot::read(path)? != original {
            return Err(changed());
        }
    }
    let [archive_copy, computer_copy] = originals;
    let (source, destination, replaced) = match side {
        Keep::Archive => (archive_copy, computer_copy, paths[1]),
        Keep::Computer => (computer_copy, archive_copy, paths[0]),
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
            let mut output = String::new();
            for ch in chunk.valid().chars() {
                if ch.is_control() && !matches!(ch, '\t' | '\n') {
                    use std::fmt::Write as _;
                    let number = u32::from(ch);
                    if number <= 255 {
                        let _ = write!(output, "\\x{number:02x}");
                    } else {
                        let _ = write!(output, "\\u{number:04x}");
                    }
                } else {
                    output.push(ch);
                }
            }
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
        };
        fs::write(&conflict.archive, "remote").unwrap();
        fs::write(&conflict.computer, "local").unwrap();
        let reviewed = conflict.snapshots().unwrap();
        fs::write(&conflict.computer, "new edit").unwrap();
        let error = keep_version(&conflict, Keep::Archive, reviewed).unwrap_err();
        assert!(error.message.contains("changed meanwhile"));
        assert_eq!(fs::read_to_string(conflict.computer).unwrap(), "new edit");
        assert_eq!(fs::read_to_string(conflict.archive).unwrap(), "remote");
    }
}
