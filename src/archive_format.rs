//! Version of the archive layout. A release never works on one it does not know.
use crate::{Error, Result, git::Repository};
use std::path::Path;
use toml_edit::DocumentMut;

/// File of the archive root that declares the version.
pub(crate) const FILE: &str = "engramma.toml";
const SUPPORTED: i64 = 1;

/// Checks the archive on this computer and what is already known of its remote.
/// Work added to an archive that another computer has converted could not be sent.
pub(crate) fn check(dir: &Path) -> Result<()> {
    match std::fs::read(dir.join(FILE)) {
        Ok(bytes) => verify(&bytes)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    // Without Git nothing is known of the remote, and nothing can be sent to it.
    match newest_known(&Repository::new(dir)) {
        Ok(Some(bytes)) => verify(&bytes),
        _ => Ok(()),
    }
}

/// Checks the commits already fetched from the remote, before they are applied.
pub(crate) fn incoming(git: &Repository<'_>) -> Result<()> {
    newest_known(git)?.map_or(Ok(()), |bytes| verify(&bytes))
}

fn newest_known(git: &Repository<'_>) -> Result<Option<Vec<u8>>> {
    git.probe(&["show", &format!("@{{upstream}}:{FILE}")])
}

fn verify(bytes: &[u8]) -> Result<()> {
    let version = std::str::from_utf8(bytes)
        .ok()
        .and_then(|text| text.parse::<DocumentMut>().ok())
        .and_then(|document| document.get("format")?.as_integer())
        .filter(|version| *version > 0)
        .ok_or_else(|| {
            Error::fail(format!(
                "{FILE} in the archive does not declare a valid format, such as: format = {SUPPORTED}"
            ))
        })?;
    if version > SUPPORTED {
        return Err(Error::fail(format!(
            "The archive uses format {version} and this release knows up to {SUPPORTED}. Nothing was changed. Run: eng update"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_known_version_is_accepted() {
        assert!(verify(b"# Layout\nformat = 1\n").is_ok());
        let newer = verify(b"format = 2\n").unwrap_err();
        assert!(newer.message.contains("eng update"));
        for invalid in ["", "format = 0", "format = \"1\"", "format", "\u{0}"] {
            let error = verify(invalid.as_bytes()).unwrap_err();
            assert!(error.message.contains("valid format"), "{invalid}");
        }
    }
}
