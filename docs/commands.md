# Command reference

```text
eng [--data-dir <archive>] [command] [workspace | shared] [options]
```

Run `eng help` or `eng help <command>` for syntax and examples. The `engramma` alias accepts the same arguments.

## Terminal home

Run `eng app` to open [Overview](terminal-app.md#find-the-next-action). Inside a registered checkout it selects the current repository instead. In Overview, press Enter to open a target or Esc to reach the tree.

In the tree, Right expands a closed workspace and enters the file list on an open workspace. Enter toggles the workspace.

In the file list, Space opens a full-screen diff. Up and Down scroll. Left and Right switch files. Space or Esc returns to the selected file. Press Esc again to return to the tree.

Press `s` to preview a sync, `c` to check a target or `v` to revisit its last check. Press `a` for **Archive actions**. Up and Down change the preview. Enter opens confirmation before a save, send or receive. Press `f` on the dashboard to refresh the archive. Tab moves to the command bar. Press `:` for all commands or Esc twice on the dashboard to quit.

`eng app sync` and `eng app check` open the same tree. A sync shows its effects on code and archive first. Nothing changes until you choose **Apply sync**.

Use `eng app log`, `eng app settings`, `eng app context`, `eng app update`, or `eng app help` to open those sections directly. Use `eng app search` or `eng app note` to jump to a specific context action. See the [terminal app guide](terminal-app.md) for keyboard controls.

`eng` runs a quick check with local data only. `eng check` also contacts the remotes. Direct check, sync and log commands print in the shell. Use `--plain` for static output without color. **Only `--yes` approves sync, setup, detach and update without a question.** Use `--dry-run` for previews. To check a workspace named `app`, use `eng check app`.

## Inspect

| Command | Result |
|---|---|
| `eng` | Quick check of the workstation and present workspaces, without contacting the remotes. |
| `eng check` | Complete check of everything on this computer: the same, plus new commits in the archive and in every repository. |
| `eng <ws>`, `eng check <ws>` | Quick or complete check of one workspace. |
| `eng shared`, `eng check shared` | Check the shared files on this computer. |
| `eng check <ws> --repo <folder>` | Check one registered checkout and its context. |
| `eng check [ws] --select` | Choose a workspace or repository before running the check. |
| `eng check --local` | Leave the remotes alone, for example when you are offline. |
| `eng list [ws...]` | Show workspace paths and checkout status, including linked Git worktrees. |
| `eng check tools` | List the programs that mise manages, installed and missing. See [Tools](tools.md#check-and-install). |
| `eng agents` | Show selected agents and Claude memory settings. |
| `eng integrations` | Show the active agent integrations and missing components. |
| `eng log` | Print the latest operation log. |
| `eng log browse` | List recent logs, newest first. Select a run to read it. |
| `eng config` | Show every setting of this computer with its value, origin and meaning. |
| `eng config --all` | Include the selected archive, local workspace paths, agents and integrations. |
| `eng config set <key> <value>`, `eng config unset <key>`, `eng config get <key>` | Change, reset or read one setting. See [Change the settings](configuration.md#change-the-settings). |
| `eng config edit`, `eng config path` | Open the settings file in the editor and check it, or print where it is. |
| `eng status` | Summarize archive changes, workspace and repo counts, and the last fetch. Suggest commands when action is needed. |
| `eng status -v`, `eng status --verbose` | Compare the archive and each local project with the last known remote state. List uncommitted changes, stashes and unsent branches. Reads local state only. |
| `eng status --browse` | Open project details in a terminal. Press `/` to filter projects, use arrows and Enter to inspect branches, local changes and the latest 20 commits absent from known remote branches. Home/End jump to the first/last match, Page Up/Down move a page and Esc clears the filter or closes the list. |
| `eng status --short` | Print one line for a status line or prompt: archive files to save and commits to push, nothing when everything is sent. See [Status line](multi-computer.md#status-line). |

Check covers the same parts as sync: everything without a name, one workspace, or the shared files. For each part it lists what a sync would receive, save, send and repair, with the command that does it. It also reports uncommitted files, stashes and branches of the project repositories, which a sync leaves alone.

## Apply changes

| Command | Result |
|---|---|
| `eng sync` | Sync everything on this computer: the shared files and the workspaces present. Show the plan and ask once. Then receive the archive, apply the shared files, clone or update the repositories, link workspace context, commit the archive changes, push the archive branch and install the missing programs. |
| `eng sync <ws...>` | The same steps for the named workspaces, without the shared files. |
| `eng sync <ws> --repo <folder>` | Sync one registered project checkout and its own context. |
| `eng sync [ws] --select` | Choose a workspace or repository. Review the selected scope before applying. Add `--dry-run` to preview it. |
| `eng receive [-n]` | Update the archive from its remote without touching projects. With `-n`, refresh the remote state and list what would arrive. |
| `eng repair <ws> <repo> [-n]` | Point a checkout at the address registered in the archive, after verifying that both hold the same project. Files, branches and commits stay as they are. |
| `eng sync shared` | The same steps for the shared files alone: linked files, agent settings, plugins, skills, commands and shared programs. |
| `eng sync tools` | Receive the archive and install every missing program, without touching repositories and settings. |
| `eng session-start` | Run the configured Claude Code session action. With `off` it does nothing. In `check` mode it reports incoming commits. In `update` mode it attempts a fast-forward. |
| `eng init [directory]` | Create an archive and its first commit, then save the selection. The default is `~/engramma-data`. |
| `eng setup` | Connect an archive and choose agents, memory and integrations. In a terminal it asks one question at a time, starting from your current choices, and shows the plan before applying it. |
| `eng setup --agents claude` | Set the options directly. Shows the plan and asks. |
| `eng setup <directory>` | Validate and attach an existing archive, then configure the workstation. |
| `eng setup <git-url> [directory]` | Clone and attach a private archive, then configure the workstation. A valid clone stays attached if a later setup step needs attention. |
| `eng save` | Commit every changed part of the archive, one commit for each workspace and one for the shared files, then push the archive branch once. A part that Git or the secret check refuses is named and does not hold the others. Files outside them are named and left to Git. |
| `eng save <ws> [message]` | Commit workspace changes and push the archive branch. Retry any pending push from previous runs. |
| `eng save shared [message]` | Commit changes under `shared/` and `skills/` and to `engramma.toml`, then push the archive branch. |
| `eng save --push-only` | Retry delivery of existing commits from the current archive branch to its configured Git push destination. Leaves uncommitted files and the Git index untouched. |
| `eng save --push-only --run <id>` | Retry delivery for a failed run. Requires the same archive, committed state and push destination recorded by that run. |
| `eng new <ws> [location]` | Create a workspace definition. The project directory appears on its first sync. |
| `eng add <ws> <url> [branch]` | Add a repository to the workspace. The next sync clones it. |
| `eng detach all --uninstall` | Show the plan and ask. Then detach the active archive and remove unchanged workstation files recorded by Engramma. See [Uninstall Engramma](faq.md#uninstall-engramma). |
| <code>eng detach &lt;ws &#124; shared &#124; all&gt;</code> | Show the plan and ask. Then replace managed links with independent copies. See [Detach Engramma](faq.md#detach-engramma). |

Use `eng setup` to connect an archive and choose the agents of a computer, then `eng sync` to keep it aligned. A sync of one workspace reports how to apply the shared changes it received. Existing links can reflect files received from the archive immediately. Syncing a workspace with the program’s full path also works before the command links are installed.

### Sync one repository

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="assets/engramma-cli.png">
  <img loading="lazy" src="assets/engramma-cli.gif" alt="A colored CLI preview shows the planned clone for one repository.">
</picture>

```bash
eng sync studio --repo catalog-api --dry-run
eng sync studio --repo catalog-api
```

Use the repository’s folder from `workspace.toml`. Engramma clones or updates that checkout and links its local notes, files, skills and memory. Both `check --repo` and `sync --repo` contact only the selected project remote. Repository sync leaves the archive index, commits and remote unchanged. Local context can still change, for example when Engramma links memory for this repository.

Use `eng receive` to get newer archive files first. Use `eng sync` to sync all workspaces present and the shared files, or `eng save studio` to save workspace edits and push pending archive commits. A push includes earlier commits from other workspaces.

## Operation effects

| Operation | Network | Local writes | Commit and push |
|---|---|---|---|
| `sync --dry-run` | Selected repositories unless `--local`. Also the archive unless scoped to one repository or offline. | Git references when fetched and a log | None |
| `receive --dry-run` | Archive | Git references | None |
| `receive` | Archive | Git references and archive fast-forward when possible | None |
| Status | None | None | None |
| `eng`, `check --local` | None | Log | None |
| `check` | Project references in scope. Archive references unless scoped to one repository. | Git references and log | None |
| Setup | Archive and installation services as needed | Workstation and merged archive settings | None |
| Sync of the shared files | Archive and installation services as needed | Workstation and merged archive settings | Shared files commit and archive branch push |
| Repository sync | Selected project only | Checkout, links and local context for that repository | None |
| Workspace sync | Archive and selected repositories | Project checkouts and references, workspace links and memory | Workspace commit and archive branch push |
| Save | Archive push | Archive index and branch | Scoped commit and push, including earlier pending commits |
| Init, new, add | None | Archive or `workspace.toml` | Init creates the first commit |
| Uninstall | None | Independent project copies and removal of unchanged, recorded workstation files and command links | None |
| Detach | None | Independent copies and, on successful `all`, selection and command removal | None |
| Session start | Archive fetch | With `update`, archive fast-forward and settings merge; with `check` or `off`, none | None |
| Install step of a sync | Downloads through mise | Installed programs | None |

## Options

`sync`, `setup`, `detach` and `update` ask for confirmation. When approval is required, running without a terminal or with `--non-interactive` shows the plan and exits with status 1 unless you pass `--yes`. If Engramma is already up to date, `eng update` exits successfully without asking. Commands that make the one change you request, such as `save` or `repair`, act at once and offer `--dry-run`.

| Option | Applies to | Effect |
|---|---|---|
| `--data-dir <dir>` | Before any command | Use another archive for this run. |
| `-n`, `--dry-run` | Sync | Show the plan without applying it. It fetches references from the remotes. |
| `-n`, `--dry-run` | Init, setup, detach, repair, save, update | Show what would happen without doing it. |
| `-n`, `--dry-run` | Receive | Refresh the remote state without changing the archive files. |
| `--patch` | Diff | Print the differences of each file. |
| `--no-push` | Save | Commit on this computer without sending. |
| `--uninstall` | Detach all | Remove unchanged files recorded by Engramma during installation. |
| `--agents <list>` | Setup | Choose comma-separated agents or `none`. |
| <code>--claude-memory on&#124;off</code> | Setup | Enable or disable Claude memory sync. Select Claude to enable it. |
| `--session-start <mode>` | Setup | Save `session_start` for this computer (`off`, `check` or `update`) and add or remove the Claude Code hook to match. Claude must be among the agents. |
| `--integrations <list>` | Setup | Integrations of the archive active on this computer, comma-separated, `all` or `none`. |
| `-v`, `--verbose` | Check, sync, setup, detach, status | Show full details and successful checks. |
| `--repo <folder>` | Check or sync of one named workspace | Use only this registered repository. Use separately from `--select` and `--path`. |
| `--browse` | Check, status, workspace sync `--dry-run` | Inspect results in a terminal. |
| `--select` | Check or sync | Choose a workspace or repository in an interactive terminal. |
| `--path <dir>` | Sync of one workspace | Set and remember its local directory. |
| `-j`, `--jobs <n>` | Sync | Set the number of parallel repository jobs. |
| `--require-push` | Save | Keep the local commit and return a failure if the remote push cannot be confirmed, including when no upstream branch is configured. |
| `--prune` | Sync | Delete completed branches only when their commits are present on origin. The main branches (`main`, `master`, `develop`, the `branch` in `workspace.toml` and the default branch of origin) are never deleted. |
| `--timings` | All | Print execution, input wait and cumulative phase times to standard error on exit. |
| `--plain` | All | Disable colors and animation. |
| `--color auto\|always\|never` | All | Choose colors for this run, over `color` in the settings and the `NO_COLOR`, `FORCE_COLOR` and `CLICOLOR_FORCE` variables. |
| `--local` | Check, workspace sync `--dry-run` | Use the last known state of the remotes without contacting them. |
| `-y`, `--yes` | Sync, setup, detach, update | Apply the plan without asking. |
| `--workspace <ws>` | Search | Limit results to one workspace. |
| `--scope <scope>` | Search | Select `all` (default), `instructions`, `notes` or `memory`. |
| `--limit <n>` | Search | Return up to this many matches. The default is 30. |
| `--json` | Check, status, list, search, diff, sync, receive, save and repair | Print the result as one JSON document. See [JSON output](#json-output). |
| `--non-interactive` | All | Ask nothing. Sync, setup, detach and update apply their plan only with `--yes`. |
| `--version` | Anywhere | Print the version before reading the archive. |
| `-h`, `--help` | All | Show command syntax and help. |

## Configuration

Settings of this computer live in `~/.config/engramma/config.toml`. `eng config` shows the value in use for each key. See [Configuration](configuration.md) for the keys and for what lives in the archive instead.

## Reserved names

Workspace names cannot match a command or the reserved targets `shared`, `tools` and `all`.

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

Run `eng check studio --browse` in an interactive terminal to scan and review diagnostics in one screen. Progress and results use the same space below the scope and counts. The list has one row for each workspace and repository, with the ones that need attention first. Use Up and Down to move and `/` to filter by name or status. Press `!` to see only what needs attention. The details show the path, checkout state and next step when available. Press Tab to scroll them. Add `-v` to see checks that passed. Left or Esc closes the report. The compact result stays in the terminal history. Use `--plain`, `--non-interactive` or redirected output for a text report, and `--json` for structured output. `--browse` explicitly enables the terminal report.

### Follow a sync

Run `eng sync studio`. Engramma contacts the remotes and starts from the plan at a glance: one row for each kind of work, with its total and its places. Branch switches, skipped repositories and every problem with its next step are always there.

```text
 Sync plan
   ✚ update     2 repos     studio/catalog-api · studio/storefront
   ▲ switch     1 branch    studio/storefront to main
   ↑ send       2 commits   to GitHub
   ▲ skip       1 repo      studio/web

 Apply sync to studio?  [y] yes · [n] no · [d] details
 > y
```

Answer `y` to apply it, or `d` to open the details: the same screen as in the terminal app, where you can also apply the sync. When it ends, the results have the same form, and `d` opens their details. With `--yes` nothing waits for an answer at the end.

For `eng sync shared`, the short plan and results list actions and problems first, then name up to four changes. `Awaiting confirmation` means you can still cancel. The result distinguishes applied changes, an unchanged computer and a partial failure such as a rejected push. Press `d` to print the full list in the shell. A failed push with a retry option opens the interactive report. During a slow step, watch the phase name and elapsed time. Type answers on the line beginning with `>` and press Enter.

Add `-v`, or set `density = "detailed"`, for the complete text. `--plain`, `progress = "plain"`, a pipe and JSON always have it. It follows the order of execution: receive the archive, apply the shared files when they are part of the sync, update the code, save the archive, send it. The plan also lists what sync leaves alone and how to solve it. The plan names the files that arrive, and the workspaces of the archive left out because they are not on this computer. When both sides changed the same file, it says so and gives the Git command that aligns them: the sync then saves your version here and sends nothing. Without a remote, the archive stays on this computer.

Without a terminal, as with an agent or a scheduled job, the command prints the plan, changes nothing and exits with 1. Add `--yes` to apply it. `--non-interactive` asks nothing and applies nothing by itself; with `--yes` it applies without any question. `--json` follows the same rule: alone it returns the plan with `applied` set to `false` and exits with 1, and with `--yes` it applies and returns the result. If receiving the archive changes the selected repositories or the shared files, an interactive sync shows a new plan and asks again. For `eng setup`, any new archive commit triggers a fresh plan. Setup saves your choices only after you approve the final plan. Cancelling at this point leaves the received archive in place.

Use `--dry-run` to read the plan alone. Choose a repository with `--repo <folder>` or open the scope chooser with `--select`.

During a real workspace sync, the terminal shows the number of repositories that have reached a checkout outcome, the active operations and the longest active fetch or clone. Use `eng app sync` or `eng sync --select` for an interactive report. After the run, open a workspace and repository to review checkout results. **Finished branches** lists the branches deleted at the end. Add `-v` for the checks that passed. Esc closes the report and leaves a compact summary. Use `--plain`, `--non-interactive` or the `progress = plain` setting for a static report.

Press Ctrl+C to stop starting new sync changes. A program download stops at once. Engramma reports changes that already happened, pending repository work and any unconfirmed archive push. An unconfirmed push may have reached the remote. Run `eng check` to compare with the remotes before deciding what to retry.

### Read the log

Check, setup, sync, save and detach store logs in `$XDG_STATE_HOME/engramma/logs/`, defaulting to `~/.local/state/engramma/logs/`. Engramma retains the latest 20 by default. Change the limit with `eng config set logs_keep <count>`.

Run `eng log` to print the latest run or `eng log browse` to pick an earlier run by date, command, scope and outcome where available. In a log, use Up, Down, Page Up or Page Down to scroll and Esc to go back. With `--plain` or redirected output, the latest log goes directly to stdout and history prints one line per run.

In interactive history, select a run to open **Summary**, **Details**, or **Warnings and errors**. Run `eng log browse --ids` to list run IDs, `eng log <id>` to read a specific summary, or `eng log <id> --verbose` for its details. An ID refers to one run in the default local log rotation. When several operations run in the same second, their IDs remain distinct.

For a failed archive push with a recorded destination, **Send recorded commits** in the sync result or **Logs** sends the recorded commits without repeating checkout or staging work. If the archive branch, commits, or push destination changed, press `a` in the app to review the current state. After an interrupted push, refresh references to check delivery before retrying.

The sync log records operation start, duration and outcome, plus the total run time. Parallel operation durations can overlap. Recent logs are readable by their owner and omit URLs and raw Git or installer output. When mise cannot install a program, they keep the last line of its error. See [Configuration](configuration.md).

### JSON output

Commands with `--json` print one JSON document on stdout, for scripts, status lines, and agents. Usage errors and the readable list of problems from a standard check go to stderr. If the agent profile is invalid, `eng check --json` exits with status 1 and reports the error on stderr, leaving stdout empty. Without an archive, `eng list --json` leaves stdout empty, writes the reason to stderr, and exits with status 1. The `version` field changes only when a field is removed or changes meaning.

```bash
eng search "staging" --scope notes --json | jq '.matches[].path'
eng check --json | jq '.results[] | select(.status == "problem")'
eng list --json | jq -r '.workspaces[].repos[] | select(.cloned | not) | .url'
```

| Format | Fields |
|---|---|
| `engramma.check` | `ok` and `exit_status` as for the exit code, `problems`, `results` with `section`, `detail`, `repo`, `status`, `message`, `suggestion` (the readable remediation hint, or null, also when it comes from a private text of the archive) and `solved_by` (`sync`, `repair`, `conflicts` or null). New commits to receive have status `planned`, and `repos` with `section`, `repo`, `status`, and `message` (null when absent) |
| `engramma.search` | `query`, `truncated` and `matches` with `workspace`, `scope`, `path`, `line` and `snippet` |
| `engramma.list` | `workspaces` with `name`, `directory`, `present`, and `repos` with `directory`, `url`, `branch` (`null` for automatic), and `cloned` |
| `engramma.status` | `archive` with `to_save` by area, `to_send`, `to_receive` and `refreshed`, and `repositories` with branch and counts, from local references |
| `engramma.diff` | `files` with `action` (`save`, `send` or `receive`), `path` and `change`. With `--patch`, also their `lines` |
| `engramma.receive` | `outcome` (`current`, `waiting`, `received`, `diverged`, `kept_local_edits`, `unreachable` or `no_remote`), `commits` and `files` |
| `engramma.save`, `engramma.save-preview` | The last new `commit`, or null, every new one in `commits`, and the commits left `to_send`. With `--dry-run`, the `files` to commit |
| `engramma.repair` | `current` and `registered` address, a separate `push` address, and `changed` |
| `engramma.sync-tools` | `applied`, `interrupted`, `next_step` and `results` with the same rows as `engramma.check` |
| `engramma.sync-preview` | `ok`, `exit_status`, `reference_state` (`local` or `refreshed`), `archive_has_upstream`, optional `workspace_path_override`, `shared` with the findings of the shared files, and `workspaces` with `name`, `directory`, `repos` and `findings`. Each repository contains its `name`, `directory` and `checkout_action`. `programs` lists what mise would install, with the same rows as `engramma.check`. |
| `engramma.sync`, with `--yes` | `ok`, `exit_status`, `interrupted`, `error`, `log`, `log_id`, the `shared` findings, completed workspace reports, processed and remaining repository names, archive delivery state, and `programs` with what mise installed. |

`eng sync studio --repo catalog-api --dry-run --json` previews a single checkout. `reference_state` is `refreshed` when the archive remote was contacted, otherwise `local`. The possible checkout actions are `clone`, `update_checkout`, `skip_checkout`, `blocked` and `check_remote`. Workspace findings include planned context changes and diagnostics. The preview can write a log. This format applies to workspace previews. It leaves stdout empty when a usage or preflight error prevents the preview.

`eng sync studio --repo catalog-api --json --yes` updates only that checkout and its local context. The result reports `archive.commit_created` as `false` and `archive.push` as `not_started`. For wider syncs, `archive.push` can be `not_started`, `confirmed`, `failed` or `unconfirmed`. A push failure can leave completed checkout updates and a local archive commit. The `log` field identifies the written run log when available. `log_id` is set in sync results and previews for runs in the default local history.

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
| `eng diff studio --repo catalog-api --patch` | Compare this checkout and its own archive files using local Git references. Omit `--patch` for names and directions only. This text view excludes sibling repositories and workspace-wide files. The archive JSON format remains available without `--repo`. |
| `eng diff studio` | Labels each file to save, send or receive. Unmerged index entries are marked for comparison. Uses the last fetched reference. A push or fast-forward covers the whole archive branch. |
| <code>eng conflicts &lt;ws &#124; shared&gt;</code> | List the files that have one version in the archive and another on this computer, and the settings of [merged files](multi-computer.md#merged-settings) changed on both sides. In a terminal, compare them and choose one, or press Enter to skip. Without a terminal, use `--keep archive` or `--keep computer` with the file. For a merged file this covers all its conflicting settings: add the key to choose one, as in `~/.claude/settings.json:env.EDITOR`. The other settings of that file merge in the same step. Engramma saves both versions and the replaced file first. The backup and the replaced file must share a filesystem. Run sync afterwards to link the file. The former name `eng resolve` still works. |
| `eng note studio "Text"` | Appends text to the workspace’s `docs/notes.md`. Add a repository name before the text for its personal repository note. Use `eng note studio -- --short` to save text beginning with a dash. Send it later with save. |
| `eng changes studio` | Records the current commit on the first review. Later reviews list committed file changes in this workspace since the last review on this computer. |
| `eng search "query"` | Searches instructions, notes, and memory across all workspaces locally. Narrow with `--workspace <ws>`, `--scope all\|instructions\|notes\|memory`, `--limit <n>`, or `--json`. |
| `eng update` | Finds published Engramma releases, including betas, asks before downloading, verifies the package checksum and shows the intervening changelog entries. A clean installation clone on main fast-forwards to the verified tag. A pristine extracted package switches in place and retains the previous installation alongside it. |

Archive commits made by save or sync scan the selected staged files for private key headers (PEM, OpenSSH, PGP), recognized GitHub, GitLab, AWS, Google/GCP, OpenAI, Anthropic, Stripe and Slack credential formats, database connection URLs with embedded passwords, JWTs and `Authorization: Bearer` headers. A match stops the commit and prints the path and Git blob ID. For a verified false positive, set `ENGRAMMA_ALLOW_SECRET_BLOB` to that exact ID for the command. Changing the content changes its ID.

During interactive repository syncs in Windows Terminal or Ghostty, the native terminal progress indicator follows the completed repository count.
