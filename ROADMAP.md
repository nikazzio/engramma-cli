# Roadmap

## In use

| Capability | Automated coverage |
|---|---|
| Separate workspace and workstation sync | Project sync updates selected projects. Global sync applies settings and installs declared plugins. |
| Guided setup | Preview, confirmation, cancellation, and repeat setup on an isolated workstation |
| Destination checks | Wrong remotes, contested paths, worktrees, and manifests received from the archive |
| Safe writes | Failed exclusions and settings writes, team note protection, and retry |
| Settings and memory reporting | Isolated merge bases, value-free logs, and retry of earlier archive commits |
| Uninstall | Preview, removal, retry, and reinstall from another clone with edits, concurrent writes, and dirty checkouts protected |
| Checkout and detach | Detached checkouts, stash reporting, and memory copies at moved paths |
| Compatibility rehearsal | Switch, interruption, retry, and rollback with a fake legacy archive |
| Sync one repository | Preview, checkout update, and an archive commit limited to that repository |
| Configuration | `eng config` values and origins, unknown keys and invalid values reported by `eng check` |
| Documentation and packaging | Runnable demo script, strict documentation build, and first-use test from the extracted package |
| Releases | release-please versions and changelog; the package is checked before the release and the site are published |
| Machine-readable output | Versioned JSON for check, list and search, including partial results, local work, and checkout presence. |

## Everyday use

- `eng diff`, `eng resolve`, `eng note`, and `eng changes` support workspace review.
- Archive commits scan for private keys and common provider credentials. `eng update` verifies release packages.
- `eng search` finds context across workspaces. The MCP plugin can search and read that context.
- `eng` prints a local check. `eng app` opens the terminal menu. App screens share navigation, a fixed header and a themed selection marker. Use `--select` to choose a workspace or repository before running.
- `eng log` prints the latest run. Use `eng log browse` to read earlier runs from the local rotation.
- `eng status --short` supplies prompt counts. Use `eng status -v` for the comparison table and `eng status --browse` for interactive project details.
- The optional Claude Code and Codex plugin offers local project discovery, archive status, checks, previews, notes and saves through MCP.
- Sync lists personal files in `.worktreeinclude`, so new worktrees created by Claude Code receive them.
- The performance benchmark measures warm runs with two and twenty repositories.

## Rust distribution

- [PR #70](https://github.com/nikazzio/engramma-cli/pull/70) builds static Linux packages for x86-64 and ARM64. [The Bash snapshot](https://github.com/nikazzio/engramma-cli/tree/archive/bash-beta6) preserves the previous implementation.
- [Release acceptance](https://github.com/nikazzio/engramma-cli/issues/29) covers published packages and workstation rollout. An isolated Linux x86-64 installation passed the [beta.7](https://github.com/nikazzio/engramma-cli/releases/tag/v0.1.0-beta.7) to [beta.8](https://github.com/nikazzio/engramma-cli/releases/tag/v0.1.0-beta.8) upgrade, manual recovery from the retained backup and a second upgrade.

## Release plan

### Beta.9 — Reliability and compatibility

- [x] Verify repository skill discovery, shared worktree memory and `autoMemoryDirectory` at startup with isolated Claude Code 2.1.355. Include native skill links and a warning for custom memory locations. [#58](https://github.com/nikazzio/engramma-cli/issues/58)
- [x] Confirm both workstations use Rust and sync in both directions. Retire the one-time Bash migration and restore options. Keep the Bash snapshot and beta.6 package available for recovery. [#29](https://github.com/nikazzio/engramma-cli/issues/29)
- [ ] Confirm Ubuntu 22.04 installs the exact x86-64 package built on Ubuntu 24.04, completes setup and syncs a test workspace in CI. Keep full x86-64 acceptance on 24.04 and native ARM64 checks. [#71](https://github.com/nikazzio/engramma-cli/issues/71)

### Beta.10 — Product scope and a consistent terminal experience

The [beta.10 candidate](https://github.com/nikazzio/engramma-cli/pull/83) puts daily tasks in the terminal app and keeps the direct CLI available for people, scripts and agents.

- [x] Preview and confirm a sync for one repository, one workspace or the workspaces already on the computer. Ask for confirmation again when the archive changes the selected repositories or their destinations.
- [x] Review archive changes and retry delivery of an existing commit. Open a run by ID and read structured sync plans and results from the CLI.
- [x] Add archive search and notes, offline help, effective settings, and previews for theme and icon preferences. [#60](https://github.com/nikazzio/engramma-cli/issues/60) · [#75](https://github.com/nikazzio/engramma-cli/issues/75)
- [x] Verify the core workflows with isolated archives, local Git remotes, and a narrow terminal. Document the app, CLI and setup with recorded examples.
- [ ] Revisit the daily workflows with their users before merging the candidate.

### Beta.11 — TOML and settings

- [ ] Define global and workspace TOML schemas, shared settings and workstation override precedence. [#39](https://github.com/nikazzio/engramma-cli/issues/39) · [#43](https://github.com/nikazzio/engramma-cli/issues/43)
- [ ] Provide a one-time conversion with preview and backup. Preserve originals on failure and report invalid settings in `eng check`.
- [ ] Show each effective value and its source in `eng config`. Add an interactive editor for local settings and align help, theme and navigation with the terminal menu. [#75](https://github.com/nikazzio/engramma-cli/issues/75) · [#60](https://github.com/nikazzio/engramma-cli/issues/60)

### Beta.12 — Cross-workspace context and memory

- [ ] Use TOML metadata for explicit workspace relationships and note references. Generate a short index and per-workspace summaries. [#39](https://github.com/nikazzio/engramma-cli/issues/39)
- [ ] Extend search to follow those relationships and preview context for existing workspaces with `eng prepare --dry-run`.
- [ ] Introduce a read-only `eng memory audit` for stale, duplicate or unlinked memories and broken references. [#54](https://github.com/nikazzio/engramma-cli/issues/54)

## Later work

1. **Session handoffs.** Start with a scoped session-start change summary. Verify timing and recovery before enabling optional session-end saves. [#53](https://github.com/nikazzio/engramma-cli/issues/53)
2. **Declare MCP servers and track skill provenance.** Apply one server declaration to supported agents while preserving workstation choices and manual entries. Record external skill origins, versions and content hashes, and report differences in `eng check`. [#51](https://github.com/nikazzio/engramma-cli/issues/51) · [#55](https://github.com/nikazzio/engramma-cli/issues/55)
3. **Extend agents and platforms.** Verify the build, installer and system commands on macOS. Verify native instruction and skill loading before adding the OpenCode and Gemini CLI adapters. [#59](https://github.com/nikazzio/engramma-cli/issues/59)
4. **Encrypt selected archive files.** Define key management and the behavior of diff and search. Integrate `age` with check, sync and save, and verify that missing keys preserve originals and prevent plaintext commits. [#56](https://github.com/nikazzio/engramma-cli/issues/56)

## Terminal experience

The command menu, interactive reports, scope selection and log history shipped in beta.8 via [#78](https://github.com/nikazzio/engramma-cli/issues/78). Use the same navigation for the workstation settings editor [#75](https://github.com/nikazzio/engramma-cli/issues/75) and the memory audit [#54](https://github.com/nikazzio/engramma-cli/issues/54). The mascot and scan transition are tracked in [#76](https://github.com/nikazzio/engramma-cli/issues/76).

## Future exploration

- **More agent memory.** Study Codex memory formats and Copilot account selection and recovery after a partial push.
- **Layered archives.** A team archive for shared rules and skills, with a personal archive on top.
- **Sync operations.** Explore updating the Git checkout on its own when local archive notes are still under review.
