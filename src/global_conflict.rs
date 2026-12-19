use crate::{
    Result, config, links,
    storage::Snapshot,
    terminal_prompt,
    workspace_checks::{Audit, Mode},
};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    process::Command,
};

pub(crate) fn report(
    audit: &mut Audit,
    computer: &Path,
    source: &Path,
    name: &str,
    interactive: bool,
) -> Result<()> {
    let description = format!(
        "{name}: a program replaced the symlink with a different file ({})",
        config::short(computer)
    );
    if audit.mode != Mode::Apply || !interactive {
        audit.notice(None, "problem", description);
        audit.suggest(format!(
            "eng setup in an interactive terminal: diff of {name} and choice of the copy to keep"
        ));
        return Ok(());
    }
    if !crate::checkout::personal_destination(computer)? {
        audit.notice(
            None,
            "problem",
            format!("{name}: cannot replace a team file"),
        );
        return Ok(());
    }
    println!("   {description}");
    let archive_file = Snapshot::read(source)?;
    let local_file = Snapshot::read(computer)?;
    let choose = loop {
        match terminal_prompt::read("keep [c] this computer's file (copied into engramma) · [e] engramma's file (local one backed up) · [d] diff · [s] skip?")?.as_str() {
            "d" => {
                let shown = config::short(computer);
                let result = Command::new("diff").args(["-u", "--label", &format!("engramma/{name}"), "--label", &shown, "--"]).arg(source).arg(computer).output()?;
                io::stdout().lock().write_all(&result.stdout)?;
            }
            "c" => break Some(true),
            "e" => break Some(false),
            _ => break None,
        }
    };
    let Some(keep_local) = choose else {
        audit.notice(None, "problem", description);
        return Ok(());
    };
    let state = config::directory("XDG_STATE_HOME", ".local/state").join("engramma/backup/global");
    let backup = || -> io::Result<_> {
        fs::create_dir_all(&state)?;
        let folder = tempfile::Builder::new()
            .prefix("settings-")
            .tempdir_in(&state)?;
        let file = folder
            .path()
            .join(if keep_local { "archive" } else { "computer" });
        let (original, path) = if keep_local {
            (&archive_file, source)
        } else {
            (&local_file, computer)
        };
        let copy = Command::new("cp")
            .args(["-a", "--"])
            .arg(path)
            .arg(&file)
            .output()?;
        if !copy.status.success()
            || !links::same_bytes(path, &file)
            || &Snapshot::read(path)? != original
        {
            return Err(io::Error::other("backup failed"));
        }
        let folder = folder.keep();
        Ok(folder)
    };
    let Ok(folder) = backup() else {
        audit.notice(
            None,
            "problem",
            format!("{name}: backup failed, copies kept"),
        );
        return Ok(());
    };
    if Snapshot::read(computer)? != local_file || Snapshot::read(source)? != archive_file {
        audit.notice(
            None,
            "problem",
            format!("{name}: files changed while reviewing them, copies kept"),
        );
        return Ok(());
    }
    if keep_local
        && archive_file
            .publish_with_mv(local_file.bytes().unwrap_or_default())
            .is_err()
    {
        audit.notice(
            None,
            "problem",
            format!(
                "{name}: copy into engramma failed, this computer's file left as it is ({})",
                config::short(computer)
            ),
        );
        return Ok(());
    }
    let install = crate::link_install::replace_confirmed(source, computer, &local_file);
    if install.is_ok() {
        let detail = if keep_local {
            "this computer's file copied into engramma".into()
        } else {
            format!(
                "kept engramma's file, local backup in {}",
                config::short(&folder)
            )
        };
        audit.notice(None, "done", format!("{name}: {detail}"));
        audit.notice(
            None,
            "done",
            format!("{name} → symlink created ({})", config::short(computer)),
        );
    } else {
        audit.notice(
            None,
            "problem",
            format!(
                "{name}: link failed, local copy kept in {} ({})",
                config::short(computer),
                config::short(&folder)
            ),
        );
    }
    Ok(())
}
