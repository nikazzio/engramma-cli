use crate::{
    Error, Result,
    picker::{self, InspectEntry, InspectView},
    style::Style,
};

const GUIDE: &str = "https://nikazzio.github.io/engramma-cli/";

const COMMANDS: &[(&str, &str)] = &[
    (
        "app [sync|check|log|settings|context|search|note|help]",
        "eng app sync",
    ),
    (
        "check [workspace ... | global] [--repo <folder> | --select] [--refresh] [-v] [--browse | --json]",
        "eng check demo --json",
    ),
    (
        "sync [workspace ... | global] [-n [--browse]] [--json] [-v] [--path <directory> | --repo <folder> | --select] [-j <number>] [--prune]",
        "eng sync demo --dry-run --browse",
    ),
    (
        "setup [<archive> [<destination>]] [--agents <list>] [--claude-memory on|off] [--session-start <mode>] [--integrations <list>] [-n] [-v] or setup --wizard [-n]",
        "eng setup --wizard",
    ),
    ("init [<directory>] [-n]", "eng init ~/engramma-data"),
    (
        "detach <workspace | global | all> [-n] [-v] [--uninstall with all]",
        "eng detach all --uninstall --dry-run",
    ),
    ("list [workspace ...] [--json]", "eng list --json"),
    (
        "search <query> [--workspace <ws>] [--scope all|instructions|notes|memory] [--limit <n>] [--json]",
        "eng search \"release checklist\" --scope notes",
    ),
    (
        "tools [install] [workspace ... | global]",
        "eng tools install global",
    ),
    ("agents", "eng agents"),
    ("integrations", "eng integrations"),
    ("diff <workspace>", "eng diff studio"),
    ("resolve <workspace>", "eng resolve studio"),
    (
        "note <workspace> [repo] <text>",
        "eng note studio \"Review the release\"",
    ),
    ("changes <workspace>", "eng changes studio"),
    ("update", "eng update"),
    (
        "save <workspace | global> [<message>] [--require-push] or save --push-only [--run <id>]",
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
        "status [--short | --verbose | --browse]",
        "eng status --short",
    ),
    ("session-start", "eng session-start"),
];

pub(crate) fn known(name: &str) -> bool {
    COMMANDS
        .iter()
        .any(|(syntax, _)| syntax.split(' ').next() == Some(name))
}

pub(crate) fn show(name: &str) -> Result<()> {
    let (syntax, example) = COMMANDS
        .iter()
        .find(|(s, _)| s.split(' ').next() == Some(name))
        .ok_or_else(|| Error::usage("", format!("Unknown command: {name}")))?;
    println!(
        "Usage: eng {syntax}\nExample: {example}\n\nCommon options: --plain, --non-interactive, --version. General help: eng --help"
    );
    if name == "sync" {
        println!(
            "\nWithout a name, it syncs the workspaces present. For this computer use eng setup or eng sync global."
        );
        println!("For structured workspace output, add --json to sync or sync --dry-run.");
    }
    Ok(())
}

pub(crate) fn app(style: &Style) -> Result<()> {
    let entries = COMMANDS
        .iter()
        .map(|(syntax, _)| topic(syntax.split(' ').next().expect("command name")))
        .collect::<Vec<_>>();
    picker::inspect(
        InspectView {
            title: "Help",
            scope: "Offline command reference",
            overview: "Filter by command or keyword. Open a topic for usage and examples.",
            entries: &entries,
        },
        style,
    )
}

pub(crate) fn for_screen(title: &str) -> Option<InspectEntry> {
    let heading = title.split(" › ").next()?.to_ascii_lowercase();
    let command = if heading.contains("sync") {
        "sync"
    } else if heading.contains("check") {
        "check"
    } else if heading.starts_with("log") || heading.starts_with("run history") {
        "log"
    } else if heading.starts_with("settings") {
        "config"
    } else if heading == "review archive changes" {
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
    let description = match command {
        "app" => "Open the terminal app. Use eng without arguments for a local check in the shell.",
        "sync" => {
            "Receive archive changes, update the selected checkouts and link their context. The app shows a local preview. Applying can update checkouts, save archive changes and push pending commits. A real sync checks the remote again."
        }
        "check" => {
            "Diagnose this computer, a workspace or a repository. The default check uses local information. Use --refresh to contact the remotes and update their references."
        }
        "log" => {
            "Read a past run. Use browse --ids to list run IDs, or open a run by ID and add --verbose for its details."
        }
        "config" => {
            "Read effective local settings and where they come from. Change one value with set or remove a local override with unset. Environment variables take precedence."
        }
        "save" => {
            "Commit workspace or global changes in the private archive and try to send them. A push can carry earlier commits on the same branch. Use --push-only to send commits already saved."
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
            "Connect or create an archive and prepare this computer. The Setup Wizard guides you through the choices."
        }
        "detach" => {
            "Replace managed context links with local copies. Use --dry-run to review what will change first."
        }
        "tools" => {
            "List required tools. Adding install asks Engramma to install the missing tools it supports."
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
        "diff" => "Review archive files to save, send or receive.",
        "changes" => {
            "Show the files that changed since the last review and record the current review point."
        }
        "resolve" => "Compare conflicting local and archive copies and choose how to keep them.",
        "status" => {
            "Show the archive and checkout status according to the last known local and remote references."
        }
        "session-start" => "Run the configured action for the Claude Code session-start hook.",
        _ => "",
    };
    InspectEntry {
        label: format!("eng {command}"),
        title: format!("eng {command}"),
        tone: Style::text,
        attention: false,
        lines: vec![
            (Style::text, description.into()),
            (Style::text, String::new()),
            (Style::text, format!("Usage: eng {syntax}")),
            (Style::text, format!("Example: {example}")),
            (Style::dim, format!("Online reference: {GUIDE}commands/")),
        ],
        children: Vec::new(),
    }
}
