use crate::{
    Result,
    config::{self, AgentProfile},
    git::Repository,
    links,
    project_destinations::{agent, enabled_file},
    repo_state::repo_details,
    storage,
    workspace_checks::{Audit, Mode, Notice, Status, files, manifest, report_lock},
    workspace_environment,
};
use std::{
    fs,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

const WORKTREE: &str = ".worktreeinclude";
const WORKTREE_HEADER: &str =
    "# Engramma: personal files copied into new worktrees. eng sync rewrites this file. sha256";

pub(crate) fn untracked(git: &Repository<'_>, file: &str) -> Result<Option<bool>> {
    let path = format!(":(literal){file}");
    let tree = if git
        .probe(&["rev-parse", "--verify", "--quiet", "HEAD"])?
        .is_some()
    {
        &["ls-files", "--with-tree=HEAD", "--", &path][..]
    } else {
        let Some(reference) = git.probe(&["symbolic-ref", "--quiet", "HEAD"])? else {
            return Ok(None);
        };
        let Some(reference) = std::str::from_utf8(&reference).ok().map(str::trim_end) else {
            return Ok(None);
        };
        // exists reports 2 only for a missing ref, and 1 for an unreadable ref.
        let status = git
            .command(&["show-ref", "--exists", reference])
            .output()?
            .status;
        if status.code() == Some(129) {
            let Some(path) = git.probe(&[
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                reference,
            ])?
            else {
                return Ok(None);
            };
            let path = Path::new(std::ffi::OsStr::from_bytes(
                path.strip_suffix(b"\n").unwrap_or(&path),
            ));
            if !path.is_absolute()
                || !path
                    .symlink_metadata()
                    .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
                || git
                    .command(&["show-ref", "--verify", "--quiet", reference])
                    .output()?
                    .status
                    .code()
                    != Some(1)
            {
                return Ok(None);
            }
        } else if status.code() != Some(2) {
            return Ok(None);
        }
        &["ls-files", "--", &path][..]
    };
    Ok(git.probe(tree)?.map(|output| output.is_empty()))
}

fn exclusions(git: &Repository<'_>) -> Result<Option<PathBuf>> {
    let Some(path) = git.probe(&[
        "rev-parse",
        "--path-format=absolute",
        "--git-path",
        "info/exclude",
    ])?
    else {
        return Ok(None);
    };
    let path = PathBuf::from(std::ffi::OsStr::from_bytes(
        path.strip_suffix(b"\n").unwrap_or(&path),
    ));
    Ok(path.is_absolute().then_some(path))
}

fn excluded(audit: &mut Audit, repo: &str, pattern: &str, exclusions: Option<&Path>) -> bool {
    if audit.stopped() {
        return false;
    }
    let Some(file) = exclusions else {
        audit.notice(
            Some(repo),
            Status::Problem,
            format!("{pattern}: cannot find the Git exclusions"),
        );
        return false;
    };
    let update = || -> std::io::Result<bool> {
        // Snapshot rejects symlinks before publication and preserves the existing mode.
        let original = storage::Snapshot::read(file)?;
        let bytes = original.bytes().unwrap_or_default();
        if bytes
            .split(|&byte| byte == b'\n')
            .any(|line| line == pattern.as_bytes())
        {
            return Ok(false);
        }
        if audit.mode == Mode::Apply {
            if audit.stopped() {
                return Ok(false);
            }
            let mut contents = bytes.to_vec();
            if !contents.is_empty() && !contents.ends_with(b"\n") {
                contents.push(b'\n');
            }
            contents.extend_from_slice(pattern.as_bytes());
            contents.push(b'\n');
            original.publish(&contents)?;
        }
        Ok(true)
    };
    match update() {
        Ok(false) => true,
        Ok(true) => {
            let (status, message) = match audit.mode {
                Mode::Check => (
                    Status::Problem,
                    format!("{pattern} is not in .git/info/exclude"),
                ),
                Mode::Dry => (Status::Planned, format!("{pattern} → .git/info/exclude")),
                Mode::Apply => (Status::Done, format!("{pattern} → .git/info/exclude")),
            };
            if audit.mode == Mode::Check {
                audit.sync_solves(Some(repo), message);
            } else {
                audit.notice(Some(repo), status, message);
            }
            true
        }
        Err(_) => {
            audit.notice(
                Some(repo),
                Status::Problem,
                format!("{pattern}: cannot update the Git exclusions"),
            );
            false
        }
    }
}

const TEAM_IMPORT: &[u8] = b"@AGENTS.md\n";

pub(crate) fn managed_note_import(contents: &[u8], note: &Path) -> Option<bool> {
    let contents = trim_newlines(contents);
    let without_team = contents.strip_prefix(TEAM_IMPORT);
    let import = without_team.unwrap_or(contents);
    (import.strip_prefix(b"@") == Some(note.as_os_str().as_bytes()))
        .then_some(without_team.is_some())
}

pub(crate) fn detached_note(note: &Path, keep_team_import: bool) -> std::io::Result<Vec<u8>> {
    let text = fs::read(note)?;
    if keep_team_import {
        let mut copy = TEAM_IMPORT.to_vec();
        copy.push(b'\n');
        copy.extend_from_slice(&text);
        Ok(copy)
    } else {
        Ok(text)
    }
}

fn repo_note(
    audit: &mut Audit,
    git: &Repository<'_>,
    name: &str,
    note: &Path,
    link: &Path,
    exclusions: Option<&Path>,
) -> Result<()> {
    const FILE: &str = "CLAUDE.local.md";
    if untracked(git, FILE)? != Some(true) {
        audit.notice(
            Some(name),
            Status::Problem,
            "CLAUDE.local.md: team file or Git index unreadable, personal note skipped",
        );
        return Ok(());
    }
    let Ok(original) = storage::Snapshot::read(link) else {
        audit.notice(
            Some(name),
            Status::Problem,
            "CLAUDE.local.md: invalid note destination",
        );
        return Ok(());
    };
    let keep_team_import =
        link.with_file_name("AGENTS.md").is_file() && !link.with_file_name("CLAUDE.md").exists();
    let mut expected = if keep_team_import {
        TEAM_IMPORT.to_vec()
    } else {
        Vec::new()
    };
    expected.push(b'@');
    expected.extend_from_slice(note.as_os_str().as_bytes());
    let mut old_import = None;
    if let Some(contents) = original.bytes() {
        if trim_newlines(contents) == expected {
            audit.notice(Some(name), Status::Fine, "CLAUDE.local.md → @import ok");
            excluded(audit, name, FILE, exclusions);
            return Ok(());
        }
        old_import = managed_note_import(contents, note);
        if old_import.is_none()
            && [false, true].into_iter().all(|had_team_import| {
                detached_note(note, had_team_import)
                    .as_deref()
                    .ok()
                    .map(trim_newlines)
                    != Some(trim_newlines(contents))
            })
        {
            audit.notice(Some(name), Status::Problem, format!("CLAUDE.local.md has its own content: not overwriting it (move it to repo-notes/{name}.md)"));
            return Ok(());
        }
    }
    match audit.mode {
        Mode::Check if original.bytes().is_some() => {
            let message = if old_import.is_some() {
                "CLAUDE.local.md: @import out of date (eng sync updates it)"
            } else {
                "CLAUDE.local.md: copy of the note in place of the @import (eng sync replaces it)"
            };
            audit.sync_solves(Some(name), message);
            excluded(audit, name, FILE, exclusions);
        }
        Mode::Check => audit.sync_solves(
            Some(name),
            "CLAUDE.local.md missing: Claude does not load the personal note",
        ),
        Mode::Dry => audit.notice(
            Some(name),
            Status::Planned,
            "CLAUDE.local.md → @import of the personal note",
        ),
        Mode::Apply => {
            if !excluded(audit, name, FILE, exclusions) {
                return Ok(());
            }
            expected.push(b'\n');
            if untracked(git, FILE)? == Some(true)
                && !audit.stopped()
                && original.publish(&expected).is_ok()
            {
                audit.notice(
                    Some(name),
                    Status::Done,
                    format!("CLAUDE.local.md updated → @{}", config::short(note)),
                );
            } else {
                audit.notice(
                    Some(name),
                    Status::Problem,
                    "CLAUDE.local.md: note write failed",
                );
            }
        }
    }
    Ok(())
}

fn include(
    audit: &mut Audit,
    name: &str,
    repo: &Path,
    git: &Repository<'_>,
    candidates: &[String],
    exclusions: Option<&Path>,
) -> Result<()> {
    match untracked(git, WORKTREE)? {
        Some(true) => {}
        Some(false) => {
            audit.notice(
                Some(name),
                Status::Fine,
                ".worktreeinclude: versioned by the team, left untouched",
            );
            return Ok(());
        }
        None => {
            audit.notice(Some(name), Status::Problem, ".worktreeinclude: cannot verify the Git index and current commit, leaving the path untouched");
            return Ok(());
        }
    }
    let file = repo.join(WORKTREE);
    let original = storage::Snapshot::read(&file).ok();
    let old = original.as_ref().and_then(storage::Snapshot::bytes);
    if file.symlink_metadata().is_ok() {
        let header = old.and_then(|bytes| {
            bytes
                .iter()
                .position(|&b| b == b'\n')
                .map(|index| bytes.split_at(index))
        });
        let ours = header.is_some_and(|(header, _)| {
            header.starts_with(WORKTREE_HEADER.as_bytes())
                && header.get(WORKTREE_HEADER.len()) == Some(&b' ')
        });
        if !ours {
            audit.notice(
                Some(name),
                Status::Fine,
                ".worktreeinclude: has its own content, left untouched",
            );
            return Ok(());
        }
        let valid = if let Some((header, contents)) = header {
            let expected = header.rsplit(|&b| b == b' ').next().unwrap_or_default();
            storage::hash(&contents[1..])?.as_bytes() == expected
        } else {
            false
        };
        if !valid {
            audit.notice(Some(name), Status::Problem, ".worktreeinclude edited by hand, left untouched (delete it and run eng sync to list the personal files again)");
            return Ok(());
        }
    }
    let mut entries = Vec::new();
    for candidate in candidates {
        let file = repo.join(candidate);
        if (audit.mode == Mode::Apply && file.symlink_metadata().is_err())
            || untracked(git, candidate)? != Some(true)
        {
            continue;
        }
        if candidate.starts_with(['#', '!'])
            || candidate.ends_with(' ')
            || candidate.contains(['[', ']', '*', '?', '\\'])
        {
            audit.notice(Some(name), Status::Warning, format!("{candidate}: not listed in .worktreeinclude, its name holds characters that Git patterns treat as syntax"));
        } else {
            entries.push(candidate.as_str());
        }
    }
    if entries.is_empty() {
        if old.is_some() {
            match audit.mode {
                Mode::Check => audit.sync_solves(
                    Some(name),
                    ".worktreeinclude lists files no longer linked (eng sync removes it)",
                ),
                Mode::Dry => audit.notice(
                    Some(name),
                    Status::Planned,
                    ".worktreeinclude: no personal files → would remove it",
                ),
                Mode::Apply => {
                    let removed = untracked(git, WORKTREE)? == Some(true)
                        && !audit.stopped()
                        && original.is_some_and(|snapshot| snapshot.remove().is_ok());
                    if removed {
                        audit.notice(
                            Some(name),
                            Status::Done,
                            ".worktreeinclude removed: no personal files",
                        );
                    } else {
                        audit.notice(
                            Some(name),
                            Status::Problem,
                            ".worktreeinclude: removal failed",
                        );
                    }
                }
            }
        }
        return Ok(());
    }
    let contents = format!("{}\n", entries.join("\n"));
    let digest = storage::hash(contents.as_bytes())?;
    let expected = format!("{WORKTREE_HEADER} {digest}\n{contents}");
    if !excluded(audit, name, "/.worktreeinclude", exclusions) {
        return Ok(());
    }
    if old.is_some_and(|bytes| trim_newlines(bytes) == trim_newlines(expected.as_bytes())) {
        audit.notice(
            Some(name),
            Status::Fine,
            ".worktreeinclude → personal files for new worktrees",
        );
    } else if audit.mode == Mode::Apply {
        let written = untracked(git, WORKTREE)? == Some(true)
            && !audit.stopped()
            && original.is_some_and(|snapshot| snapshot.publish(expected.as_bytes()).is_ok());
        if written {
            audit.notice(
                Some(name),
                Status::Done,
                ".worktreeinclude → personal files for new worktrees",
            );
        } else {
            audit.notice(
                Some(name),
                Status::Problem,
                ".worktreeinclude: write failed",
            );
        }
    } else if audit.mode == Mode::Dry {
        audit.notice(
            Some(name),
            Status::Planned,
            ".worktreeinclude → personal files for new worktrees",
        );
    } else if old.is_some() {
        audit.sync_solves(
            Some(name),
            ".worktreeinclude is out of date (eng sync rewrites it)",
        );
    } else {
        audit.sync_solves(
            Some(name),
            ".worktreeinclude missing: new worktrees miss the personal files (eng sync writes it)",
        );
    }
    Ok(())
}

pub(crate) fn trim_newlines(bytes: &[u8]) -> &[u8] {
    let length = bytes
        .iter()
        .rposition(|&byte| byte != b'\n')
        .map_or(0, |index| index + 1);
    &bytes[..length]
}

pub(crate) fn valid_skill(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().enumerate().all(|(i, byte)| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || (i > 0 && byte == b'-')
        })
}

fn retire_missing_skills(
    audit: &mut Audit,
    git: &Repository<'_>,
    repo: &Path,
    name: &str,
    source: &Path,
    root: &str,
    patterns: &str,
) -> Result<()> {
    let parent = repo.join(root);
    let prefix = format!("/{root}/skills/");
    for skill in patterns
        .lines()
        .filter_map(|line| line.strip_prefix(&prefix))
        .filter(|skill| valid_skill(skill))
    {
        let target = source.join(skill);
        let component = format!("{root}/skills/{skill}");
        let link = repo.join(&component);
        let stale = || {
            !parent.is_symlink()
                && !parent.join("skills").is_symlink()
                && fs::read_link(&link).is_ok_and(|path| path == target)
                && target
                    .symlink_metadata()
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        };
        if !stale() || audit.stopped() {
            continue;
        }
        let (status, action) = if untracked(git, &component)? != Some(true) {
            (
                Status::Problem,
                "cannot verify a private skill link, leaving it untouched",
            )
        } else {
            match audit.mode {
                Mode::Check => {
                    audit.sync_solves(
                        Some(name),
                        format!("{component}: skill removed from archive, run eng sync"),
                    );
                    continue;
                }
                Mode::Dry => (Status::Planned, "would remove broken skill link"),
                Mode::Apply if !audit.stopped() && stale() && fs::remove_file(&link).is_ok() => {
                    (Status::Done, "removed broken skill link")
                }
                Mode::Apply => (Status::Problem, "could not remove broken skill link"),
            }
        };
        audit.notice(Some(name), status, format!("{component}: {action}"));
    }
    Ok(())
}

pub(crate) fn inspect(
    audit: &mut Audit,
    archive: &Path,
    notes: &Path,
    name: &str,
    repo: &Path,
    agents: &AgentProfile,
) -> Result<()> {
    if audit.stopped() {
        return Ok(());
    }
    if !repo.join(".git").exists() {
        if audit.mode != Mode::Check {
            return Ok(());
        }
        let message = "not cloned · eng sync clones it";
        audit.sync_solves(Some(name), message);
        let mut checkout = Notice::new(Some(name), Status::Error, message);
        checkout.missing_checkout = true;
        audit.repos.push(checkout);
        return Ok(());
    }
    let git = Repository::new(repo);
    report_lock(audit, Some(name), repo);
    let exclusions = exclusions(&git)?;
    let exclusions = exclusions.as_deref();
    let mut include_candidates = Vec::new();
    let note = notes.join("repo-notes").join(format!("{name}.md"));
    if agent(agents, "claude") && note.is_file() {
        const FILE: &str = "CLAUDE.local.md";
        include_candidates.push(FILE.into());
        repo_note(audit, &git, name, &note, &repo.join(FILE), exclusions)?;
    }
    let mut links = Vec::new();
    if agent(agents, "copilot") || (agents.selected.is_some() && agent(agents, "codex")) {
        for (target, component, label) in [
            (note, ".engramma-notes.md", "personal note for agents"),
            (
                notes.join("AGENTS.md"),
                ".engramma-workspace.md",
                "workspace rules",
            ),
        ] {
            if target.is_file() {
                links.push((target, component.to_owned(), label.to_owned()));
            }
        }
    }
    let personal = notes.join("repo-files").join(name);
    let source = notes.join("skills").join(name);
    let roots: Vec<_> = crate::project_destinations::skill_roots(agents, &personal).collect();
    let patterns = exclusions
        .and_then(|path| storage::Snapshot::read(path).ok())
        .and_then(|snapshot| {
            snapshot
                .bytes()
                .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        })
        .unwrap_or_default();
    if agents.selected.as_deref() != Some("none") {
        for root in &roots {
            retire_missing_skills(audit, &git, repo, name, &source, root, &patterns)?;
        }
        for target in files(&source) {
            let Some(skill) = target.file_name().and_then(|file| file.to_str()) else {
                continue;
            };
            if skill.starts_with('.') || target.is_symlink() || !target.join("SKILL.md").is_file() {
                continue;
            }
            if !valid_skill(skill) {
                audit.notice(
                    Some(name),
                    Status::Problem,
                    format!("Invalid skill name: {skill}"),
                );
                continue;
            }
            if agent(agents, "claude") && !roots.contains(&".claude") {
                audit.notice(
                    Some(name),
                    Status::Info,
                    format!(
                        "{skill}: repo-files manages .claude, skipping the native Claude skill link"
                    ),
                );
            }
            for root in &roots {
                links.push((
                    target.clone(),
                    format!("{root}/skills/{skill}"),
                    skill.to_owned(),
                ));
            }
        }
    }
    for target in files(&personal) {
        let Some(component) = target.file_name().and_then(|file| file.to_str()) else {
            continue;
        };
        if !component.starts_with("..") && target.exists() && enabled_file(agents, component) {
            links.push((target.clone(), component.to_owned(), component.to_owned()));
        }
    }
    for (target, component, label) in links {
        if audit.stopped() {
            return Ok(());
        }
        let skill_root = roots
            .iter()
            .copied()
            .find(|root| component.starts_with(&format!("{root}/skills/")));
        let skill = skill_root.is_some();
        let shared = matches!(
            component.as_str(),
            ".engramma-notes.md" | ".engramma-workspace.md"
        );
        let link = repo.join(&component);

        if skill_root.is_some_and(|root| {
            repo.join(root).is_symlink() || repo.join(root).join("skills").is_symlink()
        }) {
            audit.notice(
                Some(name),
                Status::Problem,
                format!("Skill directory linked elsewhere: {component}"),
            );
        } else if untracked(&git, &component)? != Some(true) {
            let message = if shared {
                format!(
                    "{component} is already tracked in the repo, leaving the team's file untouched"
                )
            } else if skill {
                format!("Skill already present in the project: {component}")
            } else {
                format!("{component}: tracked in the repo, not linking it")
            };
            audit.notice(Some(name), Status::Problem, message);
        } else if skill
            && link.exists()
            && !link.is_symlink()
            && !(patterns
                .lines()
                .any(|line| line.strip_prefix('/') == Some(&component))
                && crate::link_install::identical_directory(&link, &target))
        {
            audit.notice(
                Some(name),
                Status::Problem,
                format!("Skill already present in the project: {component}"),
            );
        } else if skill && fs::read_link(&link).is_ok_and(|current| current != target) {
            audit.notice(
                Some(name),
                Status::Problem,
                format!("Skill linked elsewhere: {component}"),
            );
        } else if shared
            && link.exists()
            && !link.is_symlink()
            && !links::same_bytes(&link, &target)
        {
            audit.notice(
                Some(name),
                Status::Problem,
                format!("{component} already exists and differs, leaving the local copy untouched"),
            );
        } else if shared && fs::read_link(&link).is_ok_and(|current| current != target) {
            audit.notice(
                Some(name),
                Status::Problem,
                format!("{component} is linked elsewhere, leaving the link untouched"),
            );
        } else if excluded(audit, name, &format!("/{component}"), exclusions) {
            audit.link(archive, &target, &link, Some(name), &label, false);
            if !skill
                || audit.mode != Mode::Apply
                || fs::read_link(&link).is_ok_and(|path| path == target)
            {
                include_candidates.push(component);
            }
        }
    }
    let exclude_manifest = storage::read_optional(&notes.join("excludes.txt"))?;
    for line in manifest(&exclude_manifest) {
        if let Some((owner, pattern)) = line.split_once(char::is_whitespace)
            && owner == name
        {
            excluded(audit, name, pattern.trim_start(), exclusions);
        }
    }
    if audit.stopped() {
        return Ok(());
    }
    include(audit, name, repo, &git, &include_candidates, exclusions)?;
    workspace_environment::compose(audit, notes, name, repo)?;
    if audit.mode != Mode::Check {
        return Ok(());
    }
    let branch = git
        .probe(&["branch", "--show-current"])?
        .unwrap_or_default();
    let branch = String::from_utf8_lossy(&branch);
    let branch = branch.trim_end();
    let branch = if branch.is_empty() {
        "detached HEAD"
    } else {
        branch
    };
    let details = repo_details(&git)?;
    let (state, label) = if details.is_empty() {
        let problem = audit.items.iter().any(|item| {
            item.repo.as_deref() == Some(name)
                && matches!(item.status, Status::Problem | Status::Warning)
        });
        (
            if problem {
                Status::Warning
            } else {
                Status::Fine
            },
            branch.to_owned(),
        )
    } else {
        let path = crate::style::shell_path(repo);
        for item in details {
            audit.notice(Some(name), Status::Local, item.message);
            audit.suggest_command(format!("git -C {path} {}", item.git_command));
        }
        (
            Status::Warning,
            format!("{branch} · work only on this computer"),
        )
    };
    audit.repos.push(Notice::new(Some(name), state, label));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_only_the_index_before_the_first_commit_and_rejects_broken_head() {
        let checkout = tempfile::tempdir().unwrap();
        let git = Repository::new(checkout.path());
        assert!(
            git.command(&["init", "-q", "--initial-branch=main"])
                .status()
                .unwrap()
                .success()
        );
        let path = "CLAUDE.local.md";
        assert_eq!(untracked(&git, path).unwrap(), Some(true));
        fs::write(checkout.path().join(path), "Team instructions").unwrap();
        assert!(
            git.command(&["add", "--", path])
                .status()
                .unwrap()
                .success()
        );
        assert_eq!(untracked(&git, path).unwrap(), Some(false));
        fs::write(checkout.path().join(".git/refs/heads/main"), "broken\n").unwrap();
        assert_eq!(untracked(&git, path).unwrap(), None);
    }
}
