# Command reference

```text
eng [--data-dir <archive>] [command] [workspace | global] [options]
```

Run `eng help` or `eng help <command>` for syntax and examples. The `engramma` alias accepts the same arguments.

## Inspect

| Command | Result |
|---|---|
| `eng`, `eng check` | Check the workstation and workspaces already present on it. |
| `eng <ws>`, `eng check <ws>` | Check one workspace. |
| `eng global`, `eng check global` | Check workstation configuration. |
| `eng check [workspace] --browse` | Run the usual check, then open its diagnoses and checkout details in an interactive terminal. Filter by repository, status or problem. |
| `eng check --refresh` | Fetch archive references and check SSH access to the repositories. |
| `eng list [ws...]` | Show workspace paths and checkout status, including linked Git worktrees. |
| <code>eng tools [ws &#124; global]</code> | List installed and missing tools. |
| `eng agents` | Show selected agents and Claude memory settings. |
| `eng integrations` | Show the active agent integrations and missing components. |
| `eng log` | Show the latest operation log. |
| `eng config` | Show every setting of this computer with its value, origin and meaning. |
| `eng config --all` | Include the selected archive, local workspace paths, agents and integrations. |
| `eng config set <key> <value>`, `eng config unset <key>`, `eng config get <key>` | Change, reset or read one setting. See [Change the settings](configuration.md#change-the-settings). |
| `eng config edit`, `eng config path` | Open the settings file in the editor and check it, or print where it is. |
| `eng status` | Summarize archive changes, workspace and repo counts, and the last fetch. Suggest commands when action is needed. |
| `eng status -v`, `eng status --verbose` | Compare the archive and each local project with the last known remote state. List uncommitted changes, stashes and unsent branches. Reads local state only. |
| `eng status --browse` | Open project details in a terminal. Type to filter projects, use arrows and Enter to inspect branches, local changes and the latest 20 commits absent from known remote branches. Home/End jump to the first/last match, Page Up/Down move a page, Ctrl-U clears the filter and Esc closes the picker. |
| `eng status --short` | Print one line for a status line or prompt: archive files to save and commits to push, nothing when everything is sent. See [Status line](multi-computer.md#status-line). |

Check reports uncommitted files, stashes, and work that appears local according to the available Git references.

## Apply changes

| Command | Result |
|---|---|
| `eng sync [ws...]` | Receive the archive, clone or update the selected repositories, and link workspace context. Then commit workspace changes and push the archive branch. Without a name, includes workspaces already present here. |
| `eng sync <ws> --repo <folder>` | Sync one registered project checkout and its own context. |
| `eng sync global` | Receive the archive and apply workstation configuration. |
| `eng session-start` | Run the configured Claude Code session action. In `check` mode it reports incoming commits. In `update` mode it attempts a fast-forward. |
| `eng init [directory]` | Create an archive and its first commit, then save the selection. The default is `~/engramma-data`. |
| `eng setup` | Configure the workstation. Opens the wizard on first interactive use. |
| `eng setup --wizard` | Open the setup wizard and review the plan before applying it. |
| `eng setup <directory>` | Validate and attach an existing archive, then configure the workstation. |
| `eng setup <git-url> [directory]` | Clone and attach a private archive, then configure the workstation. A valid clone stays attached if a later setup step needs attention. |
| `eng save <ws> [message]` | Commit workspace changes and push the archive branch. Retry any pending push from previous runs. |
| `eng save global [message]` | Commit changes under `global/` and `skills/`, then push the archive branch. |
| <code>eng tools install [ws &#124; global]</code> | Install missing tool versions managed by mise. |
| `eng new <ws> [location]` | Create a workspace definition. The project directory appears on its first sync. |
| `eng add <ws> <url> [branch]` | Add a repository to the workspace. The next sync clones it. |
| `eng detach all --uninstall [-n]` | Detach the active archive and remove unchanged workstation files recorded by Engramma. See [Uninstall Engramma](faq.md#uninstall-engramma). |
| <code>eng detach &lt;ws &#124; global &#124; all&gt;</code> | Replace managed links with independent copies. See [Detach Engramma](faq.md#detach-engramma). |

Use `eng setup` for first-time workstation configuration and `eng sync global` to apply global settings, skills, and agent plugins. Workspace sync reports how to apply global updates. Existing links can reflect files received from the archive immediately. Syncing a workspace with the program’s full path also works before the command links are installed.

### Sync one repository

```bash
eng sync studio --repo api --dry-run
eng sync studio --repo api
```

Use the repository’s folder from the workspace manifest. Sync can receive the shared archive, then updates the selected checkout and links its repository notes, files, skills, and memory. The local commit is limited to that repository’s archive data. A push can still carry earlier commits on the same archive branch. Use a workspace sync to apply shared workspace links and context.

## Operation effects

| Operation | Network | Local writes | Commit and push |
|---|---|---|---|
| Check or preview | None | Diagnostic log | None |
| Status | None | None | None |
| `check --refresh` | Archive fetch and repository SSH checks | Archive references and log | None |
| Setup or global sync | Archive and installation services as needed | Workstation and merged archive settings | None |
| Workspace sync | Archive and selected repositories | Project checkouts and references, workspace links and memory | Workspace commit and archive branch push |
| Save | Archive push | Archive index and branch | Scoped commit and push, including earlier pending commits |
| Init, new, add | None | Archive or manifest | Init creates the first commit |
| Uninstall | None | Independent project copies and removal of unchanged, recorded workstation files and command links | None |
| Detach | None | Independent copies and, on successful `all`, selection and command removal | None |
| Session start | Archive fetch | With `update` or `manual`, archive fast-forward and settings merge; with `check`, none | None |
| Tools install | Downloads through mise | Installed tools | None |

## Options

| Option | Applies to | Effect |
|---|---|---|
| `--data-dir <dir>` | Before any command | Use another archive for this run. |
| `-n`, `--dry-run` | Init, sync, setup, detach | Preview using local state. |
| `--uninstall` | Detach all | Remove unchanged files recorded by Engramma during installation. |
| `--wizard` | Setup | Open interactive setup. With `-n`, stop after preview. |
| `--agents <list>` | Setup | Choose comma-separated agents or `none`. |
| <code>--claude-memory on&#124;off</code> | Setup | Enable or disable Claude memory sync. Select Claude to enable it. |
| `--session-start <mode>` | Setup | Save `session_start` for this computer (`manual`, `off`, `check` or `update`) and add or remove the Claude Code hook to match. Claude must be among the agents. |
| `--integrations <list>` | Setup | Integrations of the archive active on this computer, comma-separated, `all` or `none`. |
| `-v`, `--verbose` | Check, sync, setup, detach, status | Show full details and successful checks. |
| `--repo <folder>` | Sync of one named workspace | Update only this registered repository. Use separately from `--path`. |
| `--path <dir>` | Sync of one workspace | Set and remember its local directory. |
| `-j`, `--jobs <n>` | Sync | Set the number of parallel repository jobs. |
| `--require-push` | Save | Keep the local commit and return a failure if the remote push cannot be confirmed, including when no upstream branch is configured. |
| `--prune` | Sync | Delete completed branches only when their commits are present on origin. The main branches (`main`, `master`, `develop`, the branch in `repos.txt` and the default branch of origin) are never deleted. |
| `--plain` | All | Disable colors and animation. |
| `--color auto\|always\|never` | All | Choose colors for this run, over `color` in the settings and the `NO_COLOR`, `FORCE_COLOR` and `CLICOLOR_FORCE` variables. |
| `--refresh` | Check | Fetch the archive and check SSH access for project remotes. |
| `--workspace <ws>` | Search | Limit results to one workspace. |
| `--scope <scope>` | Search | Select `all` (default), `instructions`, `notes` or `memory`. |
| `--limit <n>` | Search | Return up to this many matches. The default is 30. |
| `--json` | Check, list, search | Print the result as one JSON document. See [JSON output](#json-output). |
| `--non-interactive` | All | Skip prompts. Reports still identify unresolved conflicts. |
| `--version` | Anywhere | Print the version before reading the archive. |
| `-h`, `--help` | All | Show command syntax and help. |

## Configuration

Settings of this computer live in `~/.config/engramma/config`. `eng config` shows the value in use for each key. See [Configuration](configuration.md) for the keys and for what lives in the archive instead.

## Reserved names

Workspace names cannot match a command or the reserved targets `global` and `all`.

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Completed. Check any warnings in the summary. |
| `1` | An operation failed or needs attention. |
| `2` | Invalid arguments or unknown options. |
| `130` | Interrupted by Ctrl+C. |

## Output and logs

### Review diagnostics

Run `eng check studio` for the outcome and the workspaces and repositories inspected. The summary groups repeated diagnostics and shows the next step beside the message. Use `eng check studio -v` for successful checks, individual locations and their next steps.

Run `eng check studio --browse` in an interactive terminal to scan and review diagnostics in one screen. Progress and results use the same space below the scope and counts. The final summary remains in the terminal history after you close the browser. Type to filter by location, problem or status, move with Up and Down, and open a result with Right or Enter. The breadcrumb shows the workspace and repository. Details show the path, checkout state and next step when available. Problem and warning text uses the terminal's severity colors when enabled. The list also includes checked repositories without diagnoses. Tab switches between all results and items that need attention. Use Up, Down, Page Up or Page Down to scroll a detail. Left or Esc returns to the same filtered selection, and Esc closes the list. Ctrl-U clears the filter. The command keeps the check's exit status when you close the view. For scripts, use `eng check studio --json`.

### Follow a sync

Run `eng sync studio --dry-run` to preview changes using the last known local Git references. The preview shows the changes those references imply and identifies checks the real sync performs against the remote.

Add `--browse` in an interactive terminal to review the plan by repository. The overview counts clones, checkout updates, skips, problems and repositories that need a remote check. Select a row with Up or Down and open it with Right or Enter to see the local path, the planned action, the reason and any available next step. Type to filter, press Tab to focus on planned actions and diagnostics, and use Left or Esc to go back. The terminal keeps a summary when you close the browser. Use `--repo <folder>` to preview a single checkout. The preview uses local references and writes the usual diagnostic log. A real sync checks the remote before applying changes.

During a real sync, the terminal shows the number of repositories that have reached a checkout outcome, the active operations and the longest active fetch or clone. Use `--plain` or `--color=never` for a static report. The summary stays visible after the progress display closes.

Press Ctrl+C to stop starting new sync changes. Engramma reports changes that already happened, pending repository work and any unconfirmed archive push. An unconfirmed push may have reached the remote. Run `eng check --refresh` to update the archive references before deciding what to retry.

### Read the log

Check, setup, sync, save and detach store logs in `$XDG_STATE_HOME/engramma/logs/`, defaulting to `~/.local/state/engramma/logs/`. Run `eng log` to open the latest one. The sync log records operation start, duration and outcome, plus the total run time. Parallel operation durations can overlap.

Recent logs are readable by their owner. The log omits URLs, interactive comparisons, installer commands and raw Git or installer output. Review paths and names before sharing a log. The `color`, `density`, `width` and `progress` settings control the display. See [Configuration](configuration.md).

### JSON output

`eng check --json`, `eng list --json` and `eng search "query" --json` print one JSON document on stdout, for scripts, status lines, and agents. Usage errors and the readable list of problems from a standard check go to stderr. If the agent profile is invalid, `eng check --json` exits with status 1 and reports the error on stderr, leaving stdout empty. Without an archive, `eng list --json` leaves stdout empty, writes the reason to stderr, and exits with status 1. The `version` field changes only when a field is removed or changes meaning.

```bash
eng search "staging" --scope notes --json | jq '.matches[].path'
eng check --json | jq '.results[] | select(.status == "problem")'
eng list --json | jq -r '.workspaces[].repos[] | select(.cloned | not) | .url'
```

| Format | Fields |
|---|---|
| `engramma.check` | `ok` and `exit_status` as for the exit code, `problems`, `results` with `section`, `detail`, `repo`, `status`, `message`, and `suggestion` (the readable remediation hint or null), and `repos` with `section`, `repo`, `status`, and `message` (null when absent) |
| `engramma.search` | `query`, `truncated` and `matches` with `workspace`, `scope`, `path`, `line` and `snippet` |
| `engramma.list` | `workspaces` with `name`, `directory`, `present`, and `repos` with `directory`, `url`, `branch` (`null` for automatic), and `cloned` |

A status is one of `fine`, `done`, `info`, `planned`, `skipped`, `warning`, `local` (work only on this computer), `problem` (counted in the exit status), or `error`.

### Memory inventory

The inventory tracks local acquisition and linking, receipt from the archive remote, commit, and push separately. A file can appear in multiple operations. Use `-v` or `eng log` for file names, scopes, and reasons. The log omits memory contents. Preview compares local references. A confirmed push can include earlier commits from other workspaces on the same branch.

## Environment variables

| Variable | Effect |
|---|---|
| `ENGRAMMA_DATA_DIR`, `ENGRAMMA_DIR` | Override archive selection. Precedence is `--data-dir`, then `ENGRAMMA_DATA_DIR`, saved selection, and legacy `ENGRAMMA_DIR`. |
| `ENGRAMMA_CLAUDE_HOME` | Claude configuration and memory path used by Engramma. |
| `CODEX_HOME`, `COPILOT_HOME` | Agent configuration locations. |
| `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME` | Workstation choices, completions, and logs or backup state. |
| `ENGRAMMA_MISE`, `ENGRAMMA_NO_MISE` | Override the mise executable or disable automatic mise environment discovery. |
| `ENGRAMMA_HOSTS_FILE` | Override the hosts file checked by the program. |
| `ENGRAMMA_VERBOSE` | Default detail. |
| `ENGRAMMA_ICONS`, `ENGRAMMA_THEME` | Icon style and color theme, over the configuration file. |

## Review and save work

| Command | Result |
|---|---|
| `eng diff studio` | Labels each file to save, send or receive. Unmerged index entries are marked for comparison. Uses the last fetched reference. A push or fast-forward covers the whole archive branch. |
| `eng resolve studio` | Reviews differing regular files found during workspace checks. In an interactive terminal, compare both sides, choose the archive or computer version, or press Enter to skip. The workstation backup keeps both snapshots and the displaced original file, including later writes from an open editor. The backup and the displaced file must share a filesystem. Run sync afterwards to restore links. |
| `eng note studio "Text"` | Appends text to the workspace’s `docs/notes.md`. Add a repository name before the text for its personal repository note. Use `eng note studio -- --short` to save text beginning with a dash. Send it later with save. |
| `eng changes studio` | Records the current commit on the first review. Later reviews list committed file changes in this workspace since the last review on this computer. |
| `eng search "query"` | Searches instructions, notes, and memory across all workspaces locally. Narrow with `--workspace <ws>`, `--scope all\|instructions\|notes\|memory`, `--limit <n>`, or `--json`. |
| `eng update` | Finds published Engramma releases, including betas, verifies the package checksum and shows the intervening changelog entries. A clean installation clone on main fast-forwards to the verified tag. A pristine extracted package switches in place and retains the previous installation alongside it. |

Archive commits made by save or sync scan the selected staged files for private key headers (PEM, OpenSSH, PGP), recognized GitHub, GitLab, AWS, Google/GCP, OpenAI, Anthropic, Stripe and Slack credential formats, database connection URLs with embedded passwords, JWTs and `Authorization: Bearer` headers. A match stops the commit and prints the path and Git blob ID. For a verified false positive, set `ENGRAMMA_ALLOW_SECRET_BLOB` to that exact ID for the command. Changing the content changes its ID.

During interactive repository syncs in Windows Terminal or Ghostty, the native terminal progress indicator follows the completed repository count.
