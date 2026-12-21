use crate::{
    Error, Result, archive,
    config::{self, Config, Workspace},
    picker::ScopeMenu,
    style::Style,
};
use std::path::Path;

pub(crate) fn select(
    archive: &Path,
    config: &Config,
    style: &Style,
    workspace: Option<&str>,
    title: &'static str,
) -> Result<Option<(String, Option<String>)>> {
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
                let Some(index) = menu.select(title, &names, style)? else {
                    return Ok(None);
                };
                &names[index]
            }
        };
        let work = Workspace::read(&archive.join("workspaces").join(name), name, config, &paths)?;
        let labels = std::iter::once(format!("Entire workspace · {name}"))
            .chain(
                work.repos
                    .iter()
                    .map(|repo| format!("Repository · {}", repo.folder)),
            )
            .collect::<Vec<_>>();
        let heading = format!("{title} › {name}");
        if let Some(index) = menu.select(&heading, &labels, style)? {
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
