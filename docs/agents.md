# Agents

## Select agents for this workstation

```bash
eng setup --agents codex,copilot --dry-run
eng setup --agents codex,copilot
eng agents
```

Select one or more agents, or use `none`. The selection applies to this archive on this workstation. New archives start with agents and Claude memory disabled. An archive without the `[agents]` table uses Claude with its memory.

Enable Claude memory with `eng setup --agents claude --claude-memory on`. To stop syncing it, run `eng setup --claude-memory off`. Managed memory links become independent copies. New memory changes are excluded from local commits by `sync` and `save` while memory sync is off. Existing Git commits can still contain memory and can be pushed later.

Disabling an agent converts its managed links to local copies. Team instructions and shared project skills stay available.

## Where the archive is

Setup and `eng sync shared` tell every active agent where the archive is on this computer, and to search it for an unfamiliar project, client or library before asking you. A session in one workspace can then use what you wrote in another.

| Agent | File with the rule |
|---|---|
| Claude Code | `~/.claude/rules/engramma.md` |
| Codex | `~/.codex/AGENTS.md`, after the shared rules |
| GitHub Copilot CLI | `~/.copilot/copilot-instructions.md`, after the shared rules |

The path belongs to this computer, so these files stay out of the archive. Engramma leaves a file written by hand untouched and reports it. If `~/.claude` or its `rules` directory is linked to the archive, it does not write the rule there.

## Automated verification

| Agent | Checks with sample data |
|---|---|
| Claude Code | Installation, links, and round-trip transport of memory files |
| Codex | Configuration, instructions, and skill placement |
| GitHub Copilot CLI | Configuration, instructions, and skill placement |

For the native session checks, see [Claude Code verification](development.md#optional-native-memory-verification) and [Codex and Copilot verification](development.md#optional-native-codex-and-copilot-checks).

## Claude Code

| Context | Archive location | Workstation location |
|---|---|---|
| General instructions | `shared/claude/CLAUDE.md` | `~/.claude/CLAUDE.md` |
| Workspace rules | `workspaces/<ws>/AGENTS.md` | When Claude is enabled and `.claude/CLAUDE.md` imports `@../AGENTS.md`, sync also links the rules directly as workspace `CLAUDE.local.md`. Claude can skip relative imports across symlinks. Existing personal files stay untouched. |
| Team rules | The team’s repository | Sync and detach preserve paths tracked in the index or the current commit, including staged deletions. |
| Personal repository notes | `repo-notes/<repo>.md` | `CLAUDE.local.md` imports the personal note. |
| Automatic memory | `memory/_workspace/` and `memory/<repo>/` | Claude’s local memory directory when sync is enabled. |

Claude Code loads applicable instructions from the launch directory and its ancestors. Use `/memory` to confirm which files and memory directory a session uses. External imports can require approval. Claude loads up to the first 200 lines or 25 KB of the memory index at startup. `eng check` warns when any workspace or repository `MEMORY.md` exceeds those limits, when a `MEMORY.md` does not list a memory beside it, when combined global, workspace, and repository instructions exceed `context_budget_bytes` (32 KB by default; Codex uses `project_doc_max_bytes`), when workspace or repository instruction files (`AGENTS.md`, `CLAUDE.md`, `CLAUDE.local.md`) contain broken `@import` or `docs/` references, or when `AGENTS.md` coexists with `CLAUDE.md` or `CLAUDE.local.md` without importing it. The size includes imported files as each agent loads them: every import for Claude, imports inside the repository for Copilot, none for Codex.

Claude Code 2.1.277 and newer can read `AGENTS.md` directly. With its default Project instructions setting, it does not when the repository also has `CLAUDE.md` or `CLAUDE.local.md`. When a repository has `AGENTS.md` and no `CLAUDE.md`, the `CLAUDE.local.md` written by sync imports `@AGENTS.md` before the personal note, so Claude reads both with any setting. Codex and Copilot read `AGENTS.md` whether or not `CLAUDE.local.md` exists. In an isolated startup check with Claude Code 2.1.355, a linked Git worktree used the main checkout’s memory directory. Setting `autoMemoryDirectory` in the user settings redirected Claude to the configured path. Engramma only manages default project memory directories. With Claude memory sync enabled, a full `eng check` warns about this user setting without printing its value. Use `/memory` to verify the effective location before relying on sync. [Claude Code memory reference](https://code.claude.com/docs/en/memory)

A new Git worktree contains only versioned files, so the personal note, personal files and repository skills are missing there. Sync lists them in a local `.worktreeinclude` in each repository, excluded from Git. Claude Code copies the listed files into the worktrees it creates, and other tools that read `.worktreeinclude` can do the same. A `.worktreeinclude` versioned by the team, one with other content, or one edited by hand stays untouched; check reports a hand-edited list. File names that Git patterns read as syntax, such as a leading `#` or a `*`, are not listed. Worktrees created with `git worktree add` do not receive the files. [Claude Code worktrees](https://code.claude.com/docs/en/worktrees)

If `claude` is declared under `[requires]` in `engramma.toml` and installed, setup registers configured marketplaces and installs missing general plugins. Marketplace entries and enabled plugins come from `shared/claude/settings.json`. Claude applies workspace or repository settings when you start it there.

## Codex

Engramma can write general rules to `~/.codex/AGENTS.md` from `shared/AGENTS.md` or the archive’s Claude rules. It preserves instructions written by hand. It links shared skills under `~/.agents/skills/`, configures `CLAUDE.md` as a fallback, disables `shell_snapshot`, and installs declared plugins. The project context points to the workspace rules and personal notes.

```toml
# engramma.toml
[codex.plugins]
"plugin@team" = "git@example.com:team/plugins.git"

[codex.skills]
sample = { install = "npx sample-skill", note = "then restart Codex" }

[codex.paths]
"~/.codex/component" = { install = "npx component", note = "approve its hook" }
```

A plugin has the address of its marketplace, or `""` when the marketplace is already registered.

Setup installs missing plugins. It reads the installed ones per declared marketplace; if Codex does not answer, it reports the state as unknown and installs nothing. For a missing skill or path, an interactive setup shows the command and runs it only after confirmation. Elsewhere the command is suggested. The note is shown, never run. Both stay out of JSON output and logs.

Engramma checks instruction files against the top-level `project_doc_max_bytes` setting in Codex’s `config.toml`. The default is 32 KB. If Codex returns an incomplete marketplace or plugin list, setup reports the problem and skips plugin installation.

## Copilot CLI

Engramma creates personal instructions from `shared/AGENTS.md` or general rules already in the archive. It preserves hand-written Copilot instructions and links shared skills into the personal Copilot directory. The project context points to workspace rules and personal notes. The team’s tracked rules and skills remain in use.

GitHub manages Copilot Memory by account and repository. Use `/memory` in an interactive session to check its status. [Instructions](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-custom-instructions) · [Skills](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-skills) · [Copilot Memory](https://docs.github.com/en/copilot/how-tos/use-copilot-agents/copilot-memory/manage-for-yourself)

## Skills

| Scope | Archive location | Linked location |
|---|---|---|
| Shared | `skills/<skill>/SKILL.md` | The selected agents’ shared skill directories |
| Repository | `workspaces/<ws>/skills/<repo>/<skill>/SKILL.md` | The checkout’s `.agents/skills/<skill>` and, with Claude enabled, `.claude/skills/<skill>`. Both are excluded from Git. |

Use `eng sync shared` to link a new shared skill and `eng save shared` to send it. Run `eng sync shared` to remove the managed link of a shared skill deleted from the archive. Skills installed outside the archive can be listed in `ignored_skills` in `engramma.toml`. A tracked team skill keeps its place. Claude Code 2.1.355 discovered a linked repository skill under `.claude/skills/` at startup. A link under `.agents/skills/` alone did not register the skill. Run `eng sync <workspace>` after upgrading to add the Claude link.

If `repo-files/<repo>/.claude` supplies the whole directory, Engramma keeps that directory intact and skips the nested Claude skill link. The same rule applies to `.agents`. A conflicting local skill stays out of the generated `.worktreeinclude`. When Claude is re-enabled, sync can reconnect an unchanged copy at a previously excluded skill path. If you edited the copy, compare it with the archive before moving it aside. Removing a skill directory from the archive retires only untracked, locally excluded links that still point to that missing directory. Use `eng sync <workspace> --dry-run` to preview removals.

## Integrations

List the tools in use under `[integrations]` in `engramma.toml`, each with how to install it. That text stays out of JSON output and logs. `eng integrations` shows their state.

| Integration | Checked components |
|---|---|
| `boost` | Tool, Claude hooks, and Codex boost instructions |
| `caveman` | Claude plugin and Codex installation |
| `code-review-graph` | Tool and MCP registration for Claude and Codex, which `eng sync shared` adds when missing |
| `repomix` | Claude plugin and Codex skill |

For Codex, `eng sync shared` registers the direct Code Review Graph executable. If a registration uses the mise shim, sync replaces the command and keeps the arguments and other server settings. Project trust stays unchanged. After a tool upgrade, check the registered path if the executable moved.

For an active local integration, `eng check shared` starts the recognized executable with its configured `serve` arguments in a temporary directory and checks MCP initialization. The probe waits up to 10 seconds by default. An integer `startup_timeout_sec` sets the limit between 1 and 30 seconds. The probe does not load project settings or reproduce Codex environment overrides. It skips disabled servers, remote servers and custom commands.

Any other name is a custom integration, without checks of its own. `hooks` marks the Claude Code hooks whose command contains the text as part of the integration; without it, the name of the integration is the text, as for the known ones (`boost-hook-claude.sh` belongs to `boost`). `integration = "<name>"` in a `[[links]]` table marks its files.

```toml
# engramma.toml
[integrations]
boost = { install = "curl -fsSL https://boost.example/install.sh | bash" }
terminal = { hooks = "terminal-agent-state", install = "installed on the desktop only" }
```

### Integrations per computer

Every integration of the archive is active on each computer until you choose otherwise:

```bash
eng setup --integrations boost      # only boost here
eng setup --integrations all        # back to every integration
```

On a computer where an integration is off, its files are not linked, and the merge of the Claude settings leaves its hooks out: they stay in the archive for the other computers, and changes made here never remove them. Turning an integration off replaces its links with independent copies and removes its hooks from this computer at the next merge. `eng sync shared` does the same for a file the archive marks later for an integration already off here, and `eng check` reports it. The guided setup asks the same question for an archive already on the computer.

## Optional project notes plugin

Use Engramma from a conversation to check a project, keep a personal note, or send workspace changes. [Installation, examples, and MCP tools](agent-plugin.md).
