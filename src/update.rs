use crate::{
    Error, Result, archive,
    cancellation::Cancellation,
    config,
    picker::{self, Pane},
    release_package::{self, digest, installed_version},
    storage,
    style::Style,
};
use release_package::Package;
use rustix::fs::{CWD, RenameFlags, renameat_with};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

/// The same operation boundaries drive the app, interactive shell and pipes.
#[derive(Clone, Copy)]
pub(crate) enum Progress<'a> {
    App,
    Shell {
        config: &'a config::Config,
        style: &'a Style,
        non_interactive: bool,
    },
}

/// Three verified steps per package, then the installation switch.
/// Clones also check the source package before updating the checkout.
pub(crate) struct Steps<'a> {
    output: Progress<'a>,
    completed: std::cell::Cell<usize>,
    total: usize,
}

impl<'a> Steps<'a> {
    pub fn new(output: Progress<'a>, clone: bool) -> Self {
        Self {
            output,
            completed: Default::default(),
            total: if clone { 10 } else { 7 },
        }
    }

    pub fn step<T>(
        &self,
        active: &str,
        done: &str,
        operation: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let next = self.completed.get() + 1;
        let result = self
            .output
            .step(Some((next, self.total)), active, done, operation)?;
        self.completed.set(next);
        if matches!(self.output, Progress::App) {
            picker::scan_count(next, self.total);
        }
        Ok(result)
    }
}

impl Progress<'_> {
    pub(crate) fn step<T>(
        self,
        position: Option<(usize, usize)>,
        active: &str,
        done: &str,
        operation: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let result = match self {
            Self::App => {
                if let Some((step, total)) = position {
                    picker::scan_count(step - 1, total);
                }
                picker::phase(active);
                operation()
            }
            Self::Shell {
                config,
                style,
                non_interactive,
            } => {
                let activity = crate::activity::Activity::new(config, style, non_interactive);
                if activity.enabled() {
                    let label = position.map_or_else(
                        || active.to_owned(),
                        |(step, total)| format!("{step}/{total}  {active}"),
                    );
                    let result = activity.during(&label, |_| operation());
                    if result.is_ok() {
                        let bar = position.map_or_else(String::new, |(step, total)| {
                            let (full, empty) = if style.ascii_icons() {
                                ("#", ".")
                            } else {
                                ("━", "─")
                            };
                            format!(
                                "{}{}  ",
                                style.ok(&full.repeat(step)),
                                style.rule(&empty.repeat(total - step))
                            )
                        });
                        println!(" {bar}{} {done}", style.ok(style.ok_icon()));
                    }
                    result
                } else {
                    println!(" {active}");
                    operation()
                }
            }
        };
        result.map_err(|mut error| {
            if !error.interrupted() {
                let separator = match self {
                    Self::App => "\n",
                    Self::Shell { .. } => " — ",
                };
                error.message = format!("{active}{separator}{}", error.message);
            }
            error
        })
    }
}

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

/// Program file at the start of this process. An update moves the running one to
/// the copy it keeps, where a second update must never work.
static PROGRAM: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();

pub(crate) fn remember_program() {
    PROGRAM.get_or_init(running_program);
}

fn running_program() -> Option<PathBuf> {
    std::env::current_exe().ok()?.canonicalize().ok()
}

/// The installed program. It holds the lock that keeps another update out.
pub(crate) struct Installation<'a> {
    progress: Steps<'a>,
    root: PathBuf,
    binary: PathBuf,
    pub(crate) version: String,
    clone: bool,
    _guard: File,
}

/// A verified package, unpacked beside the installation.
pub(crate) struct Release {
    version: String,
    /// One panel for each version after the installed one.
    pub(crate) notes: Vec<Pane>,
    package: PathBuf,
    original: PathBuf,
    temporary: tempfile::TempDir,
}

pub(crate) struct Updated {
    pub(crate) version: String,
    /// Where the replaced program is kept.
    pub(crate) previous: PathBuf,
}

impl<'a> Installation<'a> {
    pub(crate) fn open(explicit: Option<&str>, progress: Progress<'a>) -> Result<Self> {
        let binary = PROGRAM
            .get()
            .cloned()
            .flatten()
            .ok_or_else(|| Error::fail("Cannot determine the installation directory"))?;
        let root = binary
            .ancestors()
            .skip(1)
            .find(|path| path.join("VERSION").is_file())
            .ok_or_else(|| Error::fail("Cannot determine the installation directory"))?
            .to_owned();
        if let Ok(archive) = archive::locate(explicit)
            && (archive.starts_with(&root) || root.starts_with(&archive))
        {
            return Err(Error::fail(
                "Update requires a program directory separate from the archive",
            ));
        }
        let guard = storage::lock(File::open(parent(&root)?)?, 0)
            .map_err(|_| Error::fail("Another update is running"))?;
        if running_program().as_ref() != Some(&binary) {
            return Err(Error::fail(
                "Engramma was updated meanwhile. Close it and open it again",
            ));
        }
        let clone = root.join(".git").symlink_metadata().is_ok();
        Ok(Self {
            progress: Steps::new(progress, clone),
            clone,
            version: installed_version(&root)?,
            binary,
            root,
            _guard: guard,
        })
    }

    pub(crate) fn interrupted(&self) -> Result<bool> {
        Ok(self.clone && crate::update_clone::interrupted(&self.root)?)
    }

    pub(crate) fn resume(&self) -> Result<Updated> {
        let (version, previous) = self.progress.output.step(
            None,
            "Resuming installation",
            "Installation resumed",
            || crate::update_clone::resume(&self.root, &self.binary),
        )?;
        Ok(Updated { version, previous })
    }

    /// Published versions after the installed one, oldest first.
    pub(crate) fn newer(&self) -> Result<Vec<String>> {
        let version = Version::parse(&self.version)
            .ok_or_else(|| Error::fail("Unrecognized installation version"))?;
        Ok(self
            .progress
            .output
            .step(
                None,
                "Checking published releases",
                "Checked published releases",
                releases,
            )?
            .into_iter()
            .filter_map(|(candidate, text)| (candidate > version).then_some(text))
            .collect())
    }

    /// Downloads and verifies the last of the newer versions.
    pub(crate) fn download(&self, newer: &[String]) -> Result<Release> {
        let next = newer
            .last()
            .ok_or_else(|| Error::fail("No newer release to install"))?;
        let temporary = tempfile::Builder::new()
            .prefix(".engramma-download-")
            .tempdir_in(parent(&self.root)?)?;
        let package = temporary.path().join("release");
        let original = temporary.path().join("original");
        for (version, directory, kind) in [
            (next, &package, Package::Release),
            (&self.version, &original, Package::Installed),
        ] {
            fs::create_dir(directory)?;
            release_package::unpack(version, kind, directory, &self.progress)?;
        }
        Ok(Release {
            notes: release_notes(&fs::read_to_string(package.join("CHANGELOG.md"))?, newer),
            version: next.clone(),
            package,
            original,
            temporary,
        })
    }

    pub(crate) fn install(&self, release: Release) -> Result<Updated> {
        let Release {
            version,
            package,
            original,
            temporary,
            ..
        } = release;
        let previous = if self.clone {
            crate::update_clone::apply(
                &self.root,
                &self.binary,
                &version,
                &original.join("bin/eng"),
                &package.join("bin/eng"),
                temporary.path(),
                &self.progress,
            )?
        } else {
            self.progress.step(
                &format!("Installing {version}"),
                &format!("Installed {version}"),
                || replace_package(&self.root, &self.version, &package, &original),
            )?
        };
        Ok(Updated { version, previous })
    }
}

fn parent(root: &Path) -> Result<&Path> {
    root.parent()
        .ok_or_else(|| Error::fail("Cannot determine the installation directory"))
}

pub(crate) fn run(
    explicit: Option<&str>,
    words: &[&str],
    config: &config::Config,
    style: &Style,
    non_interactive: bool,
) -> Result<()> {
    let mut dry = false;
    let mut yes = false;
    for word in words {
        match *word {
            "-n" | "--dry-run" => dry = true,
            "-y" | "--yes" => yes = true,
            flag if flag.starts_with('-') => {
                return Err(Error::usage("update", format!("Unknown option: {flag}")));
            }
            _ => {
                return Err(Error::usage(
                    "update",
                    "eng update does not accept arguments",
                ));
            }
        }
    }
    if dry && yes {
        return Err(Error::usage("update", "Choose either --dry-run or --yes"));
    }
    let cancel = Cancellation::new()?;
    let progress = Progress::Shell {
        config,
        style,
        non_interactive,
    };
    let confirm = |question: &str| {
        if yes {
            return Ok(true);
        }
        crate::terminal_prompt::approved(
            question,
            crate::terminal_prompt::interactive(non_interactive),
        )
    };
    run_update(explicit, config, style, dry, &cancel, progress, confirm).map_err(|error| {
        if error.message.is_empty() {
            return error;
        }
        cancel.check().err().unwrap_or_else(|| {
            Error::fail(format!(
                " {} Update stopped: {}",
                style.error(style.error_icon()),
                error.message
            ))
        })
    })
}

fn run_update(
    explicit: Option<&str>,
    config: &config::Config,
    style: &Style,
    dry: bool,
    cancel: &Cancellation,
    progress: Progress<'_>,
    confirm: impl Fn(&str) -> Result<bool>,
) -> Result<()> {
    let installation = Installation::open(explicit, progress)?;
    let current = &installation.version;
    crate::report::command_title("update", current, style);
    if installation.interrupted()? {
        println!(" An earlier update was interrupted.");
        if dry {
            println!(" Would resume installation. Nothing changed.");
            return Ok(());
        }
        if !confirm("Finish the interrupted update?")? {
            return Ok(());
        }
        cancel.check()?;
        let updated = installation.resume()?;
        show_updated(&updated, style);
        return Ok(());
    }
    let newer = installation.newer()?;
    let Some(next) = newer.last() else {
        println!(" {} Engramma is up to date", style.ok(style.ok_icon()));
        return Ok(());
    };
    if dry {
        println!(
            " would update {current} {} {next}\n Nothing changed.",
            style.arrow()
        );
        return Ok(());
    }
    println!(
        " {} Update available: {current} {} {next}",
        style.cyan(style.ahead()),
        style.arrow()
    );
    if !confirm("Install this update?")? {
        return Ok(());
    }
    cancel.check()?;
    let mut release = installation.download(&newer)?;
    let notes = std::mem::take(&mut release.notes);
    cancel.check()?;
    let updated = installation.install(release)?;
    show_release_notes(&notes, crate::report::width(config), style);
    show_updated(&updated, style);
    Ok(())
}

fn show_updated(updated: &Updated, style: &Style) {
    println!(
        " {} Updated Engramma to {}\n   {}",
        style.ok(style.done_icon()),
        updated.version,
        style.dim(&format!(
            "Previous version kept in {}",
            config::short(&updated.previous)
        ))
    );
}

/// The changelog sections of the given versions, without commit links and repeated items.
fn release_notes(changelog: &str, versions: &[String]) -> Vec<Pane> {
    use regex::Regex;
    use std::sync::LazyLock;

    static SECTION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^## ").expect("constant section pattern"));
    static HEADING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\[?([^\]\s]+)\]?(?:\([^)]*\))?\s*(?:\(([^)]*)\))?")
            .expect("constant heading pattern")
    });
    static COMMIT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\s*\(\[[0-9a-f]{7,40}\]\([^)]*\)\)").expect("constant commit pattern")
    });
    static LINK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\[([^\]]+)\]\([^)]*\)").expect("constant link pattern"));
    let mut panes = Vec::new();
    for section in SECTION.split(changelog).skip(1) {
        let mut rows = section.trim().lines();
        let Some(parts) = rows.next().and_then(|heading| HEADING.captures(heading)) else {
            continue;
        };
        if !versions.iter().any(|version| *version == parts[1]) {
            continue;
        }
        let mut lines: Vec<picker::Line> = Vec::new();
        let mut seen = BTreeSet::new();
        for row in rows.filter(|line| !line.trim().is_empty()) {
            if let Some(group) = row.strip_prefix("### ") {
                lines.push((Style::title, group.trim().into()));
                seen.clear();
                continue;
            }
            let item = row.strip_prefix("* ");
            let without_commit = COMMIT.replace_all(item.unwrap_or(row), "");
            let text = LINK.replace_all(&without_commit, "$1");
            let text = text.trim();
            let text = text.split_once(", closes ").map_or_else(
                || text.to_owned(),
                |(before, issues)| format!("{before} (closes {issues})"),
            );
            if item.is_none() {
                lines.push((Style::text, text));
            } else if seen.insert(text.clone()) {
                lines.push((Style::text, format!("{BULLET}{text}")));
            }
        }
        panes.push(Pane {
            title: parts.get(2).map_or_else(
                || parts[1].to_owned(),
                |date| format!("{} · {}", &parts[1], date.as_str()),
            ),
            lines,
        });
    }
    panes
}

const BULLET: &str = "• ";

fn show_release_notes(notes: &[Pane], width: usize, style: &Style) {
    for Pane { title, lines } in notes {
        println!("\n  {}", style.title(title));
        for (tone, line) in lines {
            let (first, next, text) = match line.strip_prefix(BULLET) {
                Some(text) => ("      • ", "        ", text),
                None => ("    ", "    ", line.as_str()),
            };
            let room = width.max(40) - next.len();
            for (index, part) in crate::report::wrap_words(text, room).iter().enumerate() {
                let indent = if index == 0 { first } else { next };
                println!("{indent}{}", tone(style, part));
            }
        }
    }
    println!();
}

fn replace_package(root: &Path, current: &str, package: &Path, original: &Path) -> Result<PathBuf> {
    if inventory(root)? != inventory(original)? {
        return Err(Error::fail("The installed package has local changes"));
    }
    let backup = tempfile::Builder::new()
        .prefix(&format!("engramma-{current}-"))
        .tempdir_in(parent(root)?)?;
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
    Ok(previous)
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
                release_package::unpack_from(
                    CURRENT,
                    Package::Source,
                    dir,
                    &downloads,
                    &Steps::new(Progress::App, true),
                )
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
                Package::Source,
                &self.next,
                &format!("file://{}", root.display()),
                &Steps::new(Progress::App, true),
            )
        }

        fn apply(&self) -> Result<()> {
            replace_package(&self.installed, CURRENT, &self.next, &self.original).map(|_| ())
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
