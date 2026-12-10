# Changelog

## [0.1.0-beta.5](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.4...v0.1.0-beta.5) (2026-12-10)


### 🐛 Bug Fixes

* read Codex plugins per declared marketplace, recognise legacy instructions and confirm installs ([ed7d486](https://github.com/nikazzio/engramma-cli/commit/ed7d486245d3ebf609a20a0dc03902d85c4c9a27))

## [0.1.0-beta.4](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.3...v0.1.0-beta.4) (2026-12-09)


### ✨ Features

* choose the active integrations on each computer ([87b08c7](https://github.com/nikazzio/engramma-cli/commit/87b08c70efc7729cbeaca5f9b72e0ce4abbdf946))
* install the latest verified release with curl, setup moves the commands from a copy that no longer exists ([7cc14a1](https://github.com/nikazzio/engramma-cli/commit/7cc14a1077ac94b13ba01d5f3b2eb3244bf42281))
* install with curl, move the commands from a deleted copy ([c8d1731](https://github.com/nikazzio/engramma-cli/commit/c8d1731950def66b05bc5210ea2d025680d06926))
* integrations per computer, files removed from the archive kept as copies ([27935af](https://github.com/nikazzio/engramma-cli/commit/27935af792a4e5e004ed5da7baffca3ac4356040))
* keep a global file removed from the archive as an independent copy, check the zsh completion in fpath ([b2b67b8](https://github.com/nikazzio/engramma-cli/commit/b2b67b8112bfb28f5c15ef974e858cd1cec2cc18))
* setup registers the code-review-graph MCP in Claude Code and Codex ([f95e45b](https://github.com/nikazzio/engramma-cli/commit/f95e45b5dd0612a516a147ad62162df394567cb0))
* the folders allowed to Claude Code stay on each computer, setup allows the archive folder there ([b3c0ebb](https://github.com/nikazzio/engramma-cli/commit/b3c0ebb38e975ee658ed2dcba3cddf85e134ae7e))


### 🐛 Bug Fixes

* integrations off here detach later-marked files and drop hooks named after them, hook checks read the JSON, workspace sync recovers removed files, stricter zsh fpath check ([a50b6a0](https://github.com/nikazzio/engramma-cli/commit/a50b6a0e85ba783a8f3e12856fb3662385cf51e9))
* name Claude Code in the code-review-graph MCP message, isolate its tests from the installed claude ([5585330](https://github.com/nikazzio/engramma-cli/commit/5585330a7a99eabcbd7dd1d3cc300e96bd8f9018))
* tools and checks aware of mise and of integrations off here ([a010e18](https://github.com/nikazzio/engramma-cli/commit/a010e181764c98421121aa7694a43f91395f3934))

## [0.1.0-beta.3](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.2...v0.1.0-beta.3) (2026-12-02)


### ✨ Features

* add eng status for status lines and prompts ([f2282fe](https://github.com/nikazzio/engramma-cli/commit/f2282fed1a1da802d4d93ea4a1d508d5c9d91776))
* list personal repository files in .worktreeinclude for new worktrees ([818cb86](https://github.com/nikazzio/engramma-cli/commit/818cb861d23bf6d0063a1ecdd2cf57704e3dcb05))
* remind of unsent archive changes at the end of a session in the agent plugin ([f806537](https://github.com/nikazzio/engramma-cli/commit/f8065379b1d2c9c1d0b7f4b860f726d7399cb6e3))
* show pending archive changes, carry personal files into worktrees, and remind at session end ([0ccd7f0](https://github.com/nikazzio/engramma-cli/commit/0ccd7f0fca719e1a8c2efa922fc1b0d71787a93f))


### 🐛 Bug Fixes

* keep eng status read-only and protect hand-edited .worktreeinclude files ([a0c8d12](https://github.com/nikazzio/engramma-cli/commit/a0c8d12db97498c0c182657dfa22993f6e96d437))

## [0.1.0-beta.2](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.1...v0.1.0-beta.2) (2026-11-30)


### ✨ Features

* add JSON output to check and list ([714693e](https://github.com/nikazzio/engramma-cli/commit/714693ea5ccb05db63631268a57501d9d72444c5))
* add JSON output to check and list ([ed3d212](https://github.com/nikazzio/engramma-cli/commit/ed3d212e87df8397ff4df7452ca7aebdd46927a9))
* add optional Claude Code and Codex plugins with local MCP tools ([73c833e](https://github.com/nikazzio/engramma-cli/commit/73c833e254b50a682a6eb0ca5a7851020bdaad0c))
* add optional Claude Code and Codex plugins with local MCP tools ([4e99549](https://github.com/nikazzio/engramma-cli/commit/4e995499b3991b3963ce9315fff0fbc5eaede91f))
* add workspace review commands and a chaptered terminal demo ([8892ddd](https://github.com/nikazzio/engramma-cli/commit/8892dddb5109d37c050bd2920c4aebb77bda5d66))
* review and save workspace changes, verify updates, and navigate the terminal demo ([e4adb47](https://github.com/nikazzio/engramma-cli/commit/e4adb472f75c67d8dd04119f5d2057dc0d3a8460))


### 🐛 Bug Fixes

* retain displaced files and run archive hooks from their original paths ([d35e130](https://github.com/nikazzio/engramma-cli/commit/d35e1309c6410ca09970bdcc545e21a95ec638d0))
* show the archive path with ~ in save, new and add ([233c580](https://github.com/nikazzio/engramma-cli/commit/233c580b1289e089235349b03dd7c6852d9de909))
* show the archive path with ~ in save, new and add ([8b766e6](https://github.com/nikazzio/engramma-cli/commit/8b766e6e45cef1a89b52bbab94fe24c2020e4698))
* verify plugin write capabilities and require confirmed sends ([ec82c89](https://github.com/nikazzio/engramma-cli/commit/ec82c8985e6966db7b8d7fe273eb593463283d08))

## 0.1.0-beta.1 (2026-11-29)

First beta. Engramma keeps agent instructions, notes, skills, and Claude Code memory in a private Git archive and links them into your projects on Linux and WSL.

### ✨ Features

#### Setup and agents

* Guided setup: choose a new archive, an existing directory, or a private Git URL, then the agents and Claude memory. A preview comes before any change, and the first workspace can be synced right away. `--agents` and `--non-interactive` cover scripted setups.
* Claude Code, Codex, and GitHub Copilot CLI, chosen per computer with `eng setup --agents`. `eng agents` shows the selection. Copilot CLI receives personal instructions, skills, and repo context.
* The program lives apart from the private archive. The archive is chosen per computer, or per run with `--data-dir`.

#### Sync

* `eng sync <ws>` clones and updates the workspace repositories and links their notes, files, skills, and memory. `--dry-run` previews from local state.
* `eng sync <ws> --repo <directory>` updates a single repository. The archive commit contains only its data.
* `eng setup` and `eng sync global` apply this computer's settings, general skills, and declared plugins.
* `eng save` commits and pushes. The next save retries a failed push.
* Sync checks remotes and contested destinations before updating projects, keeps checkouts with a detached HEAD, and `--prune` keeps branches with local-only commits.

#### Claude Code memory

* Optional memory sync through the archive, with verified capture, backup, and handling of interruptions.
* A per-file inventory in the log tells apart linked, saved, pushed, and to-be-pushed memory. Memory sync can be turned off without losing the memories already linked.

#### Checks and configuration

* `eng`, `eng <ws>`, and `eng global` check without changing anything. `eng check --refresh` verifies the remote. Checks report uncommitted files, stashes, and local-only work.
* `eng config` shows every setting of this computer with its value, origin, and meaning: `threads`, `parallel`, `icons`, `theme`, `workspaces_root`, and `logs_keep`. `eng check` warns about unknown keys and invalid values.
* `eng tools` and `eng tools install` handle programs from mise and `requires.txt`. `eng integrations` reports boost, caveman, code-review-graph, and repomix when listed in the archive.
* `eng detach` turns managed links into independent copies. `eng detach all --uninstall` also removes the untouched files recorded at installation. It keeps local changes, even those written during the removal, can be repeated after a failure, and allows a reinstall from another clone.

#### Safety

* Divergent data is never overwritten. A team file is not replaced by a personal file with the same name, failed copies and backups keep the local file, merged settings conflicts are chosen per key, and an emptied `settings.json` does not empty the archive.
* Settings merges keep separate bases per archive and destination. Paths are saved atomically, each archive has a lock, and backups live in `~/.local/state/engramma/backup/`.

#### Interface and documentation

* English interface with per-command help and distinct exit codes for usage errors. `--plain` prints static output.
* Documentation site and `scripts/demo.sh`, a full sync with fake data in a temporary directory.
