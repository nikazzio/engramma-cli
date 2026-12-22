# Configuration

Engramma reads settings from two places. What is the same on every computer lives in the archive and travels with Git. What depends on one computer lives in `~/.config/engramma/`, or under `$XDG_CONFIG_HOME` when it is set.

## Where settings live

| Place | Files | Content |
|---|---|---|
| Archive | `global/links.txt`, `global/requires.txt`, `global/integrations.txt` | Linked and merged files, required programs, agent integrations. See [Archive format](archive-format.md). |
| Archive | `global/agents-defaults.txt` | Agents and Claude memory proposed to a new computer. |
| Archive | `workspaces/<ws>/repos.txt`, `location.txt` | Repositories of a workspace and its directory under the workspaces root. |
| This computer | `config` | The settings below. |
| This computer | `archive` | Path of the archive, written by `eng init` and `eng setup`. |
| This computer | `paths` | Workspace directories chosen with `eng sync <ws> --path`. |
| This computer | `agent-profiles/` | Agents and Claude memory chosen on this computer. They replace `agents-defaults.txt`. |
| This computer | `integration-profiles/` | Integrations of the archive active on this computer, chosen with `eng setup --integrations`. Without it every integration is active. |

The archive path cannot live in the archive: Engramma reads it to find the archive.

## Settings file

`~/.config/engramma/config` has one `key = value` per line. `#` starts a comment. A missing file or key means the default. `eng setup` creates the file when it is missing, with every key commented out at its default and a line on what it does.

```ini
threads = 3                    # repos cloned or updated at the same time
parallel = true                # false updates one repo at a time
icons = auto                   # auto, nerd, unicode or ascii
theme = auto                   # auto, mocha, light or basic
color = auto                   # auto, always or never
density = compact              # compact or detailed (as -v)
width = 100                    # maximum width of the output lines
progress = live                # interactive reports or plain lines
courier = false                # optional animated archive delivery indicator
prune = ask                    # ask or never, for finished branches
fetch_timeout = 20             # seconds to wait for the archive remote
default_agents = archive       # agents without a choice on this computer
session_start = manual         # Claude Code hook: manual, off, check or update
workspaces_root = ~/workspace  # where workspace directories are created
logs_keep = 20                 # run logs kept
context_budget_bytes = 32768   # warning threshold for combined agent instructions
```

| Key | Default | Values | Effect |
|---|---|---|---|
| `threads` | `3` | a number from 1 | Repositories cloned or updated at the same time. `eng sync --jobs` overrides it for one run. |
| `parallel` | `true` | `true`, `false` | `false` updates one repository at a time. |
| `icons` | `auto` | `auto`, `nerd`, `unicode`, `ascii` | Result symbols. `auto` uses `unicode` in a terminal and `ascii` in pipes and logs. `nerd` needs a Nerd Font. |
| `courier` | `false` | `true`, `false` | Animate a small courier during an interactive archive push. It reports delivery when Git confirms the branch. Plain output, pipes and non-animated terminals omit it. |
| `theme` | `auto` | `auto`, `mocha`, `light`, `basic` | Colors. `auto` uses `mocha` on truecolor terminals and `basic` elsewhere. Use `light` for a light terminal background. |
| `color` | `auto` | `auto`, `always`, `never` | Colors. `auto` uses them only in a terminal. `--color` for one run wins, then `ENGRAMMA_COLOR`, then `FORCE_COLOR` or `CLICOLOR_FORCE` (always) and `NO_COLOR` (never), then this setting. `--plain` and `--json` mean `never` unless `--color` is given. |
| `density` | `compact` | `compact`, `detailed` | `detailed` shows every check and the labelled results, as `-v` does on every run. |
| `width` | `100` | a number from 40 to 999 | Maximum width of the output lines. A narrower terminal still sets the width. |
| `progress` | `live` | `live`, `plain` | `live` shows progress and navigable reports in terminal check and workspace sync. `plain` keeps the text report in the terminal. |
| `prune` | `ask` | `ask`, `never` | `ask`: at the end of a workspace, sync asks whether to delete the finished branches. `never`: it only lists them; `eng sync --prune` still deletes them. |
| `fetch_timeout` | `20` | seconds, from 1 | How long to wait for the archive remote. At the start of a Claude session the wait is at most 8 seconds. |
| `default_agents` | `archive` | `archive`, `none`, or `claude`, `codex`, `copilot` separated by commas | Agents of a computer without its own choice (`eng setup --agents`), proposed by the wizard too. `archive` uses `global/agents-defaults.txt`. Claude memory sync follows the archive defaults when Claude is in the list. |
| `session_start` | `manual` | `manual`, `off`, `check`, `update` | The Claude Code hook that runs when a session starts or resumes on this computer. `check` fetches the archive and tells Claude what is new or unsaved, without changing files. `update` also fast-forwards the archive and merges the shared settings. `off` removes the hook. `manual` leaves the hook as it is, and a hook added by hand works as `update`. `eng config set` adds or removes the hook at once. See [Update at Claude session start](multi-computer.md#update-at-claude-session-start). |
| `workspaces_root` | `~/workspace` | an absolute path or one starting with `~/` | Directory under which workspaces are created. `eng new <ws> <directory>` takes a path relative to it. |
| `logs_keep` | `20` | a number from 1 | Run logs kept in `~/.local/state/engramma/logs/`. |
| `context_budget_bytes` | `32768` | bytes, from 1 | Warning threshold in `eng check` for combined global, workspace, and repository instructions per enabled agent, imported files included (Codex uses `project_doc_max_bytes` from `~/.codex/config.toml`). |

Every key has an environment variable, `ENGRAMMA_` and the key in capitals, that overrides it for one shell or one command: `ENGRAMMA_THREADS=1 eng sync`, `ENGRAMMA_ICONS=ascii eng check`.

## Change the settings

Engramma prepares local settings and notes in a temporary file beside the destination. It preserves existing permissions and checks for concurrent edits before replacing the file. If publication fails, review the current file before retrying.

| Command | Result |
|---|---|
| `eng config set <key> <value>` | Write the value on the line of the key, keeping its comment. An invalid value is refused with the values expected. |
| `eng config unset <key>` | Comment the key out again: the default applies. |
| `eng config get <key>` | Print the value in use, from the variable, the file or the default. |
| `eng config edit` | Open the file in `$VISUAL` or `$EDITOR`, then report the lines that are not valid. |
| `eng config path` | Print where the file is. |

`set` and `unset` write a new copy of the file and then replace it, so an interruption leaves the previous file intact. When an `ENGRAMMA_` variable overrides the key in the current shell, they say so.

## Check the settings

`eng config` lists every key with the value in use, where it comes from, and what it does. It works before an archive exists. Add `--all` to see the selected archive, active agents and integrations, and saved workspace paths for that archive. The command only reads the configuration.

Paths may contain spaces. Keep the whole value on one line in the settings file and quote it when passing it to the shell, for example `eng config set workspaces_root "~/Project Files"`. The settings file keeps the text after `#` as a comment.

```text
 configuration  ~/.config/engramma/config
   threads          4              file           repos cloned or updated at the same time
   parallel         true           default        false updates one repo at a time
   icons            nerd           ENGRAMMA_ICONS symbols of the results; auto: unicode in a terminal, ascii elsewhere
   theme            auto           default        colors; auto: mocha on truecolor terminals, basic elsewhere
   courier          false          default        show the archive courier during interactive pushes
   workspaces_root  ~/workspace    default        where the directories of the workspaces are created
   logs_keep        20             default        how many run logs are kept
```

A variable wins over the file, and the file wins over the default. An unknown key or an invalid value falls back to the default. `eng config` lists the problem under the table. `eng check`, `eng setup` and `eng sync global` report it as a warning in the section about this computer.
