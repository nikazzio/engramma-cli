use crate::{
    Error, Result, archive,
    config::{self, Config, Workspace},
    picker::{ScopeMenu, SelectionState},
    style::Style,
};
use std::{fs, path::Path};

pub(crate) enum Selection {
    Target(String, Option<String>),
    Archive(String),
}

#[derive(Default)]
pub(crate) struct WorkspaceSelectionState {
    workspace: SelectionState,
    target: SelectionState,
}

pub(crate) fn select(
    archive: &Path,
    config: &Config,
    style: &Style,
    workspace: Option<&str>,
    title: &'static str,
) -> Result<Option<(String, Option<String>)>> {
    Ok(
        match choose(
            archive,
            config,
            style,
            workspace,
            title,
            false,
            &mut WorkspaceSelectionState::default(),
        )? {
            Some(Selection::Target(workspace, repo)) => Some((workspace, repo)),
            _ => None,
        },
    )
}

// A closed report returns to the selected repository. Back from there
// returns to the same filtered workspace list.
pub(crate) fn navigate(
    archive: &Path,
    config: &Config,
    style: &Style,
    title: &'static str,
    archive_review: bool,
    mut visit: impl FnMut(&Selection) -> Result<()>,
) -> Result<()> {
    let mut workspace = None;
    let mut state = WorkspaceSelectionState::default();
    loop {
        match choose(
            archive,
            config,
            style,
            workspace.as_deref(),
            title,
            archive_review,
            &mut state,
        )? {
            Some(selection) => {
                visit(&selection)?;
                let (Selection::Target(name, _) | Selection::Archive(name)) = selection;
                workspace = Some(name);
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
    archive_review: bool,
    state: &mut WorkspaceSelectionState,
) -> Result<Option<Selection>> {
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
                    menu.select_with_state(title, &labels, &mut state.workspace, style)?
                else {
                    return Ok(None);
                };
                state.target = SelectionState::default();
                &names[index]
            }
        };
        let work = Workspace::read(&archive.join("workspaces").join(name), name, config, &paths)?;
        let scope = if work.directory.is_dir() {
            "On this computer"
        } else {
            "Not on this computer"
        };
        let mut labels = std::iter::once(format!("Entire workspace · {name} · {scope}"))
            .chain(work.repos.iter().map(|repo| {
                let path = work.directory.join(&repo.folder);
                let status = if repo.checkout_present(&work.directory) {
                    "Cloned"
                } else if path
                    .symlink_metadata()
                    .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
                    || (!path.is_symlink()
                        && fs::read_dir(&path).is_ok_and(|mut entries| entries.next().is_none()))
                {
                    "Not cloned"
                } else {
                    "Needs attention"
                };
                format!("Repository · {} · {status}", repo.folder)
            }))
            .collect::<Vec<_>>();
        let review_index = labels.len();
        if archive_review {
            labels.push("Review archive changes".into());
        }
        let heading = format!("{title} › {name}");
        if let Some(index) = menu.select_with_state(&heading, &labels, &mut state.target, style)? {
            if archive_review && index == review_index {
                return Ok(Some(Selection::Archive(name.to_owned())));
            }
            let repo = index
                .checked_sub(1)
                .map(|index| work.repos[index].folder.clone());
            return Ok(Some(Selection::Target(name.to_owned(), repo)));
        }
        if workspace.is_some() {
            return Ok(None);
        }
    }
}
