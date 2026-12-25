//! The shell and offline help use the same command inventory.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Command {
    App,
    Check,
    Sync,
    Setup,
    Init,
    Detach,
    List,
    Search,
    Tools,
    Agents,
    Integrations,
    Diff,
    Receive,
    Repair,
    Conflicts,
    Note,
    Changes,
    Update,
    Save,
    New,
    Add,
    Log,
    Config,
    Status,
    SessionStart,
}

pub(crate) const COMMANDS: &[(&str, &str, Command)] = &[
    (
        "app [sync|check|log|settings|context|search|note|help]",
        "eng app sync",
        Command::App,
    ),
    (
        "check [workspace ... | global] [--repo <folder> | --select] [--local] [-v] [--browse | --json]",
        "eng check demo --json",
        Command::Check,
    ),
    (
        "sync [workspace ... | global] [--yes | -n [--local] [--browse]] [--json] [-v] [--path <directory> | --repo <folder> | --select] [-j <number>] [--prune]",
        "eng sync demo --dry-run --browse",
        Command::Sync,
    ),
    (
        "setup [<archive> [<destination>]] [--agents <list>] [--claude-memory on|off] [--session-start <mode>] [--integrations <list>] [--yes | -n] [-v]",
        "eng setup",
        Command::Setup,
    ),
    (
        "init [<directory>] [-n]",
        "eng init ~/engramma-data",
        Command::Init,
    ),
    (
        "detach <workspace | global | all> [--yes | -n] [-v] [--uninstall with all]",
        "eng detach all --uninstall --dry-run",
        Command::Detach,
    ),
    (
        "list [workspace ...] [--json]",
        "eng list --json",
        Command::List,
    ),
    (
        "search <query> [--workspace <ws>] [--scope all|instructions|notes|memory] [--limit <n>] [--json]",
        "eng search \"release checklist\" --scope notes",
        Command::Search,
    ),
    (
        "tools [workspace ... | global] or tools install [workspace ... | global] [-n]",
        "eng tools install global",
        Command::Tools,
    ),
    ("agents", "eng agents", Command::Agents),
    ("integrations", "eng integrations", Command::Integrations),
    (
        "diff <workspace | global> [--patch] [--json]",
        "eng diff studio --patch",
        Command::Diff,
    ),
    (
        "receive [-n] [--json]",
        "eng receive --dry-run",
        Command::Receive,
    ),
    (
        "repair <workspace> <repo> [-n] [--json]",
        "eng repair studio catalog-api",
        Command::Repair,
    ),
    (
        "conflicts <workspace | global> [--keep archive|computer <file>]",
        "eng conflicts studio",
        Command::Conflicts,
    ),
    (
        "note <workspace> [repo] <text>",
        "eng note studio \"Review the release\"",
        Command::Note,
    ),
    (
        "changes <workspace>",
        "eng changes studio",
        Command::Changes,
    ),
    ("update [-n]", "eng update --dry-run", Command::Update),
    (
        "save <workspace | global> [<message>] [--require-push] [--no-push] [-n] [--json] or save --push-only [--run <id>]",
        "eng save demo \"Update the notes\"",
        Command::Save,
    ),
    (
        "new <workspace> [<directory>]",
        "eng new demo projects/demo",
        Command::New,
    ),
    (
        "add <workspace> <Git url> [<branch>]",
        "eng add demo git@example.org:team/catalog-api.git",
        Command::Add,
    ),
    (
        "log [browse [--ids] | <id> [--verbose]]",
        "eng log browse --ids",
        Command::Log,
    ),
    (
        "config [--all | path | get <key> | set <key> <value> | unset <key> | edit]",
        "eng config set threads 6",
        Command::Config,
    ),
    (
        "status [--short | --verbose | --browse | --json]",
        "eng status --short",
        Command::Status,
    ),
    ("session-start", "eng session-start", Command::SessionStart),
];

pub(crate) fn lookup(name: &str) -> Option<(&'static str, &'static str, Command)> {
    let name = if name == "resolve" { "conflicts" } else { name };
    COMMANDS
        .iter()
        .copied()
        .find(|(syntax, _, _)| syntax.split(' ').next() == Some(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_names_and_examples_route_to_their_own_entry() {
        for (index, &(syntax, example, id)) in COMMANDS.iter().enumerate() {
            let name = syntax.split_whitespace().next().unwrap();
            assert_eq!(lookup(name), Some((syntax, example, id)));
            assert_eq!(example.split_whitespace().nth(1), Some(name));
            assert!(!COMMANDS[..index].iter().any(|entry| entry.2 == id));
        }
        assert_eq!(lookup("resolve"), lookup("conflicts"));
    }
}
