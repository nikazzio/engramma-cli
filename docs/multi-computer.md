# Sync across computers

Your computers exchange context through the private archive’s Git remote. The local commit saves the change on the current computer. The push makes it available to another computer.

```mermaid
sequenceDiagram
    participant A as Computer A
    participant R as Private Git remote
    participant B as Computer B
    A->>R: eng save studio
    B->>R: eng sync studio
    R-->>B: Receive the archive
    B->>B: Link workspace context
```

## Before switching computers

Run `eng diff studio` to review workspace files to save and archive commits to exchange. It uses the remote state recorded by Git on this computer. An empty preview means there is nothing pending against that reference.

Run `eng status -v` for the archive and project table, or `eng status --browse` to inspect a project. Search by workspace or repository name, press Enter, and review the current branch, changed files, branch tracking and local commits. A confirmed archive push makes notes available on the remote. Run `eng sync studio` on the other computer to receive them.

## Save and retry

| Data | Command |
|---|---|
| Workspace notes and memory | `eng sync <ws>` or `eng save <ws>` |
| Workstation configuration and shared skills | `eng save global` |
| Other archive files | Commit and push with Git inside the archive. |

Once a push is confirmed, the inventory reports the files sent. If a push fails, the existing commit remains on the computer. Rerun the same command when the connection is back. Git also sends earlier commits on the same branch. A memory file can be excluded from local linking and still be present in a commit. See [Memory inventory](commands.md#memory-inventory).

When Claude first creates memory for a new repository, sync the workspace on that computer to acquire and link it. Subsequent changes can be saved with `eng save <ws>`.

## Receive changes

Sync fast-forwards the archive when possible. If both the local and remote branches have unique commits, Engramma reports the divergence. Review and reconcile the archive with Git before retrying sync.

Run `eng sync global` when you want to apply workstation settings, shared skills, or agent plugins. Workspace sync handles local project links and memory. Files already linked to the archive can reflect changes as soon as sync receives them.

Before switching computers, run `eng check --refresh`. It refreshes the archive’s remote status and reports uncommitted work, stashes, and branches or commits that appear local. For project repositories it uses the Git references already available on this computer. A detached project checkout stays on its current commit during sync.

## Update at Claude session start

The optional hook runs `eng session-start`. It fetches the archive, merges configured settings, and reports unsaved archive changes or merge failures to Claude. Add it to your Claude settings if you want this behavior.

```json
{
  "hooks": {
    "SessionStart": [
      {
        "hooks": [
          { "type": "command", "command": "[ ! -x ~/.local/bin/engramma ] || ~/.local/bin/engramma session-start" }
        ]
      }
    ]
  }
}
```

## Status line

`eng status --short` prints one line with the archive files to save (`●`) and the commits to push (`↑`), for example `engramma ●2 ↑1`. It covers the whole archive, all workspaces included. It prints nothing when everything is sent. It reads local state only, so it is fast enough to refresh every few seconds. When the line appears, run `eng save <workspace>`, or `eng save global` for changes outside workspaces.

Show it in Claude Code's status line, or as a custom command in a status line tool:

```json
{
  "statusLine": { "type": "command", "command": "eng status --short" }
}
```

Or in a Bash prompt:

```bash
PS1='$(eng status --short 2>/dev/null) '"$PS1"
```

Or once, when a terminal opens, as the last line of `~/.zshrc` or `~/.bashrc`:

```bash
eng status --short 2>/dev/null
```

## Merged settings

Use `merge` in `links.txt` for JSON files that an agent rewrites. Engramma compares the archive, local copy, and the last common base. Edits and deletions made on one side propagate to the other. If a key changed on both sides, the values are preserved and interactive setup asks which to keep.

`permissions.additionalDirectories` of the Claude Code settings holds folders of one computer's disk, so the merge never moves it: each side keeps its own. Setup adds the archive folder of the computer there, because the workspace notes are links into the archive and Claude Code reads a linked file without asking only when its real location is allowed too.

JSON objects merge by key. An array is one value. An empty local object restores keys from the archive. Engramma keeps bases for each archive and destination. Give archives separate destinations when they manage different settings. If a previous base has uncertain origin and the copies differ, Engramma preserves both and asks you to compare them. Compare values in the interactive terminal. Persistent logs record keys, direction, and outcome.

## Conflicts and backups

- An identical local copy can be replaced with a link. A different copy needs review.
- Engramma verifies a backup when adopting locally written memory.
- If a manually cloned project occupies a notes directory, Engramma reports how to move it into the workspace.
- A conflicting personal or team note stays in place.

Backups are kept under `$XDG_STATE_HOME/engramma/backup/`, outside the archive.
