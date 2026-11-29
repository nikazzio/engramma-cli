# Changelog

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

