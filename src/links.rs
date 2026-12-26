use crate::{Result, config, git::Repository};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub(crate) enum State {
    Linked,
    Missing,
    ForeignLink(PathBuf),
    /// Link into the archive, to a file that moved or is gone.
    Orphan,
    IdenticalFile,
    Divergent,
    Checkout(Option<String>),
    Directory {
        new_files: usize,
        different: Vec<PathBuf>,
    },
    Unsupported,
    Interrupted(PathBuf),
}

fn read_block(file: &mut fs::File, buffer: &mut [u8]) -> io::Result<usize> {
    let mut total = 0;
    while total < buffer.len() {
        match file.read(&mut buffer[total..]) {
            Ok(0) => break,
            Ok(count) => total += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(total)
}

pub(crate) fn same_bytes(first: &Path, second: &Path) -> bool {
    let check = || -> io::Result<bool> {
        let a = fs::metadata(first)?;
        let b = fs::metadata(second)?;
        if !a.is_file() || !b.is_file() || a.len() != b.len() {
            return Ok(false);
        }
        let mut first = fs::File::open(first)?;
        let mut second = fs::File::open(second)?;
        let mut a = [0; 8192];
        let mut b = [0; 8192];
        loop {
            let a_count = read_block(&mut first, &mut a)?;
            let b_count = read_block(&mut second, &mut b)?;
            if a_count != b_count || a[..a_count] != b[..b_count] {
                return Ok(false);
            }
            if a_count == 0 {
                return Ok(true);
            }
        }
    };
    check().unwrap_or(false)
}

fn interrupted(link: &Path) -> Option<PathBuf> {
    let parent = link.parent()?;
    let file = link.file_name()?;
    let prefix = format!("{}.engramma-", file.to_string_lossy());
    fs::read_dir(parent)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|entry| {
            entry
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with(&prefix))
        })
        .map(|entry| entry.join("original"))
        .filter(|path| path.is_dir())
        .min()
}

fn directory(first: &Path, target: &Path) -> io::Result<State> {
    let mut files = Vec::new();
    let mut directories = vec![first.to_path_buf()];
    while let Some(dir) = directories.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                directories.push(entry.path());
            } else if kind.is_file() {
                files.push(entry.path());
            } else {
                return Ok(State::Unsupported);
            }
        }
    }
    files.sort_unstable();
    let mut new_files = 0;
    let mut different = Vec::new();
    for file in files {
        let relative = file.strip_prefix(first).map_err(io::Error::other)?;
        let archived = target.join(relative);
        if !archived.exists() {
            new_files += 1;
        } else if !archived.is_file() || !same_bytes(&file, &archived) {
            different.push(relative.to_path_buf());
        }
    }
    Ok(State::Directory {
        new_files,
        different,
    })
}

pub(crate) fn inspect(archive: &Path, target: &Path, link: &Path) -> Result<State> {
    if let Some(original) = interrupted(link) {
        return Ok(State::Interrupted(original));
    }
    let metadata = match link.symlink_metadata() {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(State::Missing),
        Err(error) => return Err(error.into()),
    };
    if metadata.is_symlink() {
        let existing = fs::read_link(link)?;
        return Ok(if existing == target {
            State::Linked
        } else if existing.starts_with(archive) && !existing.exists() {
            State::Orphan
        } else {
            State::ForeignLink(existing)
        });
    }
    if metadata.is_dir() && link.join(".git").exists() {
        let origin = Repository::new(link)
            .probe(&["remote", "get-url", "origin"])?
            .map(|raw| String::from_utf8_lossy(&raw).trim_end().to_owned());
        return Ok(State::Checkout(origin));
    }
    if metadata.is_dir() && target.starts_with(archive) && !target.is_file() {
        return Ok(directory(link, target)?);
    }
    if metadata.is_file() && target.is_file() && same_bytes(link, target) {
        return Ok(State::IdenticalFile);
    }
    Ok(State::Divergent)
}

pub(crate) fn describe(state: State, label: &str, link: &Path, adopt: bool) -> (bool, String) {
    let (ok, detail) = match state {
        State::Linked => (true, "→ symlink ok".into()),
        State::Missing => (false, ": symlink missing".into()),
        State::Orphan => (
            false,
            ": symlink to a file that moved in the archive".into(),
        ),
        State::ForeignLink(path) => (
            false,
            format!(
                ": symlink to {}, not to engramma: leaving it alone",
                config::short(&path)
            ),
        ),
        State::Checkout(origin) => {
            let origin = origin.map_or_else(String::new, |url| format!(" of {url}"));
            (
                false,
                format!(" is a git clone{origin}, not engramma's notes: leaving it alone"),
            )
        }
        State::IdenticalFile => (
            false,
            ": identical copy of engramma's file in place of the symlink (eng sync replaces it)"
                .into(),
        ),
        State::Directory { new_files, .. } if !adopt && new_files > 0 => (
            false,
            format!(
                ": local directory with {new_files} files engramma does not have, leaving it alone ({})",
                config::short(link)
            ),
        ),
        State::Directory { different, .. } if !different.is_empty() => {
            let names = different
                .iter()
                .take(5)
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(" ");
            (
                false,
                format!(
                    ": local directory with files that differ from engramma's: {names} ({})",
                    config::short(link)
                ),
            )
        }
        State::Directory { new_files, .. } => (
            false,
            format!(
                ": local directory in place of the symlink (eng sync merges it into engramma: {new_files} new files)"
            ),
        ),
        State::Unsupported => (
            false,
            ": the directory contains links or special items; leaving it untouched".into(),
        ),
        State::Divergent => (
            false,
            format!(
                ": local file differs from engramma's, not overwriting it ({})",
                config::short(link)
            ),
        ),
        State::Interrupted(path) => (
            false,
            format!(
                ": adoption interrupted; original directory kept in {}",
                config::short(&path)
            ),
        ),
    };
    let separator = if ok { " " } else { "" };
    (ok, format!("{label}{separator}{detail}"))
}
