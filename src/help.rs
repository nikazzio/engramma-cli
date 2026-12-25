use crate::cli::commands::{COMMANDS, Command, lookup};
use crate::{
    Error, Result,
    picker::{self, Finding, InspectEntry, Pane, findings::Report},
    style::Style,
};

const GUIDE: &str = "https://nikazzio.github.io/engramma-cli/";

pub(crate) fn show(name: &str) -> Result<()> {
    let (syntax, example, command) =
        lookup(name).ok_or_else(|| Error::usage("", format!("Unknown command: {name}")))?;
    println!("{}", description(command));
    println!(
        "\nUsage: eng {syntax}\nExample: {example}\n\nCommon options: --plain, --color auto|always|never, --non-interactive, --version.\nGeneral help: eng --help"
    );
    if command == Command::Sync {
        println!(
            "\nWithout a name, it syncs the workspaces present. For this computer use eng setup or eng sync global."
        );
        println!(
            "For structured workspace output, add --json to sync --dry-run. To apply it, use sync --json --yes."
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
                    panes: vec![Pane {
                        title: topic.title,
                        lines: topic.lines,
                    }],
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

/// Opens the topic that explains the current screen.
pub(crate) fn open(title: &str, style: &Style) -> Result<()> {
    if title == "Help" {
        return Ok(());
    }
    let topic = for_screen(title).map_or_else(|| "eng app".into(), |topic| topic.title);
    let report = report(style);
    let mut cursor = report
        .findings
        .iter()
        .position(|finding| finding.label == topic)
        .unwrap_or_default();
    picker::findings::open(&report, &mut cursor, style).map(|_| ())
}

pub(crate) fn for_screen(title: &str) -> Option<InspectEntry> {
    let heading = title.split(" › ").next()?.to_ascii_lowercase();
    let command = if heading.contains("sync") {
        "sync"
    } else if heading.contains("check") {
        "check"
    } else if heading.starts_with("log") {
        "log"
    } else if heading.starts_with("settings") {
        "config"
    } else if heading.starts_with("archive") {
        "save"
    } else if heading.starts_with("search") {
        "search"
    } else if heading.starts_with("add note") {
        "note"
    } else {
        return None;
    };
    lookup(command).map(|(syntax, example, id)| topic(syntax, example, id))
}

fn topic(syntax: &str, example: &str, command: Command) -> InspectEntry {
    let name = syntax.split(' ').next().expect("command name");
    InspectEntry {
        label: format!("eng {name}"),
        title: format!("eng {name}"),
        tone: Style::text,
        attention: false,
        lines: vec![
            (Style::text, description(command).into()),
            (Style::text, String::new()),
            (Style::text, format!("Usage: eng {syntax}")),
            (Style::text, format!("Example: {example}")),
            (Style::dim, format!("Online reference: {GUIDE}commands/")),
        ],
        children: Vec::new(),
    }
}

fn description(command: Command) -> &'static str {
    match command {
        Command::App => {
            "Open the dashboard. Select a target and press s for a sync plan, c to check, a to review the archive or f to refresh it. Press Esc twice on the dashboard to quit."
        }
        Command::Sync => {
            "Review the plan before receiving the archive, updating checkouts, linking context and sending archive commits. Use --dry-run to preview. Workspace previews fetch Git references unless you add --local. Without a terminal, use --yes or --non-interactive to apply."
        }
        Command::Check => {
            "Compare this computer, a workspace or a repository with the archive and the remotes. Fetching updates Git references and leaves working files alone. Use --local to skip the remotes or --browse to inspect findings in a terminal."
        }
        Command::Log => {
            "Read a past run. Use browse --ids to list run IDs, or open a run by ID and add --verbose for its details."
        }
        Command::Config => {
            "Read effective local settings and where they come from. Change one value with set or remove a local override with unset. Environment variables take precedence."
        }
        Command::Save => {
            "Commit workspace or global changes in the private archive and try to send them. A push can carry earlier commits on the same branch. Use --no-push to keep the commit on this computer and --push-only to send commits already saved."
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
            "Connect or create an archive and choose agents, memory and integrations for this computer. In a terminal it asks one question at a time, starting from your current choices. With options it shows the plan and asks before applying it. Use --yes or --non-interactive to apply without asking."
        }
        Command::Detach => {
            "Replace managed context links with local copies. It shows the plan and asks before applying it. Use --yes or --non-interactive to apply without asking."
        }
        Command::Tools => {
            "List the tools that the archive requires, installed or missing. Add install to get the missing ones through mise."
        }
        Command::Update => "Install a verified release of Engramma.",
        Command::Init => "Create and select a private archive.",
        Command::List => {
            "List registered workspaces and repositories, including those absent from this computer."
        }
        Command::Agents => "Show which agents and memory settings are active.",
        Command::Integrations => {
            "Show the integrations available in the archive and active on this computer."
        }
        Command::Diff => {
            "Review archive files to save, send or receive. Add --patch to read the differences."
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
            "List the files that have one version in the archive and another on this computer. In a terminal, compare them and choose one. Both versions are saved first."
        }
        Command::Status => {
            "Show archive and checkout status using the last known Git references. Use --browse for project details or eng check to contact the remotes."
        }
        Command::SessionStart => {
            "Run the configured action for the Claude Code session-start hook."
        }
    }
}
