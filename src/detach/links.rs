use crate::{
    Error, Result, checkout, config, destination,
    git::Repository,
    repository_context, storage,
    workspace_checks::{Audit, AuditScope, Mode, Status, files},
};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use std::{
    collections::BTreeSet,
    fs, io,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Replaces links into the archive with independent copies, or plans it.
pub(super) struct Detacher<'a> {
    pub(super) archive: &'a Path,
    pub(super) audit: Audit,
    /// Links that the uninstall decided to leave as they are.
    pub(super) keep: BTreeSet<PathBuf>,
}

impl<'a> Detacher<'a> {
    pub(super) fn new(archive: &'a Path, scope: AuditScope, name: String, mode: Mode) -> Self {
        Self {
            archive,
            audit: Audit {
                scope,
                mode,
                name,
                directory: archive.to_owned(),
                items: Vec::new(),
                repos: Vec::new(),
                memory: Vec::new(),
            },
            keep: BTreeSet::new(),
        }
    }

    pub(super) fn dry(&self) -> bool {
        self.audit.mode == Mode::Dry
    }

    pub(super) fn notice(&mut self, status: Status, message: impl Into<String>) {
        self.audit.notice(None, status, message);
    }

    /// Detaches one link. Leaves alone what does not point to the expected file of
    /// the archive, or to the archive when there is none.
    pub(super) fn link(
        &mut self,
        local: &Path,
        label: &str,
        expected: Option<&Path>,
        repo: Option<&Path>,
    ) -> Result<()> {
        if self.audit.stopped() {
            return Ok(());
        }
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
        let source = config::short(&target);
        let personal = self.personal(local, &location, repo)?;
        // Ctrl+C also ends the question to Git, and leaves it without an answer.
        if self.audit.stopped() {
            return Ok(());
        }
        let (status, message) = if !personal {
            (
                Status::Problem,
                "cannot detach a team file, leaving the link untouched".into(),
            )
        } else if !target.exists() {
            (
                Status::Problem,
                format!("broken symlink to {source}, leaving it"),
            )
        } else if self.dry() {
            (Status::Planned, format!("symlink → copy of {source}"))
        } else {
            match copy_link(local, &target) {
                Ok(()) => (Status::Done, "symlink → independent copy".into()),
                Err(error) => (Status::Problem, error.to_string()),
            }
        };
        self.notice(status, format!("{label}: {message}"));
        Ok(())
    }

    /// Whether a link belongs to the user and not to the team of a repository.
    fn personal(&self, local: &Path, location: &Path, repo: Option<&Path>) -> Result<bool> {
        if location.starts_with(self.archive) || !checkout::personal_destination(location)? {
            return Ok(false);
        }
        let Some(repo) = repo else {
            return Ok(true);
        };
        let Some(relative) = local.strip_prefix(repo).ok().and_then(Path::to_str) else {
            return Ok(false);
        };
        Ok(repository_context::untracked(&Repository::new(repo), relative)? == Some(true))
    }

    /// Detaches the skills in a folder of this computer.
    pub(super) fn skills(&mut self, folder: &Path, suffix: &str) -> Result<()> {
        for local in files(folder) {
            let name = local.file_name().unwrap_or_default().to_string_lossy();
            if !name.starts_with('.') {
                self.link(&local, &format!("skill {name}{suffix}"), None, None)?;
            }
        }
        Ok(())
    }

    pub(super) fn repo_skills(&mut self, repo: &Path, source: &Path, root: &str) -> Result<()> {
        let parent = repo.join(root);
        let skills = parent.join("skills");
        if parent.is_symlink() || skills.is_symlink() {
            return Ok(());
        }
        for skill in files(source) {
            if let Some(name) = skill.file_name().and_then(|name| name.to_str())
                && repository_context::valid_skill(name)
                && !skill.is_symlink()
                && skill.join("SKILL.md").is_file()
            {
                self.link(&skills.join(name), name, Some(&skill), Some(repo))?;
            }
        }
        Ok(())
    }

    pub(super) fn note(&mut self, repo: &Path, notes: &Path, name: &str) -> Result<()> {
        if self.audit.stopped() {
            return Ok(());
        }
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
        let personal = repository_context::untracked(&Repository::new(repo), "CLAUDE.local.md")?;
        if self.audit.stopped() {
            return Ok(());
        }
        let (status, message) = if personal != Some(true) {
            (
                Status::Problem,
                "cannot detach a team file, leaving the note untouched",
            )
        } else if self.dry() {
            (Status::Planned, "@import → note text")
        } else if repository_context::detached_note(&note, keep_team_import)
            .ok()
            .is_some_and(|bytes| copy.publish(&bytes).is_ok())
        {
            (Status::Done, "@import → note text")
        } else {
            (
                Status::Problem,
                "note copy failed, the original reference stays",
            )
        };
        self.notice(status, format!("CLAUDE.local.md: {message}"));
        Ok(())
    }
}

pub(super) fn command(program: &str, args: &[&str], paths: &[&Path]) -> bool {
    Command::new(program)
        .args(args)
        .arg("--")
        .args(paths)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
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
    let staged = copy.symlink_metadata()?;
    let same_link = |path: &Path| {
        fs::read_link(path).is_ok_and(|actual| actual == target)
            && path
                .symlink_metadata()
                .is_ok_and(|meta| meta.ino() == original.ino() && meta.dev() == original.dev())
    };
    if !same_link(link) {
        return Err(io::Error::other("the link changed during the copy"));
    }
    renameat_with(CWD, link, CWD, &copy, RenameFlags::EXCHANGE)?;
    if same_link(&copy) {
        return Ok(());
    }

    // Never delete a concurrent replacement when cleaning up the staging directory.
    let is_copy = |path: &Path| {
        path.symlink_metadata()
            .is_ok_and(|meta| meta.ino() == staged.ino() && meta.dev() == staged.dev())
    };
    if is_copy(link)
        && renameat_with(CWD, link, CWD, &copy, RenameFlags::EXCHANGE).is_ok()
        && is_copy(&copy)
        && command("diff", &["-qr", "--no-dereference"], &[target, &copy])
    {
        return Err(io::Error::other("link changed during replacement"));
    }
    let saved = folder.keep().join("copy");
    Err(io::Error::other(format!(
        "concurrent replacement preserved in {}",
        config::short(&saved)
    )))
}
