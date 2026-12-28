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

Run `eng status -v` for the archive and project table, or `eng status --browse` to inspect a project. Press `/` to search by workspace or repository name, press Enter, and review the current branch, changed files, branch tracking and local commits. A confirmed archive push makes notes available on the remote. Run `eng sync studio` on the other computer to receive them.

## Save and retry

| Data | Command |
|---|---|
| Everything in the archive | `eng sync` or `eng save` |
| Workspace notes and memory | `eng sync <ws>` or `eng save <ws>` |
| Shared files, skills and `engramma.toml` | `eng sync shared` or `eng save shared` |
| Other archive files | Commit and push with Git inside the archive. |

Once a push is confirmed, the inventory reports the files sent. If a push fails, the existing commit remains on the computer. Rerun the same command when the connection is back. Git also sends earlier commits on the same branch. A memory file can be excluded from local linking and still be present in a commit. See [Memory inventory](commands.md#memory-inventory).

When Claude first creates memory for a new repository, sync the workspace on that computer to acquire and link it. Subsequent changes can be saved with `eng save <ws>`.

## Receive changes

A repository sync (`eng sync studio --repo catalog-api`) uses the local context and contacts only the project remote. Use `eng sync studio` or `eng sync` to exchange archive changes. These commands fast-forward the archive when possible. If both the local and remote branches have unique commits, Engramma reports the divergence. Review and reconcile the archive with Git before retrying sync.

Run `eng sync` to bring everything on this computer in line: the shared files and the workspaces present. Name a workspace, or `shared`, to cover that part alone. Files already linked to the archive can reflect changes as soon as sync receives them.

Before switching computers, run `eng check`. It compares the archive and the repositories with their remotes and reports commits to receive, uncommitted work, stashes, and branches or commits that appear local. A detached project checkout stays on its commit.

## Update at Claude session start

Engramma can add a Claude Code hook that runs `eng session-start` each time a session starts or resumes. The hook tells Claude what changed in the archive since the last session, so the agent knows when notes or settings arrived from another computer. Each computer decides on its own with the `session_start` setting:

| Value | What the hook does |
|---|---|
| `off` | The default. There is no Engramma hook on this computer: setup and `eng sync` remove one they find. |
| `check` | Fetches the archive and reports new commits on the remote, files not saved and commits not pushed. It changes no file: run `eng sync` to receive the commits. |
| `update` | Reports the same, then fast-forwards the archive and merges the shared files. It never pushes, and it gives up after 8 seconds without a reply from the remote. |

Setup asks for the value and proposes `check`. To choose it directly:

```bash
eng config set session_start check   # add the hook on this computer
eng config set session_start off     # remove it
eng config unset session_start       # back to off
eng setup --session-start update     # choose it during setup
```

The new value takes effect at once. Engramma changes only its own entry in `~/.claude/settings.json` and leaves the other hooks and settings as they are.

### One choice per computer

The hook never travels through the archive. The merge of the Claude settings leaves it out in both directions, so a hook added on one computer never reaches the others, and removing it here changes nothing elsewhere.

- A new computer has no hook until it chooses a value.
- A hook still written in the archive copy of the Claude settings reaches no computer. `eng check` points it out: delete it from that file and run `eng save shared`.
- When `~/.claude/settings.json` is linked to the archive instead of merged, its hooks are shared by every computer that links it, so Engramma never adds or removes the hook there. `check` and `update` need `merge = true` for that file in `engramma.toml`.

### Check and remove

The header of `eng check` shows the value and whether the hook is in place, for example `session start check (hook on)`. `eng check` reports a hook that does not match the value, such as one removed by hand, and `eng sync shared` puts it back in line. The plan of a sync or a setup shows the hook it would add or remove. A settings file that is not valid JSON is reported and left untouched.

`eng detach all` and `eng detach all --uninstall` remove the hook, because the command it calls is removed too. After a new setup, the hook comes back according to `session_start`.

## Status line

`eng status --short` prints one line with the archive files to save (`●`) and the commits to push (`↑`), for example `engramma ●2 ↑1`. It covers the whole archive, all workspaces included. It prints nothing when everything is sent. It reads local state only, so it is fast enough to refresh every few seconds. When the line appears, run `eng save <workspace>`, or `eng save shared` for changes outside workspaces.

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

Use `merge = true` in a `[[links]]` table for JSON files that an agent rewrites. Engramma compares the archive, local copy, and the last common base. Edits and deletions made on one side propagate to the other. If a key changed on both sides, both values are preserved until you choose one with `eng conflicts shared`, with **Choose version** in the terminal app, or when `eng sync shared` asks in a terminal. The choice aligns both files at once, and `eng sync shared` then sends the archive.

`permissions.additionalDirectories` of the Claude Code settings holds folders of one computer's disk, so the merge never moves it: each side keeps its own. The session-start hook of Engramma belongs to each computer in the same way, see [Update at Claude session start](#update-at-claude-session-start). Setup adds the archive folder of the computer there, because the workspace notes are links into the archive and Claude Code reads a linked file without asking only when its real location is allowed too.

JSON objects merge by key. An array is one value. An empty local object restores keys from the archive. Engramma keeps bases for each archive and destination. Give archives separate destinations when they manage different settings. If a previous base has uncertain origin and the copies differ, Engramma preserves both and asks you to compare them. Values appear only in a terminal. Persistent logs and JSON name the keys, direction, and outcome.

## Conflicts and backups

- An identical local copy can be replaced with a link. A different copy needs review.
- Choosing a side for a merged setting saves both files first.
- Engramma verifies a backup when adopting locally written memory.
- If a manually cloned project occupies a notes directory, Engramma reports how to move it into the workspace.
- A conflicting personal or team note stays in place.

Backups are kept under `$XDG_STATE_HOME/engramma/backup/`, outside the archive.
