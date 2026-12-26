# Archive format

An archive is the root of a private Git repository with a `workspaces/` directory and an `engramma.toml` file.

```text
archive/
├── engramma.toml    what every computer shares
├── workspaces/      one directory per workspace, each with its workspace.toml
├── shared/          files linked or merged on each computer
└── skills/          shared agent skills
```

## Format version

`engramma.toml` declares the format of the archive, such as `format = 1`. Before it reads or receives an archive, Engramma compares it with the formats it knows. With a newer one, on this computer or already seen on the remote, every command stops, changes nothing and asks for `eng update`. The Claude Code session start does the same.

An archive without `engramma.toml` has an earlier format and must be converted. Every command stops there too, except `eng receive`, which can bring the archive converted on another computer.

## The two TOML files

Both files use [TOML](https://toml.io). Comments, blank lines and the order of the entries are yours: a command that changes a file keeps them.

- A file with invalid TOML, a value of the wrong type, a repeated key or an unsafe value is refused as a whole. The message has the file, the line and the key, never the value.
- A wrong `engramma.toml` stops every command except `eng receive`, which can bring the correction.
- A wrong `workspace.toml` concerns its workspace alone. `eng check` reports it, the terminal app shows the workspace as **Needs attention**, and a complete sync goes on with the others and ends with an error.
- An unknown key has no effect. `eng check` reports it with its file and line.

## engramma.toml

```toml
format = 1
ignored_skills = ["pdf-tools"]

[settings]
theme = "light"

[agents]
default = ["claude", "codex"]
claude_memory = true

[[links]]
file = "claude/settings.json"
to = "${CLAUDE_HOME}/settings.json"
merge = true

[[links]]
file = "boost/config.toml"
to = "${XDG_CONFIG_HOME}/boost/config.toml"
integration = "boost"

[requires]
docker = "sudo apt install docker.io"
netlify = { install = "npm install -g netlify-cli", optional = true }

[integrations]
boost = { hooks = "boost-hook", install = "curl -fsSL https://boost.example/install.sh | bash" }

[codex.plugins]
"plugin@team" = "git@example.com:team/plugins.git"

[codex.skills]
sample = { install = "npx sample-skill", note = "then restart Codex" }

[codex.paths]
"~/.codex/component" = { install = "npx component", note = "approve its hook" }
```

Only `format` is required.

| Key | Purpose |
|---|---|
| `ignored_skills` | Skills installed outside Engramma, left out of the unversioned-skill check. See [Agents](agents.md#skills). |
| `[settings]` | Settings shared by every computer. See [Configuration](configuration.md#settings). |
| `[agents]` | Choice for a computer that has not made its own. `default` lists `claude`, `codex` and `copilot`, or is `[]` for none. `claude_memory` is `false` unless you turn it on, and needs `claude` in the list. A new archive starts with none. |
| `[[links]]` | One table for each file of `shared/` used from another place. See [Shared links and merge](#shared-links-and-merge). |
| `[requires]` | Programs that mise does not install: the value says how to install them, `""` when unknown. See [Tools](tools.md#programs-outside-mise). |
| `[integrations]` | Agent integrations in use. `hooks` and `install` are optional, so `boost = {}` is enough. See [Agents](agents.md#integrations). |
| `[codex.plugins]`, `[codex.skills]`, `[codex.paths]` | What Codex needs on each computer. See [Agents](agents.md#codex). |

## workspace.toml

```toml
location = "clients/studio"
claude_memory = false
hosts = ["localhost.studio.test"]

[repos]
catalog-api = "https://example.com/team/catalog-api.git"
web = { url = "git@example.com:team/web.git", branch = "main", exclude = ["*.log"] }

[requires]
php = "legacy site"
node = { note = "build", optional = true }
```

| Key | Purpose |
|---|---|
| `location` | Directory relative to the workspaces root (`~/workspace` by default), without spaces. By default the name of the workspace. |
| `claude_memory` | `false` leaves out the Claude memory of the workspace directory. By default `true`. |
| `hosts` | Hostnames to check against the hosts file |
| `[repos]` | Repositories: the folder and its Git address. With a table, `branch` is the main branch and `exclude` lists patterns for Git’s local excludes. |
| `[requires]` | Commands that the workspace needs. The text says why. See [Tools](tools.md#programs-outside-mise). |

Every key is optional, but the file must exist: a workspace without it needs attention like one with a wrong file. `eng new` creates it and `eng add` adds a repository to it.

## Workspaces

| Path under `workspaces/<ws>/` | Purpose |
|---|---|
| `workspace.toml` | Location, repositories and requirements. See [workspace.toml](#workspacetoml). |
| `AGENTS.md` | Workspace instructions for the selected agents |
| `.claude/` | Claude settings and instructions, often an import of `../AGENTS.md` |
| `docs/` | Workspace notes |
| `mise.toml` | Tool versions. See [Tools](tools.md). |
| `repo-notes/<repo>.md` | Personal repository notes, imported by Claude through `CLAUDE.local.md` |
| `repo-files/<repo>/<file>` | Personal files linked into the repository |
| `skills/<repo>/<skill>/` | Repository skills, linked into `.agents/skills/` and also `.claude/skills/` when Claude is enabled. A whole directory supplied by `repo-files` takes precedence over nested links. |
| `memory/_workspace/` | Claude memory for the workspace directory |
| `memory/<repo>/` | Claude memory for a repository |
| `README.md` | A description for you |

Use `[a-z0-9][a-z0-9._-]*` for a workspace name and avoid [reserved names](commands.md#reserved-names). Repository folders use letters, digits, `.`, `_` and `-`, without `-` at the start. Integration names use `[a-z0-9][a-z0-9-]*`. The names `.claude`, `docs`, `AGENTS.md`, `mise.toml`, `.git`, and `_workspace` are reserved. Skill names use `[a-z0-9][a-z0-9-]*`. If a repository entry omits the branch, Engramma uses `develop` when available, then `main`. Specify any other branch explicitly.

Engramma resolves a workspace directory in this order. It uses `--path`, then the saved workstation path, then `<root>/<location>`, and finally `<root>/<ws>`. The root is `workspaces_root` in the [configuration](configuration.md), `~/workspace` by default.

### Destination checks

After receiving the archive, sync validates the `workspace.toml` files and checks that each existing checkout, including a worktree, has the expected origin. Git URL rewrites and local paths that resolve to the same remote are accepted. Check and dry-run perform the comparison locally. A checkout with an unexpected origin is skipped, and the other repositories are updated.

Workspaces can be nested or share a directory when their managed destinations are distinct. If two workspaces claim the same checkout, instructions, notes, or memory, Engramma reports the path and owners before changing the selected projects. This includes owners outside the selection.

To give one workspace exclusive ownership of a shared folder’s Claude memory, set `claude_memory = false` in the `workspace.toml` of the others. Repository memories remain available. Detach any existing links from the previous owner before changing ownership.

## Workstation configuration

| Path under `shared/` | Purpose |
|---|---|
| `AGENTS.md` | General Codex and Copilot instructions. Declare an appropriate link to use them in Claude. |
| `mise/config.toml` | Workstation tool versions |
| `claude/CLAUDE.md`, `claude/settings.json` | Claude instructions and settings |

### Shared links and merge

```toml
[[links]]
file = "claude/CLAUDE.md"
to = "${CLAUDE_HOME}/CLAUDE.md"

[[links]]
file = "claude/settings.json"
to = "${CLAUDE_HOME}/settings.json"
merge = true

[[links]]
file = "mise/config.toml"
to = "${XDG_CONFIG_HOME}/mise/conf.d/engramma.toml"
```

`file` is a path inside `shared/`. With `integration`, the file is linked only on computers where that integration is active. See [Integrations per computer](agents.md#integrations-per-computer).

Supported placeholders are `${HOME}`, `${CLAUDE_HOME}`, `${CODEX_HOME}`, `${COPILOT_HOME}`, and `${XDG_CONFIG_HOME}`. `merge = true` keeps a local JSON copy and merges it in both directions. See [Merged settings](multi-computer.md#merged-settings).

To move a linked file on every computer, change its `to` in `engramma.toml` and commit. `eng sync shared` creates the new link and removes the old one. It removes only a link that still points to that file of the archive.

To stop sharing a linked file, delete it from `shared/` and its entry from `engramma.toml`, then commit. On every computer that had it linked, the session start hook, `eng setup` and `eng sync` (also of a single workspace) replace the link with an independent copy of its last version, so the computer keeps working as before. After a plain `git pull`, `eng check` reports the link that points to nothing and `eng sync shared` keeps the copy.

## Skills

Put a shared skill in `skills/<skill>/SKILL.md` and repository-specific skills under the corresponding workspace. List external skills in `ignored_skills` to omit them from the unversioned-skill check. See [Agents](agents.md#skills).
