use crate::{
    Error, Result, archive,
    config::{self, Config},
    git::Repository,
    log::RunLog,
    profile::ComputerProfile,
    project_destinations, repository_context,
    storage::Snapshot,
    style::Style,
    workspace_checks::{Inspector, Mode},
    workspace_environment::SshProbes,
};
use std::{
    fs,
    io::{self, BufRead, IsTerminal, Write},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::Command,
};

pub(crate) fn run(
    explicit: Option<&str>,
    words: &[&str],
    config: &Config,
    style: &Style,
    interactive: bool,
) -> Result<()> {
    let [name] = words else {
        return Err(Error::usage("resolve", "Usage: eng resolve <workspace>"));
    };
    let archive = archive::select(explicit)?;
    if !archive::valid_workspace(name) || !archive.join("workspaces").join(name).is_dir() {
        return Err(Error::usage(
            "resolve",
            archive::unknown_workspace(&archive, name, false)?,
        ));
    }
    let _guard = archive::lock(&archive)?;
    let paths = config::workspace_paths()?;
    let profile = ComputerProfile::load(&archive, config, style)?;
    let problems =
        project_destinations::validate(&archive, &[*name], config, &paths, &profile.agents)?;
    if !problems.is_empty() {
        return Err(Error::fail(problems.join("\n")));
    }
    let started = std::time::Instant::now();
    let width = crate::report::width(config);
    let verbose = crate::report::verbose(config, false);
    let mut log = RunLog::start(config);
    crate::report::header(
        &mut log,
        "resolve",
        "local check",
        Some(&archive),
        Some(&profile),
        config,
        style,
        verbose,
    );
    crate::report::block("destinations", "", &[], style, width, verbose, false);
    crate::report::section("WORKSPACE", style, width);
    let inspector = Inspector {
        archive: &archive,
        config,
        paths: &paths,
        agents: &profile.agents,
        probes: &SshProbes::default(),
        mode: Mode::Check,
        blocked: &project_destinations::BlockedCheckouts::new(),
        review: (interactive && io::stdin().is_terminal() && io::stdout().is_terminal())
            .then_some(*style),
    };
    let audit = inspector.workspace(name, None)?;
    crate::report::check_workspace(&audit, style, width, verbose, true);
    crate::report::log_audit(&audit, &mut log);
    let failed = audit.items.iter().any(|item| item.status == "problem");
    let audits = std::slice::from_ref(&audit);
    crate::report::summary_details(audits, style, verbose, width, &mut log);
    let mut memory = crate::memory_report::MemoryReport::default();
    memory.verbose(verbose);
    for observation in &audit.memory {
        memory.observe(observation, &mut log);
    }
    memory.finish(&mut log);
    crate::report::summary_outcome(
        audits,
        style,
        &mut log,
        false,
        failed,
        Some(started.elapsed()),
        verbose,
        width,
    );
    if failed { Err(Error::fail("")) } else { Ok(()) }
}

pub(crate) fn conflict(archive: &Path, local: &Path, style: &Style) -> bool {
    if !archive.is_file()
        || !local.is_file()
        || archive.canonicalize().as_deref().ok() != Some(archive)
        || local.canonicalize().as_deref().ok() != Some(local)
    {
        return false;
    }
    let result = (|| {
        if team_file(local)? {
            return Ok(false);
        }
        review(archive, local, style)
    })();
    match result {
        Ok(changed) => changed,
        Err(error) => {
            eprintln!(
                " {} Resolution stopped: {}",
                style.error(style.error_icon()),
                error.message
            );
            false
        }
    }
}

fn team_file(file: &Path) -> Result<bool> {
    let parent = file
        .parent()
        .ok_or_else(|| Error::fail("missing destination parent"))?;
    let Some(root) = Repository::new(parent).root()? else {
        return Ok(false);
    };
    let relative = file.strip_prefix(&root).ok().and_then(Path::to_str);
    let Some(relative) = relative else {
        return Ok(true);
    };
    Ok(repository_context::untracked(&Repository::new(&root), relative)? != Some(true))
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

fn review(archive: &Path, local: &Path, style: &Style) -> Result<bool> {
    let physical = [archive, local];
    let originals = [Snapshot::read(archive)?, Snapshot::read(local)?];
    let bytes = originals
        .each_ref()
        .map(|snapshot| snapshot.bytes().unwrap_or_default());
    let mut tty = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")?;
    show_diff(&mut tty, archive, local, style)?;
    write!(
        tty,
        "{} ",
        style.command("Keep [a]rchive, [c]omputer or [Enter] skip?")
    )?;
    tty.flush()?;
    let mut answer = String::new();
    if io::BufReader::new(&tty).read_line(&mut answer)? == 0 {
        return Ok(false);
    }
    let chosen = match answer.trim().to_ascii_lowercase().as_str() {
        "a" => 0,
        "c" => 1,
        _ => return Ok(false),
    };
    let root = config::directory("XDG_STATE_HOME", ".local/state").join("engramma/backup");
    fs::create_dir_all(&root)?;
    let folder = tempfile::Builder::new()
        .prefix("resolved-")
        .tempdir_in(&root)?;
    for (name, value) in ["archive", "computer"].into_iter().zip(bytes) {
        let mut file = fs::File::create_new(folder.path().join(name))?;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        file.write_all(value)?;
        file.sync_all()?;
    }
    let backup = folder.keep();
    writeln!(
        tty,
        "   {}",
        style.dim(&format!("Original copies saved in {}", backup.display()))
    )?;

    for (path, original) in physical.into_iter().zip(&originals) {
        if &Snapshot::read(path)? != original {
            return Err(Error::fail(
                "Files changed during review. Run resolve again.",
            ));
        }
    }
    if team_file(local)? {
        return Err(Error::fail("The project now tracks this file"));
    }

    let target = physical[1 - chosen];
    // Retain the old inode for editors holding an open descriptor. Linking before
    // publication also leaves the destination intact if the backup cannot be made.
    let previous = backup.join("displaced");
    fs::hard_link(target, &previous)?;
    let [archive_copy, computer_copy] = originals;
    let (source, destination) = if chosen == 0 {
        (archive_copy, computer_copy)
    } else {
        (computer_copy, archive_copy)
    };
    if !Snapshot::read(&previous)?.same_file(&destination) {
        return Err(Error::fail(
            "Files changed during review. Run resolve again.",
        ));
    }
    let contents = source
        .bytes()
        .ok_or_else(|| Error::fail("Missing source file"))?;
    destination.publish(contents).map_err(|error| {
        Error::fail(format!(
            "Cannot replace the reviewed file ({error}). Copies preserved in {}",
            config::short(&backup)
        ))
    })?;
    Ok(true)
}
