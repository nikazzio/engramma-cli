# Changelog

## [0.1.0-beta.7](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.6...v0.1.0-beta.7) (2026-12-18)


### ✨ Features

* add cross-workspace search and MCP context tools ([aa9a8f9](https://github.com/nikazzio/engramma-cli/commit/aa9a8f91a737cf48c8d07a8b5573c5d16d0fa8ca))
* add cross-workspace search and MCP context tools ([353e46c](https://github.com/nikazzio/engramma-cli/commit/353e46c5d966ec856a3182dd353583d624aafaf6))
* context health checks in eng check ([88575f9](https://github.com/nikazzio/engramma-cli/commit/88575f99dc40d594b67aedd3740fcddbaa3d90c3))
* context health checks in eng check ([b9f69bc](https://github.com/nikazzio/engramma-cli/commit/b9f69bc0735c74ccae437858c39ac052a8fd7e55)), closes [#52](https://github.com/nikazzio/engramma-cli/issues/52)
* expand pre-commit secret scanner coverage ([9a40a9b](https://github.com/nikazzio/engramma-cli/commit/9a40a9bcff41ba607121a6d02d65e4fa4c69571d))
* expand pre-commit secret scanner coverage ([d827445](https://github.com/nikazzio/engramma-cli/commit/d827445f3f09fd4be09bd218a3882b921478d251))
* one visual style for every command, with the logo for sync ([906d9b7](https://github.com/nikazzio/engramma-cli/commit/906d9b7dafc1162943f63adefc2846bd81d6f285))
* one visual style for every command, with the logo for sync ([68f0b72](https://github.com/nikazzio/engramma-cli/commit/68f0b72bf6be011c7a1a2be9e8c234657f39add0))
* the arrow in messages follows the icons setting ([ccb0a9a](https://github.com/nikazzio/engramma-cli/commit/ccb0a9ad055905ad8e9a132660b674a6fe35f34b))


### 🐛 Bug Fixes

* catch secrets ending in a hyphen, password-only URLs and literal dollar signs ([821cd48](https://github.com/nikazzio/engramma-cli/commit/821cd480aff524185482d1ef4284d9ee6d9f3358))
* context budget counts imported files and tests cover agents without Claude ([68ca790](https://github.com/nikazzio/engramma-cli/commit/68ca790bc2d664231125c0eab9ab492a3d98cfed))
* search and read_context check the real file against the allowlist and bound reads ([b027878](https://github.com/nikazzio/engramma-cli/commit/b0278785308d51aa4bed34f18c6e78008a73e37f))
* show usage errors with the failure icon and the help command under it ([fd56925](https://github.com/nikazzio/engramma-cli/commit/fd56925fbc18918feea5b84c0dec81a4b5d056be))
* show usage errors with the failure icon and the help command under it ([476e395](https://github.com/nikazzio/engramma-cli/commit/476e3959147fc3c1cc426d6ff0d2934a4d1bcca7))
* the personal note imports a team AGENTS.md so Claude Code keeps reading it ([178a935](https://github.com/nikazzio/engramma-cli/commit/178a935bb81b0d9f55062b57cb2296fd4d10ac46))

## [0.1.0-beta.6](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.5...v0.1.0-beta.6) (2026-12-18)


### 🐛 Bug Fixes

* keep an editor's save made while a file is published ([e4b0cb8](https://github.com/nikazzio/engramma-cli/commit/e4b0cb85e0d3c3ae3fc1900fb6e946eddb3077f1))
* keep diffs, installer commands and raw diagnostics out of operation logs ([8689efa](https://github.com/nikazzio/engramma-cli/commit/8689efa9e8f56a234b25492828cba64cec39e154))
* omit the longest private value first, show tool output without the live zone, and check the index before the first commit ([7036b5c](https://github.com/nikazzio/engramma-cli/commit/7036b5cc75810e2b753cb5c9be11d4259c4f7975))
* preserve setup choices and check all published releases during installation ([acdfec7](https://github.com/nikazzio/engramma-cli/commit/acdfec70fd6fb5a743a1b609316dde1319760647))
* protect team files and local settings, improve setup and release discovery ([90f83ae](https://github.com/nikazzio/engramma-cli/commit/90f83aed9249a0ab0dd7202c577ee0bf47e43f7d))
* protect team files in the index and HEAD during sync and detach ([ef903e1](https://github.com/nikazzio/engramma-cli/commit/ef903e1a30cd3c488cfa695a9e53f9697cccd411))
* recognize linked Git worktrees in checkout listings ([8281bcd](https://github.com/nikazzio/engramma-cli/commit/8281bcd39f074a03adbee0f985266c0e26599c98))
* respect Codex instruction limits and skip installs on incomplete plugin queries ([98c5477](https://github.com/nikazzio/engramma-cli/commit/98c547763e28b3fbfd5e1bb017bacf6f031a2816))
* stage note and settings updates and recheck originals before replacement ([c18b600](https://github.com/nikazzio/engramma-cli/commit/c18b6009888c7fc7a3e240d279a556247b4a0384))

## [0.1.0-beta.5](https://github.com/nikazzio/engramma-cli/compare/v0.1.0-beta.4...v0.1.0-beta.5) (2026-12-18)


### ✨ Features

* add interactive project handoff and guided terminal menus ([#41](https://github.com/nikazzio/engramma-cli/issues/41)) ([1f323ea](https://github.com/nikazzio/engramma-cli/commit/1f323eae9dfb7625579e94700d054a653d631c52))
* change settings from the command line ([#44](https://github.com/nikazzio/engramma-cli/issues/44)) ([e035bb6](https://github.com/nikazzio/engramma-cli/commit/e035bb662e42fed1ea2ef59639c104dffdba92ce))
* color, density, width, progress, prune, fetch_timeout and default_agents settings ([470cdcf](https://github.com/nikazzio/engramma-cli/commit/470cdcf2b12af46fce15c60968f9117fb23d6d09))
* group the summary by kind, one place per line, and list what the run changed ([#42](https://github.com/nikazzio/engramma-cli/issues/42)) ([c5e568a](https://github.com/nikazzio/engramma-cli/commit/c5e568a2fd4d73b7133e8195af9650d3315c125e))
* guided first setup on a new computer ([c185ff0](https://github.com/nikazzio/engramma-cli/commit/c185ff0fa5c21a3243186716d95cce93f4f1929a))
* manage the Claude Code session-start hook per computer ([dcdd7c2](https://github.com/nikazzio/engramma-cli/commit/dcdd7c2fab7f107899ae4ea660f0e6620d726876))
* manage the Claude Code session-start hook per computer ([11a2d62](https://github.com/nikazzio/engramma-cli/commit/11a2d62e96116adb202a6f0f35317bcc5f03821f))
* settings for colors, output, prune, fetch wait and default agents ([7429325](https://github.com/nikazzio/engramma-cli/commit/742932525d0d53def8435a1804eff76fb1693410))
* setup offers the install command of requires.txt for missing programs and agents ([13c8d44](https://github.com/nikazzio/engramma-cli/commit/13c8d44b9936b6afe60139e6a61a1cb91dc9b6a9))
* the installer offers mise before the guided setup ([49757a5](https://github.com/nikazzio/engramma-cli/commit/49757a55e5335a87cf9f81bfcc4e8f6dc1f06af3))
* the wizard checks Git identity and SSH access before a clone and ends with the next steps ([f3f47e2](https://github.com/nikazzio/engramma-cli/commit/f3f47e2756c4571c9add0f036d5df0316c81fc73))


### 🐛 Bug Fixes

* accept a mise activation that leaves the shell to mise ([66966f8](https://github.com/nikazzio/engramma-cli/commit/66966f82f9f941b992896e115961ed5b7c9aab86))
* default_agents refuses an agent named twice and the wizard proposes it for a new archive ([ab6010f](https://github.com/nikazzio/engramma-cli/commit/ab6010fedc6a4590021c7b3558385e9d9d8feb33))
* never list the main branches of a repo as stale ([b273c82](https://github.com/nikazzio/engramma-cli/commit/b273c8232b46745b57743b3882a7a1ef984633b7)), closes [#27](https://github.com/nikazzio/engramma-cli/issues/27)
* read Codex plugins per declared marketplace, recognise legacy instructions and confirm installs ([ed7d486](https://github.com/nikazzio/engramma-cli/commit/ed7d486245d3ebf609a20a0dc03902d85c4c9a27))
* recognise mise and zoxide activations written with a quoted path ([367a2a9](https://github.com/nikazzio/engramma-cli/commit/367a2a91960990e8c0273cb5f1c95729a425ae59)), closes [#35](https://github.com/nikazzio/engramma-cli/issues/35)
* report the archive state after the sync pushed it ([7911c2f](https://github.com/nikazzio/engramma-cli/commit/7911c2f4828f29f469406b04370097d08477fde3)), closes [#34](https://github.com/nikazzio/engramma-cli/issues/34)
* session hook changes share the merge lock, count only a SessionStart hook, and a hook-only file is restored ([ed3e74c](https://github.com/nikazzio/engramma-cli/commit/ed3e74cb5d1be839df5bd3a3b451aa70dd6e49bd))
* show archive save messages in their own block ([e37d089](https://github.com/nikazzio/engramma-cli/commit/e37d089dffcd0d13ab62e274c700b9629a631463)), closes [#22](https://github.com/nikazzio/engramma-cli/issues/22)
* show the output of an install command as it runs ([0b457ec](https://github.com/nikazzio/engramma-cli/commit/0b457ecd85a7b496e079ae96792e9ae81b935c4e))
* small setup, save and prune message fixes ([#40](https://github.com/nikazzio/engramma-cli/issues/40)) ([ed2d977](https://github.com/nikazzio/engramma-cli/commit/ed2d977b22b34a0acd6cfa0e38d4e9537696b34b))
* sync summary, stale branches and shell activation checks ([dfc78fd](https://github.com/nikazzio/engramma-cli/commit/dfc78fd5a09ea89cd1595e60cee8221175801e79))
* wizard SSH checks skip the preview, cover ssh:// and new hosts, read the archive identity and stop their agent ([64f3ecd](https://github.com/nikazzio/engramma-cli/commit/64f3ecd937394c2a4d0842f62e5ab6e6e9c55c04))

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
