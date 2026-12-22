use crate::{Error, Result};

const COMMANDS: &[(&str, &str)] = &[
    (
        "check [workspace ... | global] [--repo <folder> | --select] [--refresh] [-v] [--browse | --json]",
        "eng check demo --json",
    ),
    (
        "sync [workspace ... | global] [-n [--browse]] [-v] [--path <directory> | --repo <folder> | --select] [-j <number>] [--prune]",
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
        "save <workspace | global> [<message>] [--require-push]",
        "eng save demo \"Update the notes\"",
    ),
    ("new <workspace> [<directory>]", "eng new demo clienti/demo"),
    (
        "add <workspace> <Git url> [<branch>]",
        "eng add demo git@example.org:team/app.git",
    ),
    ("log [browse]", "eng log browse"),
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
    }
    Ok(())
}
