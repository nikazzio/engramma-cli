# Archive format

An archive is the root of a private Git repository with a `workspaces/` directory.

```text
archive/
├── engramma.toml    format of the archive
├── workspaces/       one directory per workspace
├── shared/           workstation configuration
├── skills/           shared agent skills
└── skills-ignore.txt skills installed outside Engramma
```

## Format version

`engramma.toml` declares the format of the archive, such as `format = 1`. Before it reads or receives an archive, Engramma compares it with the formats it knows. With a newer one, on this computer or already seen on the remote, every command stops, changes nothing and asks for `eng update`. The Claude Code session start does the same. An archive without the file has the first format.

## Manifest syntax

Use one record per line with space-separated fields. Blank lines and lines starting with `#` are ignored. A trailing `#` begins a comment. Some manifests use that comment as an installation hint.

## Workspaces

| Path under `workspaces/<ws>/` | Purpose |
|---|---|
| `repos.txt` | A line for each repository in the form `<folder> <git-url> [default-branch]` |
| `location.txt` | A directory relative to the workspaces root (`~/workspace` by default), such as `clients/studio` |
| `AGENTS.md` | Workspace instructions for the selected agents |
| `.claude/` | Claude settings and instructions, often an import of `../AGENTS.md` |
| `docs/` | Workspace notes |
| `mise.toml`, `requires.txt` | Tool versions and required commands. See [Tools](tools.md). |
| `hosts.txt` | One hostname per line to check against the hosts file |
| `excludes.txt` | `<repo> <pattern>` entries for Git’s local excludes |
| `repo-notes/<repo>.md` | Personal repository notes, imported by Claude through `CLAUDE.local.md` |
| `repo-files/<repo>/<file>` | Personal files linked into the repository |
| `skills/<repo>/<skill>/` | Repository skills, linked into `.agents/skills/` and also `.claude/skills/` when Claude is enabled. A whole directory supplied by `repo-files` takes precedence over nested links. |
| `workspace-memory.txt` | `on` (default) or `off` for memory linked at the workspace root |
| `memory/_workspace/` | Claude memory for the workspace directory |
| `memory/<repo>/` | Claude memory for a repository |
| `README.md` | A description for you |

Use `[a-z0-9][a-z0-9._-]*` for a workspace name and avoid [reserved names](commands.md#reserved-names). Repository folders are single path components. The names `.claude`, `docs`, `AGENTS.md`, `mise.toml`, `.git`, and `_workspace` are reserved. Skill names use `[a-z0-9][a-z0-9-]*`. If a repository entry omits the branch, Engramma uses `develop` when available, then `main`. Specify any other branch explicitly.

Engramma resolves a workspace directory in this order. It uses `--path`, then the saved workstation path, then `<root>/<location.txt>`, and finally `<root>/<ws>`. The root is `workspaces_root` in the [configuration](configuration.md), `~/workspace` by default.

### Destination checks

After receiving the archive, sync validates the manifests and checks that each existing checkout, including a worktree, has the expected origin. Git URL rewrites and local paths that resolve to the same remote are accepted. Check and dry-run perform the comparison locally. A checkout with an unexpected origin is skipped, and the other repositories are updated.

Workspaces can be nested or share a directory when their managed destinations are distinct. If two workspaces claim the same checkout, instructions, notes, or memory, Engramma reports the path and owners before changing the selected projects. This includes owners outside the selection.

To give one workspace exclusive ownership of a shared folder’s Claude memory, set `workspace-memory.txt` to `off` in the other workspaces. Repository memories remain available. Detach any existing links from the previous owner before changing ownership.

## Workstation configuration

| Path under `shared/` | Purpose |
|---|---|
| `agents-defaults.txt` | Initial agent choices for new workstations. A new archive starts with `none off`. |
| `AGENTS.md` | General Codex and Copilot instructions. Declare an appropriate link to use them in Claude. |
| `links.txt` | `<source> <destination> [merge]` records for links or JSON merges |
| `requires.txt` | `<command> [optional] # installation hint` |
| `integrations.txt` | Active integrations, their `hooks=` text and installation hints |
| `mise/config.toml` | Workstation tool versions |
| `claude/CLAUDE.md`, `claude/settings.json` | Claude instructions and settings |
| `codex/plugins.txt` | Codex plugin, skill, and path declarations |

### Shared links and merge

```text
claude/CLAUDE.md      ${CLAUDE_HOME}/CLAUDE.md
claude/settings.json  ${CLAUDE_HOME}/settings.json  merge
mise/config.toml      ${XDG_CONFIG_HOME}/mise/conf.d/engramma.toml
```

An entry can end with `@<integration>`, after `merge` if present: the file is linked only on computers where that integration is active. See [Integrations per computer](agents.md#integrations-per-computer).

Supported placeholders are `${HOME}`, `${CLAUDE_HOME}`, `${CODEX_HOME}`, `${COPILOT_HOME}`, and `${XDG_CONFIG_HOME}`. The `merge` mode keeps a local JSON copy and merges it in both directions. See [Merged settings](multi-computer.md#merged-settings).

To move a linked file on every computer, change its destination in `links.txt` and commit. `eng sync shared` creates the new link and removes the old one. It removes only a link that still points to that file of the archive.

To stop sharing a linked file, delete it from `shared/` and its entry from `links.txt`, then commit. On every computer that had it linked, the session start hook, `eng setup` and `eng sync` (also of a single workspace) replace the link with an independent copy of its last version, so the computer keeps working as before. After a plain `git pull`, `eng check` reports the link that points to nothing and `eng sync shared` keeps the copy.

## Skills

Put a shared skill in `skills/<skill>/SKILL.md` and repository-specific skills under the corresponding workspace. List external skills in `skills-ignore.txt`, one name per line, to omit them from the unversioned-skill check. See [Agents](agents.md#skills).
