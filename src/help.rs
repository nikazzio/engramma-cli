use crate::cli::commands::{COMMANDS, Command, lookup};
use crate::{
    Error, Result,
    picker::{self, Finding, Pane, findings::Report},
    style::Style,
};

const GUIDE: &str = "https://nikazzio.github.io/engramma-cli/";

pub(crate) fn show(name: &str) -> Result<()> {
    let (syntax, example, command) =
        lookup(name).ok_or_else(|| Error::usage("", format!("Unknown command: {name}")))?;
    println!("{}", description(command));
    println!(
        "\nUsage: eng {syntax}\nExample: {example}\n\nCommon options: --timings, --plain, --color auto|always|never, --non-interactive, --version.\nGeneral help: eng --help"
    );
    if command == Command::Sync {
        println!(
            "\nWithout a name, it covers the shared files and the workspaces present, as eng check does."
        );
        println!(
            "For structured output, add --json to sync --dry-run. To apply it, use sync --json --yes."
        );
    }
    Ok(())
}

fn report(style: &Style) -> Report<'static, ()> {
    Report {
        title: "Help",
        summary: (
            Style::dim,
            "Offline command reference. Every command works from the shell too.".into(),
        ),
        findings: COMMANDS
            .iter()
            .map(|&(syntax, example, command)| {
                let topic = topic(syntax, example, command);
                Finding {
                    group: "Commands".into(),
                    mark: (Style::command, style.suggestion().into()),
                    label: topic.title.clone(),
                    attention: false,
                    panes: vec![topic],
                    buttons: Vec::new(),
                    choices: Vec::new(),
                }
            })
            .collect(),
        decision: Vec::new(),
        choosing: false,
    }
}

pub(crate) fn app(style: &Style) -> Result<()> {
    picker::findings::open(&report(style), &mut 0, style).map(|_| ())
}

/// The command reference and the row that explains a screen.
pub(crate) fn topic_report(title: &str, style: &Style) -> (Report<'static, ()>, usize) {
    let topic = format!("eng {}", command_for(title));
    let report = report(style);
    let cursor = report
        .findings
        .iter()
        .position(|finding| finding.label == topic)
        .unwrap_or_default();
    (report, cursor)
}

fn command_for(title: &str) -> &'static str {
    let heading = title
        .split(" › ")
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if heading.contains("sync") {
        "sync"
    } else if heading.contains("check") {
        "check"
    } else if heading.starts_with("log") {
        "log"
    } else if heading.starts_with("settings") {
        "config"
    } else if heading.starts_with("setup") {
        "setup"
    } else if heading.starts_with("archive") {
        "save"
    } else if heading.starts_with("search") {
        "search"
    } else if heading.starts_with("add note") {
        "note"
    } else if heading.starts_with("project") {
        "status"
    } else {
        "app"
    }
}

fn topic(syntax: &str, example: &str, command: Command) -> Pane {
    let name = syntax.split(' ').next().expect("command name");
    Pane {
        title: format!("eng {name}"),
        lines: vec![
            (Style::text, description(command).into()),
            (Style::text, String::new()),
            (Style::text, format!("Usage: eng {syntax}")),
            (Style::text, format!("Example: {example}")),
            (Style::dim, format!("Online reference: {GUIDE}commands/")),
        ],
    }
}

fn description(command: Command) -> &'static str {
    match command {
        Command::App => {
            "Open the dashboard. Right expands a closed workspace. Right again inspects files. Enter toggles the workspace. Use [ to collapse all workspaces and ] to expand them. Page Up and Page Down move through the tree. Tab and Shift+Tab move between the tree, Overview findings and commands. In the file list, Space opens a diff. Left and Right switch files. Esc returns to the list. Press v to reopen the last check for this row. Select a target and press s for a sync plan, c to check, a to preview archive actions, f to refresh it or : for the list of all commands. Press Esc twice on the dashboard to quit."
        }
        Command::Sync => {
            "Preview with --dry-run. Add --local to skip remote checks. With --repo, sync only the checkout and its local context. Wider syncs also receive and push the private archive. Use --yes to apply without prompting."
        }
        Command::Check => {
            "Check this computer or a workspace against the archive and remotes. With --repo, check one checkout and its local context. Fetching updates Git references and leaves working files alone. Use --local to skip the remotes or --browse to inspect findings in a terminal."
        }
        Command::Log => {
            "Read a past run. Use browse --ids to list run IDs, or open a run by ID and add --verbose for its details."
        }
        Command::Config => {
            "Read the settings in use and where they come from. Change one value of this computer with set or remove it with unset. Add --shared to change the value of every computer, in the archive. The value of this computer wins over the shared one, and an environment variable over both."
        }
        Command::Save => {
            "Commit the changes of a workspace, of the shared files or, without a name, of every part of the private archive, and try to send them. Each part has its own commit. A push can carry earlier commits on the same branch. Use --no-push to keep the commit on this computer and --push-only to send commits already saved."
        }
        Command::Search => {
            "Find matching lines in archived instructions, notes and memory. Narrow the search with --workspace or --scope."
        }
        Command::Note => {
            "Append one note to the local archive for the selected workspace or repository. Send it later with eng save."
        }
        Command::New => "Register a workspace in the private archive.",
        Command::Add => {
            "Register a Git repository inside an existing workspace. Sync downloads its checkout."
        }
        Command::Setup => {
            "Connect or create an archive and choose agents, memory and integrations for this computer. In a terminal it asks one question at a time, starting from your current choices. With options it shows the plan and asks before applying it. Use --yes to apply without asking."
        }
        Command::Detach => {
            "Replace managed context links with local copies. It shows the plan and asks before applying it. Use --yes to apply without asking."
        }
        Command::Update => {
            "Check for a newer release and ask before downloading it. Use --dry-run to check only or --yes to install without asking."
        }
        Command::Init => "Create and select a private archive.",
        Command::List => {
            "List registered workspaces and repositories, including those absent from this computer."
        }
        Command::Agents => "Show which agents and memory settings are active.",
        Command::Integrations => {
            "Show the integrations available in the archive and active on this computer."
        }
        Command::Diff => {
            "Review archive files to save, send or receive. Use --repo <folder> for one checkout and its archive files. Add --patch to read the differences."
        }
        Command::Receive => {
            "Update the archive on this computer from its remote. Projects stay as they are. With --dry-run it refreshes the remote state and lists what would arrive."
        }
        Command::Repair => {
            "Point a checkout at the repository address registered in the archive. Engramma verifies that both hold the same project. Files, branches and commits stay as they are."
        }
        Command::Changes => {
            "Show the files that changed since the last time you ran this command, then mark them as seen."
        }
        Command::Conflicts => {
            "List the files, and the settings of merged files, that have one version in the archive and another on this computer. In a terminal, compare them and choose one. With --keep, a merged file means all its conflicting settings and <file>:<key> means one. Both versions are saved first."
        }
        Command::Status => {
            "Show archive and checkout status using the last known Git references. Use --browse for project details or eng check to contact the remotes."
        }
        Command::SessionStart => {
            "Run the configured action for the Claude Code session-start hook."
        }
    }
}
