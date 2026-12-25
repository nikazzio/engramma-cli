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
    incoming(&Repository::new(dir))
}

/// Checks the commits already fetched from the remote, before they are applied.
pub(crate) fn incoming(git: &Repository<'_>) -> Result<()> {
    let revision = format!("@{{upstream}}:{FILE}");
    git.probe(&["show", &revision])?
        .map_or(Ok(()), |bytes| verify(&bytes))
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
