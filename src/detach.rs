use crate::{
    Error, Result, archive, archive_config,
    config::{self, Config, Workspace},
    destination,
    git::Repository,
    global_settings::Homes,
    installation,
    log::RunLog,
    project_destinations::memory_link,
    repository_context, session, storage,
    style::Style,
    workspace_checks::{Audit, Mode, files, manifest},
    workspace_edit::RESERVED_REPO_FOLDERS,
};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use std::{
    collections::BTreeSet,
    fs, io,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

struct Detacher<'a> {
    archive: &'a Path,
    audit: Audit,
    keep: BTreeSet<PathBuf>,
}

fn command(program: &str, args: &[&str], paths: &[&Path]) -> bool {
    Command::new(program)
        .args(args)
        .arg("--")
        .args(paths)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

impl Detacher<'_> {
    fn link(
        &mut self,
        local: &Path,
        label: &str,
        expected: Option<&Path>,
        repo: Option<&Path>,
    ) -> Result<()> {
        let Ok(target) = fs::read_link(local) else {
            return Ok(());
        };
        if !target.starts_with(self.archive)
            || target == self.archive
            || expected.is_some_and(|expected| target != expected)
        {
            return Ok(());
        }
        let parent = local
            .parent()
            .ok_or_else(|| Error::fail("missing link parent"))?;
        let location = destination::resolve(parent)?.join(local.file_name().unwrap_or_default());
        if self.keep.contains(&location) {
            return Ok(());
        }
        if location.starts_with(self.archive) || !crate::checkout::personal_destination(&location)?
        {
            self.audit.notice(
                None,
                "problem",
                format!("{label}: cannot detach a team file, leaving the link untouched"),
            );
            return Ok(());
        }
        if let Some(repo) = repo {
            let relative = local.strip_prefix(repo).ok().and_then(Path::to_str);
            if relative.is_none()
                || repository_context::untracked(
                    &Repository::new(repo),
                    relative.unwrap_or_default(),
                )? != Some(true)
            {
                self.audit.notice(
                    None,
                    "problem",
                    format!("{label}: cannot detach a team file, leaving the link untouched"),
                );
                return Ok(());
            }
        }
        if !target.exists() {
            self.audit.notice(
                None,
                "problem",
                format!(
                    "{label}: broken symlink to {}, leaving it",
                    config::short(&target)
                ),
            );
        } else if self.audit.mode == Mode::Dry {
            self.audit.notice(
                None,
                "planned",
                format!("{label}: symlink → copy of {}", config::short(&target)),
            );
        } else {
            match copy_link(local, &target) {
                Ok(()) => {
                    self.audit
                        .notice(None, "done", format!("{label}: symlink → independent copy"))
                }
                Err(error) => self
                    .audit
                    .notice(None, "problem", format!("{label}: {error}")),
            }
        }
        Ok(())
    }

    fn note(&mut self, repo: &Path, notes: &Path, name: &str) -> Result<()> {
        let note = notes.join("repo-notes").join(format!("{name}.md"));
        let file = repo.join("CLAUDE.local.md");
        let Ok(copy) = storage::Snapshot::read(&file) else {
            return Ok(());
        };
        let Some(contents) = copy.bytes() else {
            return Ok(());
        };
        let Some(keep_team_import) = repository_context::managed_note_import(contents, &note)
        else {
            return Ok(());
        };
        if !note.is_file() {
            return Ok(());
        }
        if repository_context::untracked(&Repository::new(repo), "CLAUDE.local.md")? != Some(true) {
            self.audit.notice(
                None,
                "problem",
                "CLAUDE.local.md: cannot detach a team file, leaving the note untouched",
            );
        } else if self.audit.mode == Mode::Dry {
            self.audit
                .notice(None, "planned", "CLAUDE.local.md: @import → note text");
        } else if repository_context::detached_note(&note, keep_team_import)
            .ok()
            .is_some_and(|bytes| copy.publish_with_mv(&bytes).is_ok())
        {
            self.audit
                .notice(None, "done", "CLAUDE.local.md: @import → note text");
        } else {
            self.audit.notice(
                None,
                "problem",
                "CLAUDE.local.md: note copy failed, the original reference stays",
            );
        }
        Ok(())
    }

    fn memory(&mut self, local: &Path, expected: Option<&Path>, label: &str) -> Result<()> {
        self.link(local, label, expected, None)
    }

    fn workspace(&mut self, name: &str, workspace: &Workspace) -> Result<()> {
        let notes = self.archive.join("workspaces").join(name);
        let root = &workspace.directory;
        let claude = config::directory("ENGRAMMA_CLAUDE_HOME", ".claude");
        let notes_start = self.audit.items.len();
        for entry in RESERVED_REPO_FOLDERS {
            self.link(&root.join(entry), entry, Some(&notes.join(entry)), None)?;
        }
        for item in &mut self.audit.items[notes_start..] {
            item.section = Some("notes");
        }
        let memory_start = self.audit.items.len();
        self.memory(
            &memory_link(&claude, root),
            Some(&notes.join("memory/_workspace")),
            "workspace memory",
        )?;
        for repo in &workspace.repos {
            let path = root.join(&repo.folder);
            self.memory(
                &memory_link(&claude, &path),
                Some(&notes.join("memory").join(&repo.folder)),
                &format!("memory of {}", repo.folder),
            )?;
            if !path.join(".git").exists() {
                continue;
            }
            let repo_start = self.audit.items.len();
            self.note(&path, &notes, &repo.folder)?;
            for (file, label) in [
                (".engramma-notes.md", "personal note for agents"),
                (".engramma-workspace.md", "workspace rules"),
            ] {
                self.link(&path.join(file), label, None, Some(&path))?;
            }
            if !path.join(".agents").is_symlink() && !path.join(".agents/skills").is_symlink() {
                for skill in files(&notes.join("skills").join(&repo.folder)) {
                    let Some(name) = skill.file_name().and_then(|name| name.to_str()) else {
                        continue;
                    };
                    if !skill.is_symlink() && skill.join("SKILL.md").is_file() && valid_skill(name)
                    {
                        self.link(
                            &path.join(".agents/skills").join(name),
                            name,
                            Some(&skill),
                            Some(&path),
                        )?;
                    }
                }
            }
            for file in files(&notes.join("repo-files").join(&repo.folder)) {
                if let Some(name) = file.file_name()
                    && file.exists()
                {
                    self.link(
                        &path.join(name),
                        &name.to_string_lossy(),
                        Some(&file),
                        Some(&path),
                    )?;
                }
            }
            for item in &mut self.audit.items[repo_start..] {
                item.repo = Some(repo.folder.clone());
            }
            let changes = &self.audit.items[repo_start..];
            let status = if changes.iter().any(|item| item.status == "problem") {
                "error"
            } else if self.audit.mode == Mode::Dry && !changes.is_empty() {
                "planned"
            } else {
                "fine"
            };
            self.audit.repos.push(crate::workspace_checks::Notice::new(
                Some(&repo.folder),
                status,
                "",
            ));
        }
        for item in &mut self.audit.items[memory_start..] {
            if item.repo.is_none() {
                item.section = Some("Claude memory");
            }
        }
        Ok(())
    }

    fn global(&mut self) -> Result<()> {
        for base in [
            config::directory("ENGRAMMA_CLAUDE_HOME", ".claude").join("skills"),
            config::home().join(".agents/skills"),
            config::directory("COPILOT_HOME", ".copilot").join("skills"),
        ] {
            for path in files(&base) {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if !name.starts_with('.') {
                    self.link(&path, &format!("skill {name}"), None, None)?;
                }
            }
        }
        let homes = Homes::load();
        for row in manifest(&storage::read_optional(
            &self.archive.join("global/links.txt"),
        )?) {
            let mut fields = row.split_whitespace();
            if let (Some(source), Some(target)) = (fields.next(), fields.next())
                && let Some(local) = homes.expand(target)
            {
                self.link(&local, source, None, None)?;
            }
        }
        Ok(())
    }

    fn previous_memories(&mut self) -> Result<()> {
        let claude = config::directory("ENGRAMMA_CLAUDE_HOME", ".claude");
        let workspaces = self.archive.join("workspaces");
        let mut memories: Vec<_> = files(&claude.join("projects"))
            .into_iter()
            .map(|project| project.join("memory"))
            .collect();
        memories.sort_unstable_by(|a, b| a.as_os_str().cmp(b.as_os_str()));
        for memory in memories {
            let managed = fs::read_link(&memory).is_ok_and(|target| {
                target.strip_prefix(&workspaces).is_ok_and(|relative| {
                    let mut fields = relative.components();
                    fields.next().is_some()
                        && fields
                            .next()
                            .is_some_and(|part| part.as_os_str() == "memory")
                        && fields.next().is_some()
                })
            });
            if managed {
                self.memory(
                    &memory,
                    None,
                    &format!("Claude memory in {}", config::short(&memory)),
                )?;
            }
        }
        Ok(())
    }

    fn detach_commands(&mut self) -> Result<()> {
        let executable = std::env::current_exe()?;
        let home = config::home();
        let data = config::directory("XDG_DATA_HOME", ".local/share");
        let mut links = vec![
            (home.join(".local/bin/eng"), executable.clone()),
            (home.join(".local/bin/engramma"), executable.clone()),
        ];
        if let Some(program) = executable
            .ancestors()
            .skip(1)
            .find(|path| path.join("completions/eng.bash").is_file())
        {
            links.extend([
                (
                    data.join("bash-completion/completions/eng"),
                    program.join("completions/eng.bash"),
                ),
                (
                    data.join("bash-completion/completions/engramma"),
                    program.join("completions/eng.bash"),
                ),
                (
                    data.join("zsh/site-functions/_eng"),
                    program.join("completions/_eng"),
                ),
            ]);
        }
        for (link, target) in links {
            if !self.keep.contains(&link)
                && fs::read_link(&link).is_ok_and(|actual| actual == target)
            {
                let message = config::short(&link);
                if self.audit.mode == Mode::Dry {
                    self.audit
                        .notice(None, "planned", format!("would remove {message}"));
                } else if fs::remove_file(&link).is_ok() {
                    self.audit
                        .notice(None, "done", format!("removed {message}"));
                } else {
                    self.audit
                        .notice(None, "problem", format!("cannot remove {message}"));
                }
            }
        }
        Ok(())
    }
}

fn valid_skill(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().enumerate().all(|(i, byte)| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || (i > 0 && byte == b'-')
        })
}

fn copy_link(link: &Path, target: &Path) -> io::Result<()> {
    let parent = link
        .parent()
        .ok_or_else(|| io::Error::other("missing link parent"))?;
    let original = link.symlink_metadata()?;
    let mut prefix = link.file_name().unwrap_or_default().as_bytes().to_vec();
    prefix.extend_from_slice(b".engramma-");
    let folder = tempfile::Builder::new()
        .prefix(std::ffi::OsStr::from_bytes(&prefix))
        .tempdir_in(parent)?;
    let copy = folder.path().join("copy");
    if !command("cp", &["-aH"], &[target, &copy])
        || !command("diff", &["-qr", "--no-dereference"], &[target, &copy])
    {
        return Err(io::Error::other("copy failed, the symlink stays"));
    }
    let old = folder.path().join("original");
    let same_link = |path: &Path| {
        fs::read_link(path).is_ok_and(|actual| actual == target)
            && path
                .symlink_metadata()
                .is_ok_and(|meta| meta.ino() == original.ino() && meta.dev() == original.dev())
    };
    if !same_link(link) {
        return Err(io::Error::other("the link changed during the copy"));
    }
    renameat_with(CWD, link, CWD, &old, RenameFlags::NOREPLACE)?;
    let folder = folder.keep();
    if !same_link(&old) || !command("mv", &["-Tn"], &[&copy, link]) || copy.exists() {
        if renameat_with(CWD, &old, CWD, link, RenameFlags::NOREPLACE).is_ok() {
            let _ = fs::remove_dir_all(&folder);
            return Err(io::Error::other("replacement failed, symlink restored"));
        }
        return Err(io::Error::other(format!(
            "replacement failed, original link in {}",
            config::short(&old)
        )));
    }
    fs::remove_dir_all(folder)?;
    Ok(())
}

pub(crate) fn run(
    explicit: Option<&str>,
    words: &[&str],
    config: &Config,
    style: &Style,
) -> Result<()> {
    let started = std::time::Instant::now();
    let mut dry = false;
    let mut uninstall = false;
    let mut verbose = false;
    let mut target = None;
    for &word in words {
        match word {
            "-n" | "--dry-run" => dry = true,
            "-v" | "--verbose" => verbose = true,
            "--uninstall" => uninstall = true,
            flag if flag.starts_with('-') => {
                return Err(Error::usage("detach", format!("Unknown option: {flag}")));
            }
            name if target.is_none() => target = Some(name),
            _ => {
                return Err(Error::usage(
                    "detach",
                    "Usage: eng detach <workspace | global | all>",
                ));
            }
        }
    }
    let name = target
        .ok_or_else(|| Error::usage("detach", "Usage: eng detach <workspace | global | all>"))?;
    if uninstall && name != "all" {
        return Err(Error::usage(
            "detach",
            "--uninstall works only with detach all",
        ));
    }
    let archive = archive::select(explicit)?;
    let _guard = if dry {
        None
    } else {
        Some(archive::lock(&archive)?)
    };
    let other = archive_config::saved()?.is_some_and(|path| {
        destination::resolve(Path::new(&path))
            .as_ref()
            .is_ok_and(|path| path != &archive)
    });
    if uninstall && other {
        return Err(Error::fail(
            "select the active archive to uninstall Engramma",
        ));
    }
    let mode = if dry { Mode::Dry } else { Mode::Apply };
    let mut tool = Detacher {
        archive: &archive,
        audit: Audit {
            mode,
            review: None,
            name: format!("detach {name}"),
            directory: archive.clone(),
            items: Vec::new(),
            repos: Vec::new(),
            memory: Vec::new(),
        },
        keep: BTreeSet::new(),
    };
    let title = if uninstall {
        "detach all --uninstall".into()
    } else {
        format!("detach {name}")
    };
    let verbose = crate::report::verbose(config, verbose);
    let width = crate::report::width(config);
    let mut log = RunLog::start(config);
    crate::report::header(
        &mut log,
        &title,
        if dry { "--dry-run local preview" } else { "" },
        Some(&archive),
        None,
        config,
        style,
        verbose,
    );
    let mut receipts = Vec::new();
    let mut audits = Vec::new();
    if uninstall {
        receipts = uninstall_recorded(&mut tool)?;
        crate::report::block(
            "installation",
            "recorded files",
            &tool.audit.items,
            style,
            width,
            verbose,
            !tool.audit.items.is_empty(),
        );
    }
    if !has_problems(&tool.audit) {
        let paths = config::workspace_paths()?;
        if matches!(name, "all" | "global") {
            let start = tool.audit.items.len();
            tool.global()?;
            let items = &tool.audit.items[start..];
            crate::report::block(
                "global",
                "skills and configuration",
                items,
                style,
                width,
                verbose,
                !items.is_empty(),
            );
        }
        if name != "global" {
            let names = if name == "all" {
                archive::workspaces(&archive)?
            } else {
                vec![name.into()]
            };
            for name in names {
                if !archive::valid_workspace(&name)
                    || !archive.join("workspaces").join(&name).is_dir()
                {
                    return Err(Error::usage(
                        "detach",
                        crate::archive::unknown_workspace(&archive, &name, true)?,
                    ));
                }
                let notes = archive.join("workspaces").join(&name);
                let workspace = Workspace::read(&notes, &name, config, &paths)?;
                for repo in &workspace.repos {
                    if repo.folder.contains('/')
                        || matches!(repo.folder.as_str(), ".." | "." | ".git")
                    {
                        return Err(Error::fail(format!(
                            "invalid repo directory: {}",
                            repo.folder
                        )));
                    }
                }
                if destination::resolve(&workspace.directory)?.starts_with(&archive) {
                    return Err(Error::fail("workspace destination is inside the archive"));
                }
                let start = tool.audit.items.len();
                tool.workspace(&name, &workspace)?;
                let audit = Audit {
                    name,
                    directory: workspace.directory,
                    mode,
                    review: None,
                    items: tool.audit.items.split_off(start),
                    repos: std::mem::take(&mut tool.audit.repos),
                    memory: Vec::new(),
                };
                crate::report::check_workspace(&audit, style, width, verbose, true);
                audits.push(audit);
            }
        }
        if name == "all" {
            let start = tool.audit.items.len();
            tool.previous_memories()?;
            let items = &tool.audit.items[start..];
            crate::report::block(
                "engramma",
                "memory in the previous locations",
                items,
                style,
                width,
                verbose,
                !items.is_empty(),
            );
            let start = tool.audit.items.len();
            if !other && !has_problems(&tool.audit) && !audits.iter().any(has_problems) {
                if !dry {
                    session::detach(style)?;
                } else if session::configured() {
                    let settings =
                        config::directory("ENGRAMMA_CLAUDE_HOME", ".claude").join("settings.json");
                    if !settings.is_symlink() {
                        tool.audit.notice(
                            None,
                            "planned",
                            format!(
                                "would remove the session-start hook from {}",
                                config::short(&settings)
                            ),
                        );
                    }
                }
                tool.detach_commands()?;
                if !has_problems(&tool.audit) {
                    if !dry {
                        for (receipt, absent) in receipts {
                            if absent {
                                let key = receipt.file_name().unwrap_or_default();
                                let state = config::directory("XDG_STATE_HOME", ".local/state")
                                    .join("engramma/merge")
                                    .join(key);
                                if !state.is_symlink() && state.is_dir() {
                                    fs::remove_dir_all(state)?;
                                }
                            }
                            fs::remove_file(receipt)?;
                        }
                    }
                    if archive_config::forget(&archive, dry)? {
                        tool.audit.notice(
                            None,
                            if dry { "planned" } else { "done" },
                            if dry {
                                "would forget the archive"
                            } else {
                                "archive detached from this computer"
                            },
                        );
                    }
                }
            }
            let items = &tool.audit.items[start..];
            if !items.is_empty() {
                crate::report::block(
                    "engramma",
                    "command and archive choice",
                    items,
                    style,
                    width,
                    verbose,
                    true,
                );
            }
        }
    }
    if !tool.audit.items.is_empty() {
        audits.push(tool.audit);
    }
    let failed = audits.iter().any(has_problems);
    for audit in &audits {
        crate::report::log_audit(audit, &mut log);
    }
    crate::report::summary_details(&audits, style, verbose, width, &mut log);
    crate::report::summary_outcome(
        &audits,
        style,
        &mut log,
        dry,
        failed,
        Some(started.elapsed()),
        verbose,
        width,
    );
    if failed { Err(Error::fail("")) } else { Ok(()) }
}

fn has_problems(audit: &Audit) -> bool {
    audit.items.iter().any(|item| item.status == "problem")
}

fn uninstall_recorded(tool: &mut Detacher<'_>) -> Result<Vec<(PathBuf, bool)>> {
    let key = storage::path_hash(tool.archive)?;
    let directory = installation::state(&key);
    if directory
        .symlink_metadata()
        .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
    {
        return Ok(Vec::new());
    }
    let unreadable = || {
        Error::fail(format!(
            "installation record unreadable in {}",
            config::short(&directory)
        ))
    };
    if directory.is_symlink() || !directory.is_dir() {
        return Err(unreadable());
    }
    let mut entries = fs::read_dir(&directory)
        .map_err(|_| unreadable())?
        .collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    let mut receipts = Vec::new();
    for entry in entries {
        if !entry.file_type()?.is_file() || entry.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let receipt = entry.path();
        match remove_recorded(tool, &receipt) {
            Ok(absent) => receipts.push((receipt, absent)),
            Err(error) => tool.audit.notice(None, "problem", error.message),
        }
    }
    Ok(receipts)
}

fn remove_recorded(tool: &mut Detacher<'_>, receipt: &Path) -> Result<bool> {
    let invalid = || {
        Error::fail(format!(
            "invalid installation record entry in {}",
            config::short(receipt)
        ))
    };
    let data = fs::read(receipt)?;
    let mut fields = data.split(|&byte| byte == 0);
    let (Some(file), Some(expected), Some(b""), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return Err(invalid());
    };
    let file = PathBuf::from(std::ffi::OsString::from_vec(file.to_vec()));
    let expected = std::str::from_utf8(expected).map_err(|_| invalid())?;
    let Some(parent) = file.parent().filter(|_| file.is_absolute()) else {
        return Err(invalid());
    };
    let Some(name) = file.file_name() else {
        return Err(invalid());
    };
    let pattern = regex::Regex::new(r"^(?:link:[0-9a-f]{64}|file:[0-9a-f]{64}:[0-7]{1,4})$")
        .map_err(|error| Error::fail(error.to_string()))?;
    if file != destination::resolve(parent)?.join(name)
        || receipt.file_name().and_then(|name| name.to_str())
            != Some(storage::path_hash(&file)?.as_str())
        || !pattern.is_match(expected)
    {
        return Err(invalid());
    }
    let current = installation::fingerprint(&file)
        .map_err(|_| Error::fail(format!("cannot verify {}", config::short(&file))))?;
    let Some(current) = current else {
        return Ok(true);
    };
    if current.starts_with("link:") {
        tool.keep.insert(file.clone());
    }
    let program = std::env::current_exe()?;
    let outside = !file.starts_with(tool.archive)
        && program
            .parent()
            .and_then(Path::parent)
            .is_none_or(|root| !file.starts_with(root))
        && Repository::new(parent).root()?.is_none();
    let shown = config::short(&file);
    if expected != current || !outside {
        tool.audit.notice(
            None,
            "warning",
            format!("kept {shown}: file changed or part of a checkout"),
        );
        return Ok(false);
    }
    if tool.audit.mode == Mode::Dry {
        tool.audit
            .notice(None, "planned", format!("would remove {shown}"));
        return Ok(false);
    }
    let stage = tempfile::Builder::new()
        .prefix(".engramma-uninstall-")
        .tempdir_in(parent)?;
    let old = stage.path().join(name);
    if !command("mv", &["-Tn"], &[&file, &old]) || old.symlink_metadata().is_err() {
        return Err(Error::fail(format!("cannot remove {shown}")));
    }
    let stage = stage.keep();
    if installation::fingerprint(&old).ok().flatten().as_deref() == Some(expected)
        && command("rm", &[], &[&old])
    {
        fs::remove_dir(stage)?;
        tool.audit.notice(None, "done", format!("removed {shown}"));
        return Ok(true);
    }
    let edited = installation::fingerprint(&old).ok().flatten().as_deref() != Some(expected);
    if renameat_with(CWD, &old, CWD, &file, RenameFlags::NOREPLACE).is_ok() {
        let _ = fs::remove_dir(&stage);
    } else {
        tool.audit.notice(
            None,
            "problem",
            format!("previous copy of {shown} kept in {}", config::short(&old)),
        );
    }
    if edited {
        tool.audit.notice(
            None,
            "warning",
            format!("kept {shown}: changed during the uninstall"),
        );
        Ok(false)
    } else {
        Err(Error::fail(format!("cannot remove {shown}")))
    }
}

pub(crate) fn release_integration(
    audit: &mut Audit,
    archive: &Path,
    file: &Path,
    source: &Path,
    label: &str,
    integration: Option<&str>,
) -> Result<()> {
    if !file.is_absolute()
        || !source.starts_with(archive)
        || !fs::read_link(file).is_ok_and(|target| target == source)
    {
        return Ok(());
    }
    let mut detacher = Detacher {
        archive,
        audit: Audit {
            mode: audit.mode,
            review: None,
            name: String::new(),
            directory: archive.to_owned(),
            items: Vec::new(),
            repos: Vec::new(),
            memory: Vec::new(),
        },
        keep: BTreeSet::new(),
    };
    if audit.mode == Mode::Check {
        let reason = integration.map_or_else(
            || "agent disabled on this computer".to_owned(),
            |name| format!("integration {name} off on this computer"),
        );
        audit.notice(
            None,
            "problem",
            format!("{label}: {reason}, still linked in {}", config::short(file)),
        );
        audit.suggest("eng setup keeps an independent copy");
    } else {
        detacher.link(file, label, Some(source), None)?;
        audit.items.extend(detacher.audit.items);
    }
    Ok(())
}

pub(crate) fn profile_transition(
    archive: &Path,
    config: &Config,
    style: &Style,
    previous: &config::AgentProfile,
    requested: &str,
    memory: bool,
    mode: Mode,
) -> Result<Vec<crate::workspace_checks::Notice>> {
    let list = storage::read_optional(&archive.join("global/requires.txt"))?;
    let implicit_codex = previous.selected.is_none()
        && crate::agents::installed("codex")
        && manifest(&list).any(|line| line.split_whitespace().next() == Some("codex"));
    let enabled_before = |agent| {
        crate::project_destinations::agent(previous, agent) || (agent == "codex" && implicit_codex)
    };
    let enabled_after = |agent| requested.split(',').any(|entry| entry == agent);
    let disabled = ["claude", "codex", "copilot"]
        .into_iter()
        .filter(|&agent| enabled_before(agent) && !enabled_after(agent))
        .collect::<BTreeSet<_>>();
    let shared = requested == "none" && previous.selected.as_deref() != Some("none");
    let context =
        shared || (requested == "claude" && (enabled_before("codex") || enabled_before("copilot")));
    let stop_memory = previous.claude_memory && !memory;
    if disabled.is_empty() && !shared && !context && !stop_memory {
        return Ok(Vec::new());
    }
    let mut change = Detacher {
        archive,
        audit: Audit {
            mode,
            review: None,
            name: "agent selection".into(),
            directory: archive.to_owned(),
            items: Vec::new(),
            repos: Vec::new(),
            memory: Vec::new(),
        },
        keep: BTreeSet::new(),
    };
    let homes = Homes::load();
    for row in manifest(&storage::read_optional(&archive.join("global/links.txt"))?) {
        let mut fields = row.split_whitespace();
        if let (Some(source), Some(target)) = (fields.next(), fields.next())
            && let Some(local) = homes.expand(target)
            && homes
                .agent(source, &local)
                .is_some_and(|agent| disabled.contains(agent))
        {
            change.link(&local, source, None, None)?;
        }
    }
    for (agent, dir) in [
        (
            "claude",
            config::directory("ENGRAMMA_CLAUDE_HOME", ".claude").join("skills"),
        ),
        ("codex", config::home().join(".agents/skills")),
        (
            "copilot",
            config::directory("COPILOT_HOME", ".copilot").join("skills"),
        ),
    ] {
        if disabled.contains(agent) {
            for local in files(&dir) {
                let name = local.file_name().unwrap_or_default().to_string_lossy();
                if !name.starts_with('.') {
                    change.link(&local, &format!("skill {name} ({agent})"), None, None)?;
                }
            }
        }
    }
    if !disabled.is_empty() || shared || context {
        let paths = config::workspace_paths()?;
        for name in archive::workspaces(archive)? {
            let notes = archive.join("workspaces").join(&name);
            let work = Workspace::read(&notes, &name, config, &paths)?;
            if disabled.contains("claude") {
                change.link(
                    &work.directory.join(".claude"),
                    "workspace Claude configuration",
                    Some(&notes.join(".claude")),
                    None,
                )?;
            }
            if shared {
                change.link(
                    &work.directory.join("AGENTS.md"),
                    "workspace rules",
                    Some(&notes.join("AGENTS.md")),
                    None,
                )?;
            }
            for repo in work.repos {
                if repo.folder.contains('/') || matches!(repo.folder.as_str(), ".." | "." | ".git")
                {
                    return Err(Error::fail(format!(
                        "invalid repo directory: {}",
                        repo.folder
                    )));
                }
                let root = work.directory.join(&repo.folder);
                if !root.join(".git").exists() {
                    continue;
                }
                let files_dir = notes.join("repo-files").join(&repo.folder);
                let mut entries = Vec::new();
                if disabled.contains("claude") {
                    change.note(&root, &notes, &repo.folder)?;
                    entries.extend([".claude", "CLAUDE.md", "CLAUDE.local.md"]);
                }
                if disabled.contains("codex") {
                    entries.push(".codex");
                }
                if disabled.contains("copilot") {
                    entries.push(".copilot");
                }
                if shared {
                    entries.extend([".agents", "AGENTS.md", "AGENTS.override.md"]);
                    for skill in files(&notes.join("skills").join(&repo.folder)) {
                        if let Some(name) = skill.file_name().and_then(|name| name.to_str())
                            && valid_skill(name)
                            && skill.join("SKILL.md").is_file()
                            && !root.join(".agents").is_symlink()
                            && !root.join(".agents/skills").is_symlink()
                        {
                            change.link(
                                &root.join(".agents/skills").join(name),
                                name,
                                Some(&skill),
                                Some(&root),
                            )?;
                        }
                    }
                }
                for file in entries {
                    change.link(
                        &root.join(file),
                        file,
                        Some(&files_dir.join(file)),
                        Some(&root),
                    )?;
                }
                if context {
                    for (file, source) in [
                        (
                            ".engramma-notes.md",
                            notes.join("repo-notes").join(format!("{}.md", repo.folder)),
                        ),
                        (".engramma-workspace.md", notes.join("AGENTS.md")),
                    ] {
                        change.link(&root.join(file), file, Some(&source), Some(&root))?;
                    }
                }
            }
        }
    }
    if stop_memory {
        change.previous_memories()?;
    }
    let mut quiet_log = RunLog::disabled();
    if change
        .audit
        .items
        .iter()
        .any(|item| item.status == "problem")
    {
        crate::report::audit(&change.audit, style, &mut quiet_log, false);
        return Err(Error::fail("cannot save the agent selection"));
    }
    Ok(change.audit.items)
}
