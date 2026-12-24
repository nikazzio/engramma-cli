use crate::{
    Error, Result, archive,
    config::{self, Config, Workspace},
    picker::{ScopeMenu, SelectionState},
    style::Style,
};
use std::{fs, path::Path};

type Target = (String, Option<String>);

#[derive(Default)]
struct Position {
    workspace: SelectionState,
    target: SelectionState,
}

pub(crate) fn select(
    archive: &Path,
    config: &Config,
    style: &Style,
    workspace: Option<&str>,
    title: &'static str,
) -> Result<Option<Target>> {
    choose(
        archive,
        config,
        style,
        workspace,
        title,
        &mut Position::default(),
    )
}

// Closing a visit returns to the selected target. Back from there
// returns to the same filtered workspace list.
pub(crate) fn navigate(
    archive: &Path,
    config: &Config,
    style: &Style,
    title: &'static str,
    mut visit: impl FnMut(&Target) -> Result<()>,
) -> Result<()> {
    let mut workspace = None;
    let mut position = Position::default();
    loop {
        match choose(
            archive,
            config,
            style,
            workspace.as_deref(),
            title,
            &mut position,
        )? {
            Some(target) => {
                visit(&target)?;
                workspace = Some(target.0);
            }
            None if workspace.is_some() => workspace = None,
            None => return Ok(()),
        }
    }
}

fn choose(
    archive: &Path,
    config: &Config,
    style: &Style,
    workspace: Option<&str>,
    title: &'static str,
    position: &mut Position,
) -> Result<Option<Target>> {
    let names = archive::workspaces(archive)?;
    if names.is_empty() {
        return Err(Error::fail(
            "No workspaces are registered. Use eng new to add one.",
        ));
    }
    if let Some(name) = workspace
        && !names.iter().any(|candidate| candidate == name)
    {
        return Err(Error::fail(format!("Unknown workspace: '{name}'")));
    }
    let paths = config::workspace_paths()?;
    let mut menu = ScopeMenu::open()?;
    loop {
        let name = match workspace {
            Some(name) => name,
            None => {
                let labels = names
                    .iter()
                    .map(|name| {
                        let manifest = archive.join("workspaces").join(name);
                        let Ok(work) = Workspace::read(&manifest, name, config, &paths) else {
                            return format!("{name} · Needs attention");
                        };
                        let total = work.repos.len();
                        if work.directory.is_dir() {
                            let cloned = work
                                .repos
                                .iter()
                                .filter(|repo| repo.checkout_present(&work.directory))
                                .count();
                            format!("{name} · On this computer · {cloned}/{total} cloned")
                        } else {
                            format!("{name} · Not on this computer · {total} registered")
                        }
                    })
                    .collect::<Vec<_>>();
                let Some(index) =
                    menu.select_with_state(title, &labels, &mut position.workspace, style)?
                else {
                    return Ok(None);
                };
                position.target = SelectionState::default();
                &names[index]
            }
        };
        let work = Workspace::read(&archive.join("workspaces").join(name), name, config, &paths)?;
        let scope = if work.directory.is_dir() {
            "On this computer"
        } else {
            "Not on this computer"
        };
        let labels = std::iter::once(format!("Entire workspace · {name} · {scope}"))
            .chain(work.repos.iter().map(|repo| {
                let status = repo_status(&work, repo).label();
                format!("Repository · {} · {status}", repo.folder)
            }))
            .collect::<Vec<_>>();
        let heading = format!("{title} › {name}");
        if let Some(index) =
            menu.select_with_state(&heading, &labels, &mut position.target, style)?
        {
            let repo = index
                .checked_sub(1)
                .map(|index| work.repos[index].folder.clone());
            return Ok(Some((name.to_owned(), repo)));
        }
        if workspace.is_some() {
            return Ok(None);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckoutState {
    Cloned,
    Missing,
    Attention,
}

impl CheckoutState {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Cloned => "Cloned",
            Self::Missing => "Not cloned",
            Self::Attention => "Needs attention",
        }
    }
}

pub(crate) fn repo_status(work: &Workspace, repo: &config::ProjectRepository) -> CheckoutState {
    let path = work.directory.join(&repo.folder);
    if repo.checkout_present(&work.directory) {
        CheckoutState::Cloned
    } else if path
        .symlink_metadata()
        .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
        || (!path.is_symlink()
            && fs::read_dir(&path).is_ok_and(|mut entries| entries.next().is_none()))
    {
        CheckoutState::Missing
    } else {
        CheckoutState::Attention
    }
}
