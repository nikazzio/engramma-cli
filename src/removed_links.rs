use crate::workspace_checks::Status;
use crate::{Result, config, git::Repository, global_settings::Homes, manifest};
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

struct Removed {
    source: String,
    relative: String,
    link: PathBuf,
    expected: PathBuf,
    committed: bool,
}

/// Folders that have held the shared files. Links and commits remember both names.
const FOLDERS: [&str; 2] = ["shared", "global"];

/// Files that listed the links before `engramma.toml`, one `source destination` per
/// line. A link can be older than the conversion of the archive.
const FORMER_LISTS: [&str; 2] = ["shared/links.txt", "global/links.txt"];

/// Every source and destination that the archive has ever listed in a commit.
fn history(git: &Repository<'_>) -> Result<BTreeSet<(String, String)>> {
    let patches = |options: &[&str], files: &[&str]| -> Result<String> {
        let base = ["log", "--format=", "-p", "--no-color", "--no-ext-diff"];
        let patches = git.probe(&[&base, options, &["--"], files].concat())?;
        Ok(String::from_utf8_lossy(&patches.unwrap_or_default()).into_owned())
    };
    let mut entries = patches(&[], &FORMER_LISTS)?
        .lines()
        .filter_map(|line| line.strip_prefix(['+', '-']))
        .filter(|line| !line.starts_with(['+', '-']))
        .filter_map(former_entry)
        .collect::<BTreeSet<_>>();
    // With the whole file as context each patch holds both of its versions.
    let patches = patches(&["--unified=1000000"], &[manifest::ARCHIVE])?;
    for version in versions(&patches) {
        entries.extend(manifest::listed_links(&version));
    }
    Ok(entries)
}

/// The text before and after each patch that has the whole file as context.
fn versions(patches: &str) -> impl Iterator<Item = String> {
    patches.split("\n@@ ").skip(1).flat_map(|patch| {
        ['-', '+'].map(|side| {
            patch
                .lines()
                // The rest of the line with the position.
                .skip(1)
                .take_while(|line| !line.starts_with("diff --git "))
                .filter_map(|line| line.strip_prefix([side, ' ']))
                .flat_map(|line| [line, "\n"])
                .collect()
        })
    })
}

fn former_entry(line: &str) -> Option<(String, String)> {
    let mut fields = line.split('#').next()?.split_whitespace();
    Some((fields.next()?.into(), fields.next()?.into()))
}

/// A link left where the archive placed it before its destination changed.
pub(crate) struct Moved {
    pub(crate) source: String,
    pub(crate) link: PathBuf,
    pub(crate) file: PathBuf,
    /// The new destination is ready, so the old link can go.
    pub(crate) replaced: bool,
}

pub(crate) fn moved(dir: &Path) -> Result<Vec<Moved>> {
    let homes = Homes::load();
    let listed = manifest::Archive::load(dir)?
        .links
        .into_iter()
        .filter_map(|link| Some((link.file, homes.expand(&link.to)?)))
        .collect::<Vec<_>>();
    let mut moved = Vec::new();
    for (source, target) in history(&Repository::new(dir))? {
        let Some(link) = homes.expand(&target) else {
            continue;
        };
        let Some(file) = fs::read_link(&link).ok().filter(|target| {
            FOLDERS
                .iter()
                .any(|folder| *target == dir.join(folder).join(&source))
        }) else {
            continue;
        };
        let mut destinations = listed
            .iter()
            .filter(|(name, _)| *name == source)
            .map(|(_, path)| path)
            .peekable();
        if destinations.peek().is_none()
            || listed.iter().any(|(_, path)| *path == link)
            || !dir.join("shared").join(&source).exists()
        {
            continue;
        }
        let replaced = destinations.all(|path| path.exists());
        moved.push(Moved {
            source,
            link,
            file,
            replaced,
        });
    }
    Ok(moved)
}

fn list(dir: &Path) -> Result<Vec<Removed>> {
    let git = Repository::new(dir);
    let homes = Homes::load();
    let mut removed = Vec::new();
    for (source, target) in history(&git)? {
        let Some(link) = homes.expand(&target) else {
            continue;
        };
        // A file still in the archive only needs a new link.
        if link.exists() || dir.join("shared").join(&source).exists() {
            continue;
        }
        let Some(relative) = FOLDERS
            .iter()
            .map(|folder| format!("{folder}/{source}"))
            .find(|path| fs::read_link(&link).is_ok_and(|target| target == dir.join(path)))
        else {
            continue;
        };
        let expected = dir.join(&relative);
        let committed = git
            .probe(&["cat-file", "-e", &format!("HEAD:{relative}")])?
            .is_none();
        removed.push(Removed {
            source,
            relative,
            link,
            expected,
            committed,
        });
    }
    Ok(removed)
}

pub(crate) fn check(dir: &Path, audit: &mut crate::workspace_checks::Audit) -> Result<()> {
    for Removed {
        source,
        link,
        committed,
        ..
    } in list(dir)?
    {
        let path = config::short(&link);
        if committed {
            audit.sync_solves(
                None,
                format!("{source}: removed from engramma, {path} points to nothing"),
            );
        } else {
            audit.notice(
                None,
                Status::Problem,
                format!(
                    "{source}: deleted in engramma but not committed, {path} points to nothing"
                ),
            );
        }
    }
    Ok(())
}

pub(crate) fn report(dir: &Path, write: bool, session: bool) -> Result<()> {
    report_to(dir, write, session, |line| println!("{line}"))
}

pub(crate) fn report_to(
    dir: &Path,
    write: bool,
    session: bool,
    mut emit: impl FnMut(&str),
) -> Result<()> {
    let git = Repository::new(dir);
    for Removed {
        source,
        relative,
        link,
        expected,
        committed,
    } in list(dir)?
    {
        let path = config::short(&link);
        if !committed && !session {
            emit(&format!(
                "{source}: deleted in engramma but not committed, {path} points to nothing"
            ));
        } else if !committed {
            emit(&format!(
                "engramma: {source} is deleted in engramma but not committed; {path} points to nothing."
            ));
        } else if !write {
            emit(&format!(
                "{source}: removed from engramma, {path} would become an independent copy of its last version"
            ));
        } else if crate::cancellation::interrupted() {
            return Ok(());
        } else if restore(&git, &relative, &link, &expected).unwrap_or(false) {
            if session {
                emit(&format!(
                    "engramma: {source} was removed from engramma; {path} is now an independent copy of its last version."
                ));
            } else {
                emit(&format!(
                    "{source}: removed from engramma, {path} is now an independent copy of its last version"
                ));
            }
        } else {
            emit(&format!(
                "{source}: removed from engramma and its last version could not be restored in {path}. Retry with eng sync shared."
            ));
        }
    }
    Ok(())
}

fn restore(git: &Repository<'_>, relative: &str, link: &Path, expected: &Path) -> Result<bool> {
    let Some(commit) = git.probe(&[
        "log",
        "-1",
        "--format=%H",
        "--diff-filter=D",
        "--",
        relative,
    ])?
    else {
        return Ok(false);
    };
    let commit = String::from_utf8_lossy(&commit);
    let commit = commit.trim_end();
    if commit.is_empty() {
        return Ok(false);
    }
    let revision = format!("{commit}^");
    let Some(entry) = git.probe(&["ls-tree", &revision, "--", relative])? else {
        return Ok(false);
    };
    let mode = match entry.split(|&byte| byte == b' ').next() {
        Some(b"100644") => 0o644,
        Some(b"100755") => 0o755,
        _ => return Ok(false),
    };
    let Some(bytes) = git.probe(&["show", &format!("{revision}:{relative}")])? else {
        return Ok(false);
    };
    if crate::cancellation::interrupted() {
        return Ok(false);
    }
    let parent = link.parent().unwrap_or(Path::new("."));
    let original = link.symlink_metadata()?;
    if !original.is_symlink() || fs::read_link(link)? != expected {
        return Ok(false);
    }
    let mut staging = tempfile::Builder::new()
        .prefix(".engramma-restore-")
        .tempfile_in(parent)?;
    staging.write_all(&bytes)?;
    staging
        .as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    let current = link.symlink_metadata()?;
    if !current.is_symlink()
        || current.ino() != original.ino()
        || current.dev() != original.dev()
        || fs::read_link(link)? != expected
        || link.exists()
    {
        return Ok(false);
    }
    if crate::cancellation::interrupted() {
        return Ok(false);
    }
    staging.persist(link).map_err(|error| error.error)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_with_the_whole_file_gives_both_versions() {
        let patches = "diff --git a/engramma.toml b/engramma.toml
index 1..2 100644
--- a/engramma.toml
+++ b/engramma.toml
@@ -1,4 +1,4 @@ format = 1
 [[links]]
 file = \"tool\"
-to = \"old\"
+to = \"new\"
\\ No newline at end of file

diff --git a/engramma.toml b/engramma.toml
new file mode 100644
--- /dev/null
+++ b/engramma.toml
@@ -0,0 +1 @@
+format = 1
";
        let versions = versions(patches).collect::<Vec<_>>();
        assert_eq!(
            versions,
            [
                "[[links]]\nfile = \"tool\"\nto = \"old\"\n",
                "[[links]]\nfile = \"tool\"\nto = \"new\"\n",
                "",
                "format = 1\n",
            ]
        );
        let links = manifest::listed_links(&versions[0]);
        assert_eq!(links, [("tool".to_owned(), "old".to_owned())]);
    }
}
