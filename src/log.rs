use crate::{Error, Result, config, style::Style};
use std::{
    fs,
    io::{self, IsTerminal},
    process::Command,
};

pub(crate) fn show(non_interactive: bool, style: &Style) -> Result<()> {
    let dir = config::directory("XDG_STATE_HOME", ".local/state").join("engramma/logs");
    let mut latest = None;
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !entry.file_type().is_ok_and(|kind| kind.is_file())
                || !entry.file_name().to_string_lossy().ends_with(".log")
            {
                continue;
            }
            if let Ok(modified) = entry.metadata().and_then(|metadata| metadata.modified()) {
                let candidate = (modified, path);
                if latest.as_ref().is_none_or(|current| &candidate > current) {
                    latest = Some(candidate);
                }
            }
        }
    }
    let (_, path) = latest.ok_or_else(|| {
        Error::fail(format!(
            " {} no log in {}",
            style.error("✗"),
            style.file(&config::short(&dir))
        ))
    })?;
    if !non_interactive && io::stdout().is_terminal() {
        let pager = config::variable("PAGER").unwrap_or_else(|| "less".into());
        let mut words = pager.split_whitespace();
        let program = words.next().unwrap_or("less");
        let status = Command::new(program).args(words).arg(path).status()?;
        if !status.success() {
            return Err(Error::invalid_status(status));
        }
    } else {
        io::copy(&mut fs::File::open(path)?, &mut io::stdout().lock())?;
    }
    Ok(())
}
