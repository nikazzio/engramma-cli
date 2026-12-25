use crate::{
    Error, Result,
    picker::{self, Finding, InspectEntry, Pane, findings::Report},
    style::Style,
};

const GUIDE: &str = "https://nikazzio.github.io/engramma-cli/";

const COMMANDS: &[(&str, &str)] = &[
    (
        "app [sync|check|log|settings|context|search|note|help]",
        "eng app sync",
    ),
    (
        "check [workspace ... | global] [--repo <folder> | --select] [--local] [-v] [--browse | --json]",
        "eng check demo --json",
    ),
    (
        "sync [workspace ... | global] [--yes | -n [--local] [--browse]] [--json] [-v] [--path <directory> | --repo <folder> | --select] [-j <number>] [--prune]",
        "eng sync demo --dry-run --browse",
    ),
    (
        "setup [<archive> [<destination>]] [--agents <list>] [--claude-memory on|off] [--session-start <mode>] [--integrations <list>] [--yes | -n] [-v]",
        "eng setup",
    ),
    ("init [<directory>] [-n]", "eng init ~/engramma-data"),
    (
        "detach <workspace | global | all> [--yes | -n] [-v] [--uninstall with all]",
        "eng detach all --uninstall --dry-run",
    ),
    ("list [workspace ...] [--json]", "eng list --json"),
    (
        "search <query> [--workspace <ws>] [--scope all|instructions|notes|memory] [--limit <n>] [--json]",
        "eng search \"release checklist\" --scope notes",
    ),
    (
        "tools [workspace ... | global] or tools install [workspace ... | global] [-n]",
        "eng tools install global",
    ),
    ("agents", "eng agents"),
    ("integrations", "eng integrations"),
    (
        "diff <workspace | global> [--patch] [--json]",
        "eng diff studio --patch",
    ),
    ("receive [-n] [--json]", "eng receive --dry-run"),
    (
        "repair <workspace> <repo> [-n] [--json]",
        "eng repair studio catalog-api",
    ),
    (
        "conflicts <workspace | global> [--keep archive|computer <file>]",
        "eng conflicts studio",
    ),
    (
        "note <workspace> [repo] <text>",
        "eng note studio \"Review the release\"",
    ),
    ("changes <workspace>", "eng changes studio"),
    ("update [-n]", "eng update --dry-run"),
    // Installed agent plugins look for the exact text "[--require-push]" here.
    (
        "save <workspace | global> [<message>] [--require-push] [--no-push] [-n] [--json] or save --push-only [--run <id>]",
        "eng save demo \"Update the notes\"",
    ),
    (
        "new <workspace> [<directory>]",
        "eng new demo projects/demo",
    ),
    (
        "add <workspace> <Git url> [<branch>]",
        "eng add demo git@example.org:team/catalog-api.git",
    ),
    (
        "log [browse [--ids] | <id> [--verbose]]",
        "eng log browse --ids",
    ),
    (
        "config [--all | path | get <key> | set <key> <value> | unset <key> | edit]",
        "eng config set threads 6",
    ),
    (
        "status [--short | --verbose | --browse | --json]",
        "eng status --short",
    ),
    ("session-start", "eng session-start"),
];

pub(crate) fn known(name: &str) -> bool {
    // The former name of conflicts still works, so no workspace can take it.
    name == "resolve"
        || COMMANDS
            .iter()
            .any(|(syntax, _)| syntax.split(' ').next() == Some(name))
}

pub(crate) fn show(name: &str) -> Result<()> {
    let (syntax, example) = COMMANDS
        .iter()
        .find(|(s, _)| s.split(' ').next() == Some(name))
        .ok_or_else(|| Error::usage("", format!("Unknown command: {name}")))?;
    println!("{}", description(name));
    println!(
        "\nUsage: eng {syntax}\nExample: {example}\n\nCommon options: --plain, --color auto|always|never, --non-interactive, --version.\nGeneral help: eng --help"
    );
    if name == "sync" {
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
            .map(|(syntax, _)| {
                let topic = topic(syntax.split(' ').next().expect("command name"));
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
    } else if heading.starts_with("log") || heading.starts_with("logs") {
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
    Some(topic(command))
}

fn topic(command: &str) -> InspectEntry {
    let (syntax, example) = COMMANDS
        .iter()
        .find(|(syntax, _)| syntax.split(' ').next() == Some(command))
        .expect("known help command");
    InspectEntry {
        label: format!("eng {command}"),
        title: format!("eng {command}"),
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

fn description(command: &str) -> &'static str {
    match command {
        "app" => {
            "Open the dashboard. Select a target and press s for a sync plan, c to check, a to review the archive or f to refresh it. Press Esc twice on the dashboard to quit."
        }
        "sync" => {
            "Review the plan before receiving the archive, updating checkouts, linking context and sending archive commits. Use --dry-run to preview. Workspace previews fetch Git references unless you add --local. Without a terminal, use --yes or --non-interactive to apply."
        }
        "check" => {
            "Compare this computer, a workspace or a repository with the archive and the remotes. Fetching updates Git references and leaves working files alone. Use --local to skip the remotes or --browse to inspect findings in a terminal."
        }
        "log" => {
            "Read a past run. Use browse --ids to list run IDs, or open a run by ID and add --verbose for its details."
        }
        "config" => {
            "Read effective local settings and where they come from. Change one value with set or remove a local override with unset. Environment variables take precedence."
        }
        "save" => {
            "Commit workspace or global changes in the private archive and try to send them. A push can carry earlier commits on the same branch. Use --no-push to keep the commit on this computer and --push-only to send commits already saved."
        }
        "search" => {
            "Find matching lines in archived instructions, notes and memory. Narrow the search with --workspace or --scope."
        }
        "note" => {
            "Append one note to the local archive for the selected workspace or repository. Send it later with eng save."
        }
        "new" => "Register a workspace in the private archive.",
        "add" => {
            "Register a Git repository inside an existing workspace. Sync downloads its checkout."
        }
        "setup" => {
            "Connect or create an archive and choose agents, memory and integrations for this computer. In a terminal it asks one question at a time, starting from your current choices. With options it shows the plan and asks before applying it. Use --yes or --non-interactive to apply without asking."
        }
        "detach" => {
            "Replace managed context links with local copies. It shows the plan and asks before applying it. Use --yes or --non-interactive to apply without asking."
        }
        "tools" => {
            "List the tools that the archive requires, installed or missing. Add install to get the missing ones through mise."
        }
        "update" => "Install a verified release of Engramma.",
        "init" => "Create and select a private archive.",
        "list" => {
            "List registered workspaces and repositories, including those absent from this computer."
        }
        "agents" => "Show which agents and memory settings are active.",
        "integrations" => {
            "Show the integrations available in the archive and active on this computer."
        }
        "diff" => {
            "Review archive files to save, send or receive. Add --patch to read the differences."
        }
        "receive" => {
            "Update the archive on this computer from its remote. Projects stay as they are. With --dry-run it refreshes the remote state and lists what would arrive."
        }
        "repair" => {
            "Point a checkout at the repository address registered in the archive. Engramma verifies that both hold the same project. Files, branches and commits stay as they are."
        }
        "changes" => {
            "Show the files that changed since the last time you ran this command, then mark them as seen."
        }
        "conflicts" => {
            "List the files that have one version in the archive and another on this computer. In a terminal, compare them and choose one. Both versions are saved first."
        }
        "status" => {
            "Show archive and checkout status using the last known Git references. Use --browse for project details or eng check to contact the remotes."
        }
        "session-start" => "Run the configured action for the Claude Code session-start hook.",
        _ => "",
    }
}
