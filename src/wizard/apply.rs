use super::{Choice, Guide, Source, prompt::Step};
use crate::{Result, archive, archive_push, config, init, project_sync, style::Style, workstation};

impl Guide<'_> {
    /// Shows the plan, asks and applies it. Going back edits the choices.
    pub(super) fn review(&mut self, choice: &Choice, appearance: Option<&str>) -> Result<Step<()>> {
        'preview: loop {
            let commit = self.preview(choice)?;
            if self.dry {
                return Ok(Step::Next(()));
            }
            println!("\nThe archive and workstation setup shown above has not been applied.");
            loop {
                let Some(answer) = self
                    .prompt
                    .ask("Apply the setup? [y apply, e edit, N cancel]")?
                else {
                    return Ok(Step::Cancel);
                };
                match answer.to_ascii_lowercase().as_str() {
                    "e" | "edit" => return Ok(Step::Back),
                    "y" | "yes" => {
                        if self.apply(choice, commit.as_deref(), appearance)?
                            == workstation::Outcome::Changed
                        {
                            println!("\n {}", workstation::NEW_PLAN);
                            continue 'preview;
                        }
                        self.next_steps(choice)?;
                        return Ok(Step::Next(()));
                    }
                    "" | "n" | "no" => return Ok(Step::Cancel),
                    _ => println!("   Answer y, e or n."),
                }
            }
        }
    }

    /// Returns the archive commit of the plan. A new or cloned archive has no earlier
    /// version to compare.
    fn preview(&self, choice: &Choice) -> Result<Option<String>> {
        println!(
            "\n  6. Preview\n  Review the destination and the choices below before applying.\n\n   Archive: {}\n   Agents: {}\n   Claude memory: {}",
            config::short(&choice.directory),
            choice.agents,
            choice.memory()
        );
        if choice.claude() {
            println!("   Session start: {}", choice.session);
        }
        if !choice.integrations.is_empty() {
            println!("   Integrations: {}", choice.integrations);
        }
        let commit = match choice.source {
            Source::New => {
                let directory = choice.directory.to_string_lossy();
                init::run(&[&directory, "--dry-run"], self.style)?;
                println!(
                    "   Then I would link the eng command, check Git and mise, and prepare the chosen agents."
                );
                return Ok(None);
            }
            Source::Remote(_) => {
                println!("   After the clone Engramma can check the archive and computer files.");
                None
            }
            Source::Local | Source::Reuse => Some(workstation::archive_commit(&choice.directory)?),
        };
        if let Err(error) = self.configure(choice, None, workstation::Operation::Preview)
            && (self.dry || error.code > 1 || !error.message.is_empty())
        {
            return Err(error);
        }
        Ok(commit)
    }

    fn apply(
        &self,
        choice: &Choice,
        approved: Option<&str>,
        appearance: Option<&str>,
    ) -> Result<workstation::Outcome> {
        if matches!(choice.source, Source::New) {
            let directory = choice.directory.to_string_lossy();
            init::run(&[&directory], &Style::new(self.config, false, None))?;
        }
        let outcome =
            archive_push::using_socket(choice.ssh.as_ref().map(|agent| agent.socket()), || {
                self.configure(choice, approved, workstation::Operation::Setup)
            })?;
        if let Some(appearance) = appearance
            && outcome == workstation::Outcome::Finished
        {
            self.config
                .command(&["set", "icons", appearance], self.style, None)?;
        }
        Ok(outcome)
    }

    /// Runs the setup command with the choices as its options.
    fn configure(
        &self,
        choice: &Choice,
        approved: Option<&str>,
        operation: workstation::Operation,
    ) -> Result<workstation::Outcome> {
        let directory = choice.directory.to_string_lossy();
        let mut args = vec![
            "--agents",
            &choice.agents,
            "--claude-memory",
            choice.memory(),
        ];
        if choice.claude() {
            args.extend(["--session-start", &choice.session]);
        }
        if !choice.integrations.is_empty() {
            args.extend(["--integrations", &choice.integrations]);
        }
        let mut explicit = Some(directory.as_ref());
        match &choice.source {
            Source::Local => {
                explicit = None;
                args.push(&directory);
            }
            Source::Remote(source) => {
                explicit = None;
                args.extend([source.as_str(), &directory]);
            }
            _ => {}
        }
        let interactive = matches!(operation, workstation::Operation::Setup);
        workstation::apply(
            explicit,
            &args,
            approved,
            self.config,
            self.style,
            interactive,
            operation,
        )
    }

    fn next_steps(&mut self, choice: &Choice) -> Result<()> {
        let names = archive::workspaces(&choice.directory)?;
        if !matches!(choice.source, Source::New) && !names.is_empty() {
            self.first_workspace(choice, &names)?;
        }
        println!(
            "\nNext steps\n   eng check                    what is left to fix on this computer"
        );
        if !names.is_empty() {
            println!(
                "   eng sync <workspace>         clone and link a workspace: {}",
                names.join(" ")
            );
        }
        Ok(())
    }

    fn first_workspace(&mut self, choice: &Choice, names: &[String]) -> Result<()> {
        println!(
            "\n  7. First workspace\n  Pick a workspace to bring onto this computer.\n\n   Available: {}\n   Sync can clone or update the repos and push notes and memory to the archive remote.",
            names.join(" ")
        );
        if !self.plain {
            println!("   Type ? to search workspaces with the keyboard.");
        }
        while let Some(mut name) = self.prompt.ask("Workspace to sync [enter to skip]")? {
            if name == "?" && !self.plain {
                let labels = names.iter().map(String::as_str).collect::<Vec<_>>();
                let Some(chosen) = self.pick("Setup › Workspace", &labels)? else {
                    continue;
                };
                name = chosen.to_owned();
            }
            if name.is_empty() {
                break;
            }
            if names.contains(&name) {
                let archive = choice.directory.to_str();
                project_sync::run(archive, &[&name], self.config, self.style, false, false)?;
                break;
            }
            println!("   Choose a workspace from the list.");
        }
        Ok(())
    }
}
