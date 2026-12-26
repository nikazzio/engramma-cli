//! Version of the archive layout. A release never works on one it does not know.
use crate::{Error, Result, git::Repository, manifest, style::shell_path};
use std::path::Path;

pub(crate) const SUPPORTED: i64 = 1;

/// Checks the archive on this computer and what is already known of its remote.
/// Work added to an archive that another computer has converted could not be sent.
pub(crate) fn check(dir: &Path) -> Result<()> {
    manifest::Archive::load(dir)?;
    check_known_remote(dir)
}

/// What `eng receive` needs. The remote can bring the missing file of an archive
/// that another computer has converted, or the correction of an invalid one.
pub(crate) fn check_receivable(dir: &Path) -> Result<()> {
    let text = std::fs::read_to_string(dir.join(manifest::ARCHIVE)).unwrap_or_default();
    if let Ok(version) = manifest::declared_format(&text) {
        supported(version)?;
    }
    check_known_remote(dir)
}

fn check_known_remote(dir: &Path) -> Result<()> {
    // Without Git nothing is known of the remote, and nothing can be sent to it.
    match newest_known(&Repository::new(dir)) {
        // The next receive can bring the correction of an unreadable file.
        Ok(Some(text)) => manifest::declared_format(&text).map_or(Ok(()), supported),
        _ => Ok(()),
    }
}

/// Checks the commits already fetched from the remote, before they are applied.
pub(crate) fn incoming(git: &Repository<'_>) -> Result<()> {
    let Some(text) = newest_known(git)? else {
        return Ok(());
    };
    let version = manifest::declared_format(&text)
        .map_err(|error| Error::fail(format!("On the remote, {}", error.message)))?;
    supported(version)
}

fn newest_known(git: &Repository<'_>) -> Result<Option<String>> {
    let file = git.probe(&["show", &format!("@{{upstream}}:{}", manifest::ARCHIVE)])?;
    Ok(file.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
}

pub(crate) fn supported(version: i64) -> Result<()> {
    if version > SUPPORTED {
        return Err(Error::fail(format!(
            "The archive uses format {version} and this release knows up to {SUPPORTED}. Nothing was changed. Run: eng update"
        )));
    }
    Ok(())
}

/// The archive has no `engramma.toml`.
pub(crate) fn earlier(dir: &Path) -> Error {
    Error::fail(format!(
        "The archive in {} has an earlier format, without {}, and must be converted. Nothing was changed. If another computer has already converted it, run: eng receive",
        shell_path(dir),
        manifest::ARCHIVE
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verify(text: &str) -> Result<()> {
        supported(manifest::declared_format(text)?)
    }

    #[test]
    fn only_a_known_version_is_accepted() {
        assert!(verify("# Layout\nformat = 1\n").is_ok());
        let newer = verify("format = 2\nlinks = \"another shape\"\n").unwrap_err();
        assert!(newer.message.contains("eng update"));
        for invalid in ["", "format = 0", "format = \"1\""] {
            let error = verify(invalid).unwrap_err();
            assert!(error.message.contains("valid format"), "{invalid}");
        }
        assert!(verify("format").is_err());
    }
}
