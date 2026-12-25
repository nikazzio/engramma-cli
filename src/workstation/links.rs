use crate::{
    Result, config,
    global_settings::Homes,
    installation,
    profile::ComputerProfile,
    project_destinations, storage,
    style::shell_path,
    workspace_checks::{Audit, Mode, Status},
};
use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path},
};

fn recorded_link(
    audit: &mut Audit,
    archive: &Path,
    profile: &ComputerProfile,
    source: &Path,
    destination: &Path,
    label: &str,
) {
    let fresh = destination
        .symlink_metadata()
        .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound);
    audit.link(archive, source, destination, None, label, false);
    if fresh
        && audit.mode == Mode::Apply
        && fs::read_link(destination).is_ok_and(|path| path == source)
        && installation::record(destination, archive, &profile.archive_key, None).is_err()
    {
        audit.notice(
            None,
            Status::Warning,
            format!(
                "cannot record {} for the uninstall",
                config::short(destination)
            ),
        );
    }
}

pub(super) fn command_links(
    audit: &mut Audit,
    archive: &Path,
    profile: Option<&ComputerProfile>,
) -> Result<()> {
    let executable = std::env::current_exe()?;
    let bin = config::home().join(".local/bin");
    let mut elsewhere = Vec::new();
    for name in ["engramma", "eng"] {
        let link = bin.join(name);
        let label = format!("{name} command");
        if let Ok(old) = fs::read_link(&link)
            && old != executable
        {
            if link.exists() {
                elsewhere.push((link, old, executable.clone()));
            } else {
                let previous = config::short(&old);
                match audit.mode {
                    Mode::Check => audit.notice(
                        None,
                        Status::Problem,
                        format!("{label}: points to {previous}, which no longer exists"),
                    ),
                    Mode::Dry => audit.notice(
                        None,
                        Status::Planned,
                        format!(
                            "{label}: {previous} no longer exists, would point to {}",
                            config::short(&executable)
                        ),
                    ),
                    Mode::Apply => {
                        if crate::link_install::relink_broken(&executable, &link, &old).is_ok() {
                            audit.notice(
                                None,
                                Status::Done,
                                format!(
                                    "{label}: {previous} no longer exists, now points to {}",
                                    config::short(&executable)
                                ),
                            );
                        } else {
                            audit.notice(
                                None,
                                Status::Problem,
                                format!(
                                    "{label}: cannot point it to {}",
                                    config::short(&executable)
                                ),
                            );
                        }
                    }
                }
            }
        } else {
            audit.link(archive, &executable, &link, None, &label, false);
        }
    }
    let program = executable
        .ancestors()
        .skip(1)
        .find(|path| path.join("completions/eng.bash").is_file());
    if let Some(program) = program {
        let data = config::directory("XDG_DATA_HOME", ".local/share");
        for (source, target) in [
            ("eng.bash", "bash-completion/completions/eng"),
            ("eng.bash", "bash-completion/completions/engramma"),
            ("_eng", "zsh/site-functions/_eng"),
        ] {
            let source = program.join("completions").join(source);
            let destination = data.join(target);
            if let Ok(old) = fs::read_link(&destination)
                && old != source
                && !destination.exists()
            {
                let message = format!(
                    "{target}: points to {}, which no longer exists",
                    config::short(&old)
                );
                match audit.mode {
                    Mode::Check => audit.notice(None, Status::Problem, message),
                    Mode::Dry => audit.notice(
                        None,
                        Status::Planned,
                        format!("{message}; would point to {}", config::short(&source)),
                    ),
                    Mode::Apply => {
                        match crate::link_install::relink_broken(&source, &destination, &old) {
                            Ok(()) => audit.notice(
                                None,
                                Status::Done,
                                format!("{target}: now points to {}", config::short(&source)),
                            ),
                            Err(error) => audit.notice(
                                None,
                                Status::Problem,
                                format!("{target}: cannot replace the broken link ({error})"),
                            ),
                        }
                    }
                }
                continue;
            }
            if let Ok(old) = fs::read_link(&destination)
                && old != source
            {
                elsewhere.push((destination, old, source));
                continue;
            }
            let label = format!(
                "completion {}",
                destination
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            );
            if let Some(profile) = profile {
                recorded_link(audit, archive, profile, &source, &destination, &label);
            } else {
                audit.link(archive, &source, &destination, None, &label, false);
            }
        }
    }
    if let Some((_, first, _)) = elsewhere.first() {
        let place = first.parent().and_then(Path::parent).unwrap_or(first);
        audit.notice(
            None,
            Status::Problem,
            format!(
                "eng and engramma point to another copy of the program: {} (left untouched)",
                config::short(place)
            ),
        );
        audit.suggest_command(
            elsewhere
                .iter()
                .map(|(link, _, target)| {
                    format!("ln -sfn {} {}", shell_path(target), shell_path(link))
                })
                .collect::<Vec<_>>()
                .join(" && "),
        );
    }
    Ok(())
}

pub(super) fn global_links(
    audit: &mut Audit,
    archive: &Path,
    profile: &ComputerProfile,
    interactive: bool,
) -> Result<()> {
    let shared_dir = archive.join("shared");
    let homes = Homes::load();
    let mut skipped = BTreeSet::new();
    for line in storage::read_optional(&shared_dir.join("links.txt"))?.lines() {
        let mut fields = line
            .split('#')
            .next()
            .unwrap_or_default()
            .split_whitespace();
        let (Some(source), Some(target)) = (fields.next(), fields.next()) else {
            continue;
        };
        let Some(target) = homes.expand(target).filter(|path| path.is_absolute()) else {
            audit.notice(None, Status::Problem, format!("{source}: placeholder not allowed in the destination (use the documented paths)"));
            continue;
        };
        let tokens = fields.collect::<Vec<_>>();
        let inactive_integration = tokens
            .iter()
            .filter_map(|word| word.strip_prefix('@'))
            .find(|name| !profile.integration_active(name));
        let disabled = inactive_integration.is_some()
            || (profile.agents.selected.is_some()
                && homes
                    .agent(source, &target)
                    .is_some_and(|agent| !project_destinations::agent(&profile.agents, agent)));
        let source_path = Path::new(source);
        if !source_path
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
        {
            audit.notice(
                None,
                Status::Problem,
                format!("{source}: invalid shared source"),
            );
            continue;
        }
        let file = shared_dir.join(source);
        if disabled {
            skipped.insert(file.clone());
            crate::detach::release_integration(
                audit,
                archive,
                &target,
                &file,
                source,
                inactive_integration,
            )?;
            continue;
        }
        if !file.is_file() {
            audit.notice(
                None,
                Status::Problem,
                format!("{source}: listed in shared/links.txt but missing from shared/"),
            );
        } else if tokens.first() != Some(&"merge") {
            if target.is_file() && !target.is_symlink() && !crate::links::same_bytes(&target, &file)
            {
                crate::global_conflict::report(audit, &target, &file, source, interactive)?;
            } else {
                recorded_link(audit, archive, profile, &file, &target, source);
            }
        } else {
            skipped.insert(file);
        }
    }
    moved_links(audit, archive)?;
    crate::portability::report(
        audit,
        archive,
        &[shared_dir, archive.join("skills")],
        &skipped,
    )?;
    Ok(())
}

/// Drops the link at the previous destination once the new one is in place.
fn moved_links(audit: &mut Audit, archive: &Path) -> Result<()> {
    for crate::removed_links::Moved {
        source,
        link,
        file,
        replaced,
    } in crate::removed_links::moved(archive)?
    {
        let path = config::short(&link);
        match audit.mode {
            Mode::Check => audit.sync_solves(
                None,
                format!("{source}: its destination changed, the old link {path} is still there"),
            ),
            Mode::Dry => audit.notice(
                None,
                Status::Planned,
                format!("{source}: its destination changed, would remove the old link {path}"),
            ),
            // The old link stays in use until the new destination works.
            Mode::Apply if !replaced || audit.stopped() => {}
            Mode::Apply => {
                let current = fs::read_link(&link).is_ok_and(|target| target == file);
                if current && fs::remove_file(&link).is_ok() {
                    audit.notice(
                        None,
                        Status::Done,
                        format!("{source}: old link {path} removed"),
                    );
                } else {
                    audit.notice(
                        None,
                        Status::Problem,
                        format!("{source}: cannot remove the old link {path}"),
                    );
                }
            }
        }
    }
    Ok(())
}
