//! Adds workspaces and repositories with the operations of `eng new` and `eng add`.
use crate::{
    Result, archive,
    config::{Config, Workspace, short, workspace_paths},
    picker::{self, Line, Pane, Question, board::fact, plan},
    style::Style,
    workspace_edit::{NewRepository, NewWorkspace},
};
use std::path::Path;

/// The new row of the tree and what to do next.
type Added = ((String, Option<String>), Line);

fn added(what: &str, next: &str, style: &Style) -> Line {
    (
        Style::ok,
        format!("{} {what} added. Next step: {next}", style.ok_icon()),
    )
}

/// Says why nothing was written. The questions keep their answers.
fn refused(title: &str, reason: &str, style: &Style) -> Result<()> {
    let reason = format!("{} {reason}", style.error_icon());
    plan::acknowledge(title, vec![(Style::error, reason)], style)
}

/// Esc goes back one question. Returns None when the first one is left.
pub(super) fn create(archive: &Path, config: &Config, style: &Style) -> Result<Option<Added>> {
    const TITLE: &str = "New workspace";
    let root = short(&config.workspaces_root());
    let (mut name, mut location) = (String::new(), String::new());
    loop {
        let question = Question {
            title: TITLE,
            prompt: "Name of the workspace",
            hint: "Lowercase letters, digits, - . _",
        };
        let Some(answer) = picker::ask(&question, &name, style, |name| {
            NewWorkspace::prepare(archive, name, "", config).map(|_| ())
        })?
        else {
            return Ok(None);
        };
        name = answer;
        let default = short(&NewWorkspace::prepare(archive, &name, "", config)?.directory);
        let question = Question {
            title: TITLE,
            prompt: &format!("Directory of the code, relative to {root}"),
            hint: &format!("Optional. Enter keeps {default}"),
        };
        while let Some(answer) = picker::ask(&question, &location, style, |location| {
            NewWorkspace::prepare(archive, &name, location, config).map(|_| ())
        })? {
            location = answer;
            let workspace = NewWorkspace::prepare(archive, &name, &location, config)?;
            let effects = [Pane {
                title: name.clone(),
                lines: vec![
                    fact("Archive", (Style::file, short(&workspace.notes))),
                    fact("Code", (Style::file, short(&workspace.directory))),
                    (
                        Style::text,
                        "Creates the archive folder. Sync creates the code directory.".into(),
                    ),
                    (Style::dim, "Not saved or sent yet.".into()),
                ],
            }];
            if plan::confirm(TITLE, &effects, "Create workspace", style)? {
                let created = archive::lock(archive).and_then(|_guard| {
                    NewWorkspace::prepare(archive, &name, &location, config)?.create()
                });
                if let Err(error) = created {
                    refused(TITLE, &error.message, style)?;
                    continue;
                }
                return Ok(Some((
                    (name, None),
                    added("Workspace", "Add repository (+)", style),
                )));
            }
        }
    }
}

/// Esc goes back one question. Returns None when the first one is left.
pub(super) fn add_repository(
    archive: &Path,
    workspace: &str,
    config: &Config,
    style: &Style,
) -> Result<Option<Added>> {
    const TITLE: &str = "Add repository";
    let _scope = picker::scope(TITLE, Some(workspace), None);
    let directory = Workspace::directory(
        &archive.join("workspaces").join(workspace),
        workspace,
        config,
        &workspace_paths()?,
    )?;
    let (mut url, mut branch) = (String::new(), String::new());
    loop {
        let question = Question {
            title: TITLE,
            prompt: "Git address of the repository",
            hint: "Such as git@github.com:example/catalog-api.git",
        };
        let Some(answer) = picker::ask(&question, &url, style, |url| {
            NewRepository::prepare(archive, workspace, url, "").map(|_| ())
        })?
        else {
            return Ok(None);
        };
        url = answer;
        let question = Question {
            title: TITLE,
            prompt: "Main branch",
            hint: "Optional. Enter uses develop if it exists, otherwise main",
        };
        while let Some(answer) = picker::ask(&question, &branch, style, |branch| {
            NewRepository::prepare(archive, workspace, &url, branch).map(|_| ())
        })? {
            branch = answer;
            let repository = NewRepository::prepare(archive, workspace, &url, &branch)?;
            let shown = if branch.is_empty() {
                "develop if it exists, otherwise main"
            } else {
                &branch
            };
            let effects = [Pane {
                title: format!("{workspace} / {}", repository.folder),
                lines: vec![
                    fact("Address", (Style::text, url.clone())),
                    fact("Branch", (Style::text, shown.into())),
                    fact("List", (Style::file, short(&repository.file))),
                    fact(
                        "Code",
                        (Style::file, short(&directory.join(&repository.folder))),
                    ),
                    (
                        Style::text,
                        "Adds it to the list. Sync clones the code.".into(),
                    ),
                    (Style::dim, "Not saved or sent yet.".into()),
                ],
            }];
            if plan::confirm(TITLE, &effects, "Add repository", style)? {
                let added_repository = archive::lock(archive).and_then(|_guard| {
                    NewRepository::prepare(archive, workspace, &url, &branch)?.add()
                });
                let (folder, _) = match added_repository {
                    Ok(added) => added,
                    Err(error) => {
                        refused(TITLE, &error.message, style)?;
                        continue;
                    }
                };
                return Ok(Some((
                    (workspace.to_owned(), Some(folder)),
                    added("Repository", "Sync (s)", style),
                )));
            }
        }
    }
}
