use crate::{
    picker::Button,
    workspace_checks::{Audit, AuditScope, Fix, Notice, Status},
};

pub(crate) enum CheckAction {
    /// The same names as `eng sync`: none for everything.
    Sync {
        names: Vec<String>,
        repo: Option<String>,
    },
    /// Archive area to open, empty for all of them.
    Review(String, Option<String>),
    Retry(crate::log::RecordedRetry),
    /// Workspace and repository whose address does not match the archive.
    Repair(String, String),
    /// Files with two versions, in a workspace or in the shared files.
    Conflicts(String),
    /// Command that only the user can run, shown alone to copy it.
    Command(String),
    Again,
}

#[derive(Default)]
pub(crate) struct CheckTargets<'a> {
    pub missing: &'a [&'a str],
    /// Checked names. None for a check of everything.
    pub names: &'a [&'a str],
    /// Keeps the actions inside a check of one repository.
    pub repo: Option<&'a str>,
    pub actions: Vec<CheckAction>,
}

/// Button indices refer to one action table for the lifetime of a check report.
pub(crate) struct CheckCommands<'a> {
    pub(crate) actions: Vec<CheckAction>,
    pub(crate) again: usize,
    names: &'a [&'a str],
    repo: Option<&'a str>,
    retry: Option<usize>,
}

/// Names and repository of the sync that covers a finding.
type Target = (Vec<String>, Option<String>);

impl<'a> CheckCommands<'a> {
    pub(crate) fn new(targets: CheckTargets<'a>) -> Self {
        let CheckTargets {
            mut actions,
            names,
            repo,
            ..
        } = targets;
        let retry = actions
            .iter()
            .position(|action| matches!(action, CheckAction::Retry(_)));
        actions.push(CheckAction::Again);
        Self {
            again: actions.len() - 1,
            actions,
            names,
            repo,
            retry,
        }
    }

    fn button(&mut self, key: &'static str, label: String, action: CheckAction) -> Button<usize> {
        self.actions.push(action);
        Button::new(key, label, self.actions.len() - 1)
    }

    fn target(&self, audit: &Audit, item: &Notice) -> Option<Target> {
        let named =
            |name: &str, repo: Option<&str>| Some((vec![name.to_owned()], repo.map(str::to_owned)));
        let solved = item.fix == Some(Fix::Sync);
        match (item.owner.as_deref(), audit.scope) {
            (Some(crate::programs::SHARED), _) | (None, AuditScope::Computer) => {
                named("shared", None)
            }
            (Some(workspace), _) if solved => named(workspace, self.repo),
            (None, AuditScope::Workspace) => named(&audit.name, item.repo.as_deref().or(self.repo)),
            (None, AuditScope::Archive) if solved => {
                let names = self.names.iter().map(|name| (*name).to_owned()).collect();
                Some((names, self.repo.map(str::to_owned)))
            }
            _ => None,
        }
    }

    /// The first button is the one to press. Its reason says why.
    pub(crate) fn buttons(
        &mut self,
        audit: &Audit,
        item: &Notice,
        status: Status,
    ) -> Vec<Button<usize>> {
        let mut buttons = Vec::new();
        let archive = audit.scope == AuditScope::Archive && status != Status::Warning;
        if item.fix == Some(Fix::Conflicts) {
            let action = CheckAction::Conflicts(audit.target().to_owned());
            buttons.push(
                self.button("v", "Choose version".into(), action)
                    .suggested("the same file has two versions"),
            );
        }
        if archive && let Some(retry) = self.retry {
            buttons.push(
                Button::new("p", "Send recorded commits", retry).suggested("the push failed"),
            );
        }
        let command = item
            .by_hand
            .as_ref()
            .or(item.suggestion.as_ref().filter(|_| item.runnable))
            .map(|command| CheckAction::Command(command.clone()));
        let copy = command.map(|action| self.button("y", "Show command to copy".into(), action));
        let (copy, copy_last) = if archive { (None, copy) } else { (copy, None) };
        buttons.extend(copy);
        let wrong_address = item.fix == Some(Fix::Repair);
        if wrong_address && let Some(repo) = item.repo.as_deref().or(self.repo) {
            let action = CheckAction::Repair(audit.name.clone(), repo.to_owned());
            buttons.push(
                self.button("o", "Use registered address".into(), action)
                    .suggested("then sync can update this repo"),
            );
        } else if let Some((names, repo)) = self.target(audit, item) {
            let label = match (names.as_slice(), &repo) {
                ([name], Some(repo)) => format!("Sync {name}/{repo}"),
                ([name], None) if name == "shared" => "Sync shared files".into(),
                ([], _) => "Sync everything".into(),
                (names, _) => format!("Sync {}", names.join(", ")),
            };
            let button = self.button("s", label, CheckAction::Sync { names, repo });
            buttons.push(if item.fix == Some(Fix::Sync) {
                button.suggested("sync solves this")
            } else {
                button
            });
        }
        if archive {
            let area = item.owner.clone().unwrap_or_default();
            buttons.push(self.button(
                "a",
                "Review archive".into(),
                CheckAction::Review(area, self.repo.map(str::to_owned)),
            ));
            buttons.extend(copy_last);
            if let Some(first) = buttons.first_mut()
                && first.reason.is_none()
            {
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
                names: &["studio"],
                repo: Some("alpha"),
                ..Default::default()
            });
            let buttons = commands.buttons(&audit, &audit.items[0], Status::Problem);
            let action = |index: usize| &commands.actions[buttons[index].action];
            assert_eq!(buttons.len(), 3);
            assert!(matches!(action(0), CheckAction::Conflicts(target) if target == name));
            assert!(
                matches!(action(1), CheckAction::Sync { names, repo: Some(repo) } if names == &[name] && repo == "alpha")
            );
            assert!(matches!(action(2), CheckAction::Again));
        }
    }

    #[test]
    fn the_text_of_a_finding_never_changes_its_actions() {
        let actions = |message: &str| {
            let mut audit = Audit {
                scope: AuditScope::Workspace,
                mode: Mode::Check,
                name: "studio".into(),
                directory: Default::default(),
                items: Vec::new(),
                repos: Vec::new(),
                memory: Vec::new(),
            };
            audit.sync_solves(None, message);
            let mut commands = CheckCommands::new(CheckTargets::default());
            let buttons = commands.buttons(&audit, &audit.items[0], Status::Problem);
            buttons
                .iter()
                .map(|button| std::mem::discriminant(&commands.actions[button.action]))
                .collect::<Vec<_>>()
        };
        for message in ["two versions", "push failed", "not installed", ""] {
            assert_eq!(actions(message), actions("link missing"), "{message}");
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
            CheckCommands::new(CheckTargets::default())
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

    #[test]
    fn a_finding_of_the_archive_offers_the_sync_of_the_checked_part() {
        let label = |names, owner: Option<&str>| {
            let mut audit = Audit {
                scope: AuditScope::Archive,
                mode: Mode::Check,
                name: "archive".into(),
                directory: Default::default(),
                items: Vec::new(),
                repos: Vec::new(),
                memory: Vec::new(),
            };
            audit.sync_updates(None, "2 commits to receive");
            audit.items[0].owner = owner.map(str::to_owned);
            CheckCommands::new(CheckTargets {
                names,
                ..Default::default()
            })
            .buttons(&audit, &audit.items[0], Status::Sync)
            .swap_remove(0)
            .label
        };
        assert_eq!(label(&[], None), "Sync everything");
        assert_eq!(label(&["studio"], None), "Sync studio");
        assert_eq!(label(&[], Some("studio")), "Sync studio");
        assert_eq!(label(&[], Some("shared")), "Sync shared files");
    }
}
