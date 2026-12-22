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
- `eng` opens the terminal command menu. Check and workspace sync show progress, scope and a navigable report. Use `--select` to choose a workspace or repository before running.
- `eng log` opens the latest run. Use `eng log browse` to read earlier runs from the local rotation.
- `eng status --short` supplies prompt counts. Use `eng status -v` for the comparison table and `eng status --browse` for interactive project details.
- The optional Claude Code and Codex plugin offers local project discovery, archive status, checks, previews, notes and saves through MCP.
- Sync lists personal files in `.worktreeinclude`, so new worktrees created by Claude Code receive them.
- The performance benchmark measures warm runs with two and twenty repositories.

## Rust distribution

- [PR #70](https://github.com/nikazzio/engramma-cli/pull/70) builds static Linux packages for x86-64 and ARM64. [The Bash snapshot](https://github.com/nikazzio/engramma-cli/tree/archive/bash-beta6) preserves the previous implementation.
- [Release acceptance](https://github.com/nikazzio/engramma-cli/issues/29) includes checking the published assets, rehearsing recovery and confirming an upgrade between two published Rust versions when available.

## Next work

1. **Verify native Claude Code behavior and streamline compatibility checks.** Use an isolated profile to check repository skill loading, worktree memory, and `autoMemoryDirectory`. In parallel, pass the x86-64 package built on Ubuntu 24.04 to Ubuntu 22.04 and verify installation, setup and one workspace sync there. [#58](https://github.com/nikazzio/engramma-cli/issues/58) · [#71](https://github.com/nikazzio/engramma-cli/issues/71)
2. **Finish Rust release acceptance.** Once two Rust versions are published, verify upgrade and recovery using their release packages. Retire the installer options for the one-time Bash migration after the compatibility checks. [#29](https://github.com/nikazzio/engramma-cli/issues/29) · [#71](https://github.com/nikazzio/engramma-cli/issues/71)
3. **Move archive configuration to TOML and add shared settings.** Define the workspace and global schema, validate it in `eng check` and provide a one-time conversion with preview and backup. Define which settings belong in the archive and show when a workstation overrides a shared value. Provide a separate interactive editor for local settings. [#39](https://github.com/nikazzio/engramma-cli/issues/39) · [#43](https://github.com/nikazzio/engramma-cli/issues/43) · [#75](https://github.com/nikazzio/engramma-cli/issues/75)
4. **Connect workspace context.** Use the new metadata to describe workspace relationships and point to relevant notes. Generate a short index and per-workspace summaries, extend search and add `eng prepare --dry-run` for existing workspaces. [#39](https://github.com/nikazzio/engramma-cli/issues/39)
5. **Audit memory, then automate session handoffs.** Report stale, duplicate and unlinked memory and broken references in a read-only audit. Add a scoped session-start change summary, then verify the timing and recovery behavior of optional session-end saving. [#54](https://github.com/nikazzio/engramma-cli/issues/54) · [#53](https://github.com/nikazzio/engramma-cli/issues/53)
6. **Declare MCP servers and track skill provenance.** Apply one server declaration to supported agents while preserving workstation choices and manual entries. Record external skill origins, versions and content hashes, and report differences in `eng check`. [#51](https://github.com/nikazzio/engramma-cli/issues/51) · [#55](https://github.com/nikazzio/engramma-cli/issues/55)
7. **Extend agents and platforms.** Verify the build, installer and system commands on macOS. Verify native instruction and skill loading before adding the OpenCode and Gemini CLI adapters. [#59](https://github.com/nikazzio/engramma-cli/issues/59)
8. **Encrypt selected archive files.** Define key management and the behavior of diff and search. Integrate `age` with check, sync and save, and verify that missing keys preserve originals and prevent plaintext commits. [#56](https://github.com/nikazzio/engramma-cli/issues/56)

## Terminal experience

The command menu, interactive reports, scope selection and log history are tracked in [#78](https://github.com/nikazzio/engramma-cli/issues/78). Use the same navigation for the workstation settings editor [#75](https://github.com/nikazzio/engramma-cli/issues/75) and the memory audit [#54](https://github.com/nikazzio/engramma-cli/issues/54). The mascot and scan transition are tracked in [#76](https://github.com/nikazzio/engramma-cli/issues/76).

## Future exploration

- **More agent memory.** Study Codex memory formats and Copilot account selection and recovery after a partial push.
- **Layered archives.** A team archive for shared rules and skills, with a personal archive on top.
