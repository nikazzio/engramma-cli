# Changelog

## 0.1.0-beta.1 (2026-11-29)


### ✨ Features

* document and check the settings of this computer ([4cc7526](https://github.com/nikazzio/engramma-cli/commit/4cc752622271c70ddc8a547bc05a5a9baeae7531))
* document and check the settings of this computer ([ae0f80f](https://github.com/nikazzio/engramma-cli/commit/ae0f80f1f6b82f3b631b33179f5cbd159a9429b9))
* switch the user interface to English ([9213950](https://github.com/nikazzio/engramma-cli/commit/9213950b7274737fd90b3327de78d6ed5275ecd6))
* sync a single workspace repository ([c60c3b2](https://github.com/nikazzio/engramma-cli/commit/c60c3b218bede7a92755dfeb837dd1fe95b59aea))


### 🐛 Bug Fixes

* resolve uninstall review findings ([e02ba31](https://github.com/nikazzio/engramma-cli/commit/e02ba310214d7bebb9e0f39e9a2fe41f0dad2903))
* translate the --repo usage errors ([d34ef4f](https://github.com/nikazzio/engramma-cli/commit/d34ef4f657b4cf429f543439d634b3925edbff74))

## 0.1.0-beta.1 · candidate

- `eng config` shows the settings of this computer with value, origin and meaning. New settings: `theme`, `workspaces_root` and `logs_keep`. `eng check` reports unknown keys and invalid values, which fall back to the default.
- Project sync updates the selected workspaces. To apply this computer's settings, general skills and plugins, use `eng setup` or `eng sync global`.
- `eng sync <ws> --repo <directory>` updates a single repo of the workspace and links its context. The local archive commit contains only that repo's data.
- `eng detach all --uninstall` removes the recorded, untouched files of this computer, with a `--dry-run` preview. It keeps local changes, even those written during the removal, and lets you repeat the command or reinstall from another clone.

- Writes of notes, Git exclusions and settings report errors and leave usable copies for a retry. Notes already tracked stay with the team.
- The merge keeps separate bases per archive and destination. The log records keys and results. The inventory tells apart linked, saved, pushed and to-be-pushed-again memory.
- Sync preserves checkouts with a detached HEAD. The check reports stashes, and a full detach also converts memory links left in earlier paths into copies.
- The guide includes a trial with local remotes and the migration acceptance test with interruption, retry and rollback. CI tests the setup from the extracted package.
- Sync checks the checkouts' remotes and contested destinations before updating projects. The shared directory memory can be assigned to only one workspace.
- Per-file inventory of Claude memory in the log and a summary per operation. A manual save also records the local commit and the push result.
- Guided setup with a choice of archive, agents and memory, a preview, and optional sync of the first workspace.
- Local choice among Claude Code, Codex and Copilot CLI with `eng setup --agents` and a summary with `eng agents`.
- Copilot CLI receives personal instructions, skills and repo context. Claude memory can be turned off without losing the memories already linked.
- Local checks and previews, `check --refresh` to verify the remote, per-command help and distinct codes for usage errors.
- Paths saved atomically, a lock per archive, and a detach that forgets the archive after success.
- `--prune` keeps branches with local-only commits.
- Static output with `--plain`, common Unicode by default and a `--non-interactive` option.
- Browsable documentation with Zensical and a GitHub Pages workflow.
- Program separate from the private archive, with the archive chosen per computer or per single run.
- Native Claude memory with verified capture, backup and handling of interruptions.
- Retryable save and push of local commits.
- Isolated tests and tools for CI and releases.
- `eng <ws>` and `eng global` check without changing anything; `global` is used like a workspace with check, sync, save and detach.
- `eng tools` and `eng tools install`: mise programs and `requires.txt` programs, with mise required and a `mise.toml` per workspace.
- `eng integrations` and `global/integrations.txt`: boost, caveman, code-review-graph and repomix active only if listed.
- Backups live in `~/.local/state/engramma/backup/`, outside the archive.
- Command names, `global` and `all` cannot be used as workspace names.
- A team file is not replaced by a personal file with the same name; failed copies and backups no longer delete the local file; conflicts in merged files are chosen per key; an emptied `settings.json` does not empty the archive.
- Documentation reorganized in `docs/`.
- `eng tools` shows mise errors and suggests activation with the executable present on the computer.
- `eng integrations` aligns symbols to the columns and checks the state of the installed Claude plugins.
- Bash and zsh completion follows the command's arguments. `--version` also works after the other options.
- Detach reports failed copies and replacements. The guide describes how to verify the memory exchange between two installations.
- `eng` also starts without an archive: it shows the screen, reports the problem and checks the `eng`, mise and git commands. `eng setup` creates the commands in that case too.
- `eng init` creates a new archive from an example. `eng setup <address or directory>` links or clones an existing archive. Both remember the path and overwrite nothing.
- Standard output is shorter: one line per section with the result icon, problems listed once at the end with the command that fixes them, the logo only with `eng setup`. `-v` keeps the full output. Icons `nerd`, `unicode` or `ascii` with `ENGRAMMA_ICONS` or `icons` in the configuration file.
- The `eng` and `engramma` links that point to another copy of the program are a single problem, with the command to bring them back here.
