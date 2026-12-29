# Configuration

Engramma reads settings from two places. What every computer shares lives in the archive and travels with Git. What depends on one computer lives in `~/.config/engramma/`, or under `$XDG_CONFIG_HOME` when it is set.

## Where settings live

| Place | Files | Content |
|---|---|---|
| Archive | `engramma.toml` | Linked and merged files, required programs, integrations, and the agents proposed to a new computer. See [Archive format](archive-format.md#engrammatoml). |
| Archive | `workspaces/<ws>/workspace.toml` | Repositories of a workspace and its directory under the workspaces root. |
| Archive | `engramma.toml`, table `[settings]` | Settings shared by every computer. |
| This computer | `config.toml` | The settings of this computer. They win over the shared ones. |
| This computer | `archive` | Path of the archive, written by `eng init` and `eng setup`. |
| This computer | `paths` | Workspace directories chosen with `eng sync <ws> --path`. |
| This computer | `agent-profiles/` | Agents and Claude memory chosen on this computer. They replace `[agents]` of `engramma.toml`. |
| This computer | `integration-profiles/` | Integrations of the archive active on this computer, chosen with `eng setup --integrations`. Without it every integration is active. |

The archive path cannot live in the archive: Engramma reads it to find the archive.

## Settings

A setting has the first value found in this order:

1. The option of a command, such as `--color`.
2. The `ENGRAMMA_` variable in the shell.
3. The value of this computer, in `~/.config/engramma/config.toml`.
4. The shared value, in `[settings]` of `engramma.toml` in the archive.
5. The default.

A shared value reaches the other computers with `eng sync`. Each one can still have its own.

`eng setup` creates the file when it is missing, with every key commented out at its default and a line on what it does.

```toml
threads = 3                      # repos cloned or updated at the same time
parallel = true                  # false updates one repo at a time
icons = "auto"                   # auto, nerd, unicode or ascii
theme = "auto"                   # auto, mocha, light or basic
color = "auto"                   # auto, always or never
density = "compact"              # compact or detailed (as -v)
width = 100                      # maximum width of the output lines
progress = "live"                # interactive reports or plain lines
layout = "auto"                  # dashboard columns
courier = false                  # optional animated archive delivery indicator
prune = "ask"                    # ask or never, for finished branches
fetch_timeout = 20               # seconds to wait for the archive remote
default_agents = "archive"       # agents without a choice on this computer
session_start = "off"            # Claude Code hook: off, check or update
workspaces_root = "~/workspace"  # where workspace directories are created
logs_keep = 20                   # run logs kept
context_budget_bytes = 32768     # warning threshold for combined agent instructions
```

| Key | Default | Values | Effect |
|---|---|---|---|
| `threads` | `3` | a number from 1 | Repositories cloned or updated at the same time. `eng sync --jobs` overrides it for one run. |
| `parallel` | `true` | `true`, `false` | `false` updates one repository at a time. |
| `icons` | `auto` | `auto`, `nerd`, `unicode`, `ascii` | Result symbols. `auto` uses `unicode` in a terminal and `ascii` in pipes and logs. `nerd` needs a Nerd Font. |
| `layout` | `auto` | `auto`, `compact`, `split`, `triple` | Choose dashboard columns. Auto shows the tree, changes and preview together at 140 columns and 18 rows. Triple allows this from 110 columns. Split uses two panes from 76 columns. Narrower windows use one pane at a time. |
| `courier` | `false` | `true`, `false` | Animate a small courier during an interactive archive push. It reports delivery when Git confirms the branch. Plain output, pipes and non-animated terminals omit it. |
| `theme` | `auto` | `auto`, `mocha`, `light`, `basic` | Colors. `auto` uses `mocha` on truecolor terminals and `basic` elsewhere. Use `light` for a light terminal background. |
| `color` | `auto` | `auto`, `always`, `never` | Colors. `auto` uses them only in a terminal. `--color` for one run wins, then `ENGRAMMA_COLOR`, then `FORCE_COLOR` or `CLICOLOR_FORCE` (always) and `NO_COLOR` (never), then this setting. `--plain` and `--json` mean `never` unless `--color` is given. |
| `density` | `compact` | `compact`, `detailed` | `detailed` shows every check and the labelled results, as `-v` does on every run. |
| `width` | `100` | a number from 40 to 999 | Maximum width of the output lines. A narrower terminal still sets the width. |
| `progress` | `live` | `live`, `plain` | `live` shows progress and navigable reports in terminal check and workspace sync. `plain` keeps the text report in the terminal. |
| `prune` | `ask` | `ask`, `never` | `ask`: at the end, sync asks once whether to delete the finished branches of every repository. `never`: it only lists them; `eng sync --prune` still deletes them. |
| `fetch_timeout` | `20` | seconds, from 1 | How long to wait for the archive remote. At the start of a Claude session the wait is at most 8 seconds. |
| `default_agents` | `archive` | `archive`, `none`, or `claude`, `codex`, `copilot` separated by commas | Agents of a computer without its own choice (`eng setup --agents`), proposed by setup too. `archive` uses `[agents]` of `engramma.toml`. Claude memory sync follows the archive defaults when Claude is in the list. |
| `session_start` | `off` | `off`, `check`, `update` | The Claude Code hook that runs when a session starts or resumes on this computer. `check` fetches the archive and tells Claude what is new or unsaved, without changing files. `update` also fast-forwards the archive and merges the shared files. `off` means no hook, and removes an existing one. `eng config set` and `eng config unset` add or remove the hook at once. See [Update at Claude session start](multi-computer.md#update-at-claude-session-start). |
| `workspaces_root` | `~/workspace` | an absolute path or one starting with `~/` | Directory under which workspaces are created. `eng new <ws> <directory>` takes a path relative to it. |
| `logs_keep` | `20` | a number from 1 | Run logs kept in `~/.local/state/engramma/logs/`. |
| `context_budget_bytes` | `32768` | bytes, from 1 | Warning threshold in `eng check` for combined shared, workspace, and repository instructions per enabled agent, imported files included (Codex uses `project_doc_max_bytes` from `~/.codex/config.toml`). |

`threads`, `icons`, `width`, `layout`, `session_start` and `default_agents` belong to each computer and cannot be shared. The archive has its own [list of agents](archive-format.md) for new computers.

Every key has an environment variable, `ENGRAMMA_` and the key in capitals, that overrides it for one shell or one command: `ENGRAMMA_THREADS=1 eng sync`, `ENGRAMMA_ICONS=ascii eng check`.

## Change the settings

Engramma prepares local settings and notes in a temporary file beside the destination. It preserves existing permissions and checks for concurrent edits before replacing the file. If publication fails, review the current file before retrying.

| Command | Result |
|---|---|
| `eng config set <key> <value>` | Write the value on the line of the key, keeping its comment. An invalid value is refused with the values expected. |
| `eng config unset <key>` | Comment the key out again: the shared value or the default applies. |
| `eng config set <key> <value> --shared` | Write the value for every computer in the archive. `eng sync shared` sends it. |
| `eng config unset <key> --shared` | Stop sharing the value. |
| `eng config get <key>` | Print the value in use. |
| `eng config edit` | Open the file in `$VISUAL` or `$EDITOR`, then report the lines that are not valid. |
| `eng config path` | Print where the file is. |

`set` and `unset` write a new copy of the file and then replace it, so an interruption leaves the previous file intact. When an `ENGRAMMA_` variable overrides the key in the current shell, they say so.

## Check the settings

`eng config` lists every key with the value in use, where it comes from, and what it does. It works before an archive exists. Add `--all` to see the selected archive, active agents and integrations, and saved workspace paths for that archive. The command only reads the configuration.

Paths may contain spaces. Keep the whole value on one line in the settings file and quote it when passing it to the shell, for example `eng config set workspaces_root "~/Project Files"`. A comment after a value stays with it. A file that is not valid TOML is reported with its line and never rewritten.

```text
 configuration  ~/.config/engramma/config.toml
   threads          4              this computer  repos cloned or updated at the same time
   parallel         true           default        false updates one repo at a time
   icons            nerd           ENGRAMMA_ICONS symbols of the results; auto: unicode in a terminal, ascii elsewhere
   theme            light          shared         colors; auto: mocha on truecolor terminals, basic elsewhere
   courier          false          default        show the archive courier during interactive pushes
   layout           auto           default        dashboard columns for navigation, changes and preview
   workspaces_root  ~/workspace    default        where the directories of the workspaces are created
   logs_keep        20             default        how many run logs are kept
```

An unknown key or an invalid value leaves the next value of the order in use. `eng config` lists the problem under the table. `eng check`, `eng setup` and `eng sync shared` report it as a warning in the section about this computer.
