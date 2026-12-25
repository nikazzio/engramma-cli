use crate::{
    picker::Button,
    workspace_checks::{Audit, AuditScope, Fix, Notice, Status},
};

pub(crate) enum CheckAction {
    Preview {
        workspace: String,
        repo: Option<String>,
    },
    Review(String),
    Retry(crate::log::RecordedRetry),
    /// Workspace and repository whose address does not match the archive.
    Repair(String, String),
    /// Files with two versions, in a workspace or in the shared configuration.
    Conflicts(String),
    /// Shared configuration of this computer.
    Computer,
    /// Command that only the user can run, shown alone to copy it.
    Command(String),
    Again,
}

#[derive(Default)]
pub(crate) struct CheckTargets<'a> {
    pub missing: &'a [&'a str],
    pub include_computer: bool,
    /// Keeps the actions inside a check of one repository.
    pub repo: Option<&'a str>,
    pub actions: Vec<CheckAction>,
}

/// Button indices refer to one action table for the lifetime of a check report.
pub(crate) struct CheckCommands<'a> {
    pub(crate) actions: Vec<CheckAction>,
    pub(crate) again: usize,
    checked: Option<&'a str>,
    include_computer: bool,
    review: usize,
    retry: Option<usize>,
}

impl<'a> CheckCommands<'a> {
    pub(crate) fn new(targets: CheckTargets<'a>) -> Self {
        let CheckTargets {
            mut actions,
            repo: checked,
            include_computer,
            ..
        } = targets;
        actions.push(CheckAction::Again);
        let again = actions.len() - 1;
        let review = actions
            .iter()
            .position(|action| matches!(action, CheckAction::Review(_)))
            .unwrap_or_else(|| {
                // Incoming commits need the archive screen even with nothing to save.
                actions.push(CheckAction::Review(String::new()));
                actions.len() - 1
            });
        let retry = actions
            .iter()
            .position(|action| matches!(action, CheckAction::Retry(_)));

        Self {
            actions,
            again,
            checked,
            include_computer,
            review,
            retry,
        }
    }

    pub(crate) fn buttons(
        &mut self,
        audit: &Audit,
        item: &Notice,
        status: Status,
    ) -> Vec<Button<usize>> {
        let mut buttons = Vec::new();
        // A program belongs to this computer or to one workspace.
        let owner = item.program_of.as_deref().filter(|_| item.fix.is_some());
        let shared = owner.filter(|owner| *owner == crate::programs::SHARED);
        if let Some(name) = owner.filter(|_| shared.is_none()) {
            buttons.push(
                Button::new("s", format!("Sync {name}"), self.actions.len())
                    .suggested("sync solves this"),
            );
            self.actions.push(CheckAction::Preview {
                workspace: name.to_owned(),
                repo: None,
            });
        }
        let by_hand = item
            .by_hand
            .as_ref()
            .or(item.suggestion.as_ref().filter(|_| item.runnable));
        if let Some(command) = by_hand {
            buttons.push(Button::new("y", "Show command to copy", self.actions.len()));
            self.actions.push(CheckAction::Command(command.clone()));
        }
        let computer = audit.scope == AuditScope::Computer || shared.is_some();
        let workspace = audit.scope == AuditScope::Workspace;
        if item.fix == Some(Fix::Conflicts) {
            buttons.push(
                Button::new("v", "Choose version", self.actions.len())
                    .suggested("the same file has two versions"),
            );
            self.actions
                .push(CheckAction::Conflicts(audit.target().to_owned()));
        }
        if computer {
            let button = Button::new("s", "Sync this computer", self.actions.len());
            buttons.push(if item.fix == Some(Fix::Sync) {
                button.suggested("sync solves this")
            } else {
                button
            });
            self.actions.push(CheckAction::Computer);
        }
        if workspace {
            let repo = item.repo.as_deref().or(self.checked);
            let target = repo.map_or_else(
                || audit.name.clone(),
                |repo| format!("{}/{repo}", audit.name),
            );
            if let (Some(Fix::Repair), Some(repo)) = (item.fix, repo) {
                buttons.push(
                    Button::new("o", "Use registered address", self.actions.len())
                        .suggested("then sync can update this repo"),
                );
                self.actions
                    .push(CheckAction::Repair(audit.name.clone(), repo.to_owned()));
            } else {
                let button = Button::new("s", format!("Sync {target}"), self.actions.len());
                buttons.push(if item.fix == Some(Fix::Sync) {
                    button.suggested("sync solves this")
                } else {
                    button
                });
                self.actions.push(CheckAction::Preview {
                    workspace: audit.name.clone(),
                    repo: repo.map(str::to_owned),
                });
            }
        } else if audit.scope == AuditScope::Archive
            && self.include_computer
            && status != Status::Warning
        {
            if let Some(retry) = self.retry {
                buttons.push(Button::new("p", "Send recorded commits", retry));
            }
            buttons.push(Button::new("a", "Review archive", self.review));
            if let Some(first) = buttons.first_mut() {
                first.reason = Some("next step".into());
            }
        }
        buttons.push(Button::new("c", "Check again", self.again));

        buttons
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_checks::Mode;

    #[test]
    fn workspace_actions_ignore_names_used_for_system_sections() {
        for name in ["configuration", "program", "engramma", "archive"] {
            let mut audit = Audit {
                scope: AuditScope::Workspace,
                mode: Mode::Check,
                name: name.into(),
                directory: Default::default(),
                items: Vec::new(),
                repos: Vec::new(),
                memory: Vec::new(),
            };
            audit.conflict(None, "two versions", Vec::new());
            let mut commands = CheckCommands::new(CheckTargets {
                include_computer: true,
                repo: Some("alpha"),
                ..Default::default()
            });
            let buttons = commands.buttons(&audit, &audit.items[0], Status::Problem);
            let action = |index: usize| &commands.actions[buttons[index].action];
            assert_eq!(buttons.len(), 3);
            assert!(matches!(action(0), CheckAction::Conflicts(target) if target == name));
            assert!(
                matches!(action(1), CheckAction::Preview { workspace, repo: Some(repo) } if workspace == name && repo == "alpha")
            );
            assert!(matches!(action(2), CheckAction::Again));
        }
    }

    #[test]
    fn only_a_command_that_runs_as_it_is_can_be_copied() {
        let labels = |scope, suggest: fn(&mut Audit)| {
            let mut audit = Audit {
                scope,
                mode: Mode::Check,
                name: "studio".into(),
                directory: Default::default(),
                items: Vec::new(),
                repos: Vec::new(),
                memory: Vec::new(),
            };
            audit.notice(None, Status::Problem, "finding");
            suggest(&mut audit);
            CheckCommands::new(CheckTargets {
                include_computer: true,
                ..Default::default()
            })
            .buttons(&audit, &audit.items[0], Status::Problem)
            .into_iter()
            .map(|button| button.label)
            .collect::<Vec<_>>()
        };
        let sentence: fn(&mut Audit) = |audit| audit.suggest("eng save demo · eng save other");
        assert_eq!(
            labels(AuditScope::Archive, sentence),
            ["Review archive", "Check again"]
        );
        assert_eq!(
            labels(AuditScope::Workspace, sentence),
            ["Sync studio", "Check again"]
        );
        assert_eq!(
            labels(AuditScope::Programs, |audit| audit
                .suggest_command("mise trust list.toml")),
            ["Show command to copy", "Check again"]
        );
    }
}
