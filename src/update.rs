use crate::{
    Error, Result, archive, config,
    release_package::{self, digest, installed_version},
    storage,
};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

#[derive(Eq, Ord, PartialEq, PartialOrd)]
struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    stable: bool,
    beta: u64,
}

impl Version {
    fn parse(text: &str) -> Option<Self> {
        fn number(input: &str) -> Option<u64> {
            input
                .bytes()
                .all(|byte| byte.is_ascii_digit())
                .then(|| input.parse().ok())
                .flatten()
        }
        let (release, beta) = text
            .split_once("-beta.")
            .map_or((text, None), |(main, beta)| (main, Some(beta)));
        let mut main = release.split('.');
        let (Some(major), Some(minor), Some(patch), None) =
            (main.next(), main.next(), main.next(), main.next())
        else {
            return None;
        };
        Some(Self {
            major: number(major)?,
            minor: number(minor)?,
            patch: number(patch)?,
            stable: beta.is_none(),
            beta: beta.map_or(Some(0), number)?,
        })
    }
}

fn releases() -> Result<BTreeMap<Version, String>> {
    let api = config::variable("ENGRAMMA_RELEASES_API").unwrap_or_else(|| {
        "https://api.github.com/repos/nikazzio/engramma-cli/releases?per_page=100".into()
    });
    let separator = if api.contains('?') { "&" } else { "?" };
    let mut versions = BTreeMap::new();
    for page in 1.. {
        let url = if page == 1 {
            api.clone()
        } else {
            format!("{api}{separator}page={page}")
        };
        let entries = serde_json::from_slice::<Vec<Value>>(&release_package::download(&url, 20)?)
            .map_err(|_| Error::fail("Cannot read the list of releases"))?;
        for entry in &entries {
            let tag = entry.get("tag_name").and_then(Value::as_str);
            if let Some(tag) =
                tag.filter(|_| entry.get("draft").and_then(Value::as_bool) == Some(false))
            {
                let text = tag.strip_prefix('v').unwrap_or(tag);
                if let Some(version) = Version::parse(text) {
                    versions.insert(version, text.to_owned());
                }
            }
        }
        if entries.len() < 100 {
            break;
        }
    }
    Ok(versions)
}

pub(crate) fn run(explicit: Option<&str>, words: &[&str]) -> Result<()> {
    if !words.is_empty() {
        return Err(Error::usage(
            "update",
            "eng update does not accept arguments",
        ));
    }
    run_update(explicit).map_err(|error| Error::fail(format!("Update stopped: {}", error.message)))
}

fn run_update(explicit: Option<&str>) -> Result<()> {
    let binary = std::env::current_exe()?.canonicalize()?;
    let root = binary
        .ancestors()
        .skip(1)
        .find(|path| path.join("VERSION").is_file())
        .ok_or_else(|| Error::fail("Cannot determine the installation directory"))?;
    if let Ok(archive) = archive::select(explicit)
        && (archive.starts_with(root) || root.starts_with(&archive))
    {
        return Err(Error::fail(
            "Update requires a program directory separate from the archive",
        ));
    }
    let parent = root
        .parent()
        .ok_or_else(|| Error::fail("Cannot determine the installation directory"))?;
    let _guard = storage::lock(File::open(parent)?, 0)
        .map_err(|_| Error::fail("Another update is running"))?;
    let clone = root.join(".git").symlink_metadata().is_ok();
    if clone && crate::update_clone::resume(root, &binary)? {
        return Ok(());
    }
    let current = installed_version(root)?;
    let version =
        Version::parse(&current).ok_or_else(|| Error::fail("Unrecognized installation version"))?;
    let newer = releases()?
        .into_iter()
        .filter_map(|(candidate, text)| (candidate > version).then_some(text))
        .collect::<Vec<_>>();
    let Some(next) = newer.last() else {
        println!("Already up to date ({current}).");
        return Ok(());
    };
    let temporary = tempfile::Builder::new()
        .prefix(".engramma-download-")
        .tempdir_in(parent)?;
    let package = temporary.path().join("release");
    fs::create_dir(&package)?;
    release_package::unpack(next, true, &package)?;
    let notes = fs::read_to_string(package.join("CHANGELOG.md"))?;
    let headings =
        regex::Regex::new(r"(?m)^## ").map_err(|error| Error::fail(error.to_string()))?;
    for section in headings.split(&notes).skip(1) {
        let title = section.strip_prefix('[').unwrap_or(section);
        if newer.iter().any(|version| {
            title
                .strip_prefix(version)
                .and_then(|rest| rest.chars().next())
                .is_some_and(|c| c == ']' || c.is_whitespace())
        }) {
            println!("{}", section.trim());
        }
    }

    let original = temporary.path().join("original");
    fs::create_dir(&original)?;
    release_package::unpack(&current, true, &original)?;
    if clone {
        crate::update_clone::apply(
            root,
            &binary,
            next,
            &original.join("bin/eng"),
            &package.join("bin/eng"),
            temporary.path(),
        )?;
    } else {
        replace_package(root, &current, &package, &original)?;
    }
    println!("Updated Engramma to {next}.");
    Ok(())
}

fn replace_package(root: &Path, current: &str, package: &Path, original: &Path) -> Result<()> {
    if inventory(root)? != inventory(original)? {
        return Err(Error::fail("The installed package has local changes"));
    }
    let parent = root
        .parent()
        .ok_or_else(|| Error::fail("Cannot determine the installation directory"))?;
    let backup = tempfile::Builder::new()
        .prefix(&format!("engramma-{current}-"))
        .tempdir_in(parent)?;
    let previous = backup.path().join("program");
    fs::rename(package, &previous)?;
    let backup = backup.keep();
    // The displaced directory is retained outside the download staging area.
    if inventory(root)? != inventory(original)? {
        return Err(Error::fail("The installed package has local changes"));
    }
    renameat_with(
        CWD,
        root,
        CWD,
        backup.join("program"),
        RenameFlags::EXCHANGE,
    )
    .map_err(|error| Error::fail(format!("Cannot switch installation directories ({error})")))?;
    println!("Previous installation kept in {}", previous.display());
    Ok(())
}

fn inventory(root: &Path) -> Result<BTreeMap<PathBuf, (String, u32)>> {
    fn scan(root: &Path, dir: &Path, entries: &mut BTreeMap<PathBuf, (String, u32)>) -> Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                scan(root, &path, entries)?;
            } else if kind.is_file() {
                let relative = path
                    .strip_prefix(root)
                    .map_err(|_| Error::fail("Unexpected installation entry"))?;
                entries.insert(
                    relative.to_owned(),
                    (
                        digest(&File::open(&path)?)?,
                        entry.metadata()?.permissions().mode() & 0o111,
                    ),
                );
            } else {
                return Err(Error::fail(
                    "The installation contains a link or special file",
                ));
            }
        }
        Ok(())
    }
    let mut entries = BTreeMap::new();
    scan(root, root, &mut entries)?;
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use std::io::Cursor;

    const CURRENT: &str = "0.1.0-beta.1";
    const NEXT: &str = "0.1.0-beta.2";

    struct Fixture {
        temporary: tempfile::TempDir,
        original: PathBuf,
        next: PathBuf,
        installed: PathBuf,
    }

    fn release(root: &Path, version: &str, bad_checksum: bool) -> Result<()> {
        let version_dir = root.join(format!("v{version}"));
        fs::create_dir(&version_dir)?;
        let stem = format!("engramma-{version}");
        let filename = format!("{stem}.tar.gz");
        let archive = version_dir.join(&filename);
        let mut tar = tar::Builder::new(GzEncoder::new(
            File::create(&archive)?,
            Compression::default(),
        ));
        for (name, value) in [
            ("VERSION", version.to_owned()),
            (
                "CHANGELOG.md",
                format!("## {version} (test)\nRelease notes"),
            ),
        ] {
            let mut entry = tar::Header::new_gnu();
            entry.set_size(value.len() as u64);
            entry.set_mode(0o644);
            entry.set_cksum();
            tar.append_data(&mut entry, format!("{stem}/{name}"), Cursor::new(value))?;
        }
        tar.into_inner()?.finish()?;
        let checksum = if bad_checksum {
            "0".repeat(64)
        } else {
            digest(&File::open(archive)?)?
        };
        fs::write(
            version_dir.join("SHA256SUMS"),
            format!("{checksum}  {filename}\n"),
        )?;
        Ok(())
    }

    impl Fixture {
        fn new() -> Self {
            let temporary = tempfile::tempdir().unwrap();
            let root = temporary.path();
            let original = root.join("original");
            let next = root.join("next");
            let installed = root.join("program");
            for dir in [&original, &next, &installed] {
                fs::create_dir(dir).unwrap();
            }
            release(root, CURRENT, false).unwrap_or_else(|error| panic!("{}", error.message));
            let downloads = format!("file://{}", root.display());
            for dir in [&original, &installed] {
                release_package::unpack_from(CURRENT, false, dir, &downloads)
                    .unwrap_or_else(|error| panic!("{}", error.message));
            }
            Self {
                temporary,
                original,
                next,
                installed,
            }
        }

        fn next(&self, bad_checksum: bool) -> Result<()> {
            let root = self.temporary.path();
            release(root, NEXT, bad_checksum)?;
            release_package::unpack_from(
                NEXT,
                false,
                &self.next,
                &format!("file://{}", root.display()),
            )
        }

        fn apply(&self) -> Result<()> {
            replace_package(&self.installed, CURRENT, &self.next, &self.original)
        }
    }

    #[test]
    fn test_package_switch_keeps_original() {
        let case = Fixture::new();
        case.next(false)
            .unwrap_or_else(|error| panic!("{}", error.message));
        case.apply()
            .unwrap_or_else(|error| panic!("{}", error.message));
        assert_eq!(
            fs::read_to_string(case.installed.join("VERSION")).unwrap(),
            NEXT
        );
        let backups = fs::read_dir(case.temporary.path())
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("engramma-"))
            .map(|entry| fs::read_to_string(entry.path().join("program/VERSION")).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(backups, [CURRENT]);
    }

    #[test]
    fn test_modified_installation_survives() {
        let case = Fixture::new();
        case.next(false)
            .unwrap_or_else(|error| panic!("{}", error.message));
        let changelog = case.installed.join("CHANGELOG.md");
        fs::write(&changelog, "local edit").unwrap();
        assert!(
            case.apply()
                .err()
                .unwrap()
                .message
                .contains("local changes")
        );
        assert_eq!(fs::read_to_string(changelog).unwrap(), "local edit");
    }

    #[test]
    fn test_bad_checksum_leaves_old_program() {
        let case = Fixture::new();
        assert!(
            case.next(true)
                .err()
                .unwrap()
                .message
                .contains("checksum mismatch")
        );
        assert_eq!(
            fs::read_to_string(case.installed.join("VERSION")).unwrap(),
            CURRENT
        );
    }
}
