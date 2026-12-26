//! Changes to `workspace.toml`. The comments and the order of the user stay.
use super::{Repository, Workspace, workspace_file};
use crate::{Error, Result};
use toml_edit::{DocumentMut, InlineTable, Item, Table, value};

/// The file of a workspace without repositories.
pub(crate) fn new_workspace(location: Option<&str>) -> String {
    let location = location.map_or_else(
        || "# location = \"clients/studio\"".to_owned(),
        |location| format!("location = {}", value(location)),
    );
    format!(
        "# Folder of the code, under the workspaces root. By default the workspace name.
{location}

# Repositories to clone: folder = \"Git address\"
# With more details: folder = {{ url = \"Git address\", branch = \"main\", exclude = [\"*.log\"] }}
[repos]
"
    )
}

/// The text of the file with one more repository. The result is always valid.
pub(crate) fn add_repository(
    text: &str,
    workspace: &str,
    repository: &Repository,
) -> Result<String> {
    let name = workspace_file(workspace);
    // Its errors tell the line.
    Workspace::parse(text, &name)?;
    let invalid = || Error::fail(format!("{name}: cannot add a repository"));
    let mut document = text.parse::<DocumentMut>().map_err(|_| invalid())?;
    let entry = match &repository.branch {
        None => value(&repository.url),
        Some(branch) => {
            let mut entry = InlineTable::new();
            entry.insert("url", repository.url.as_str().into());
            entry.insert("branch", branch.as_str().into());
            value(entry)
        }
    };
    document
        .entry("repos")
        .or_insert(Item::Table(Table::new()))
        .as_table_like_mut()
        .ok_or_else(invalid)?
        .insert(&repository.folder, entry);
    let updated = document.to_string();
    Workspace::parse(&updated, &name)?;
    Ok(updated)
}
