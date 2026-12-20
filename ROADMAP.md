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
- `eng check` flags oversized memory and instructions, broken references, and missing instruction imports.
- `eng status --short` supplies prompt counts. Use `eng status -v` for the comparison table and `eng status --browse` for interactive project details.
- The optional Claude Code and Codex plugin offers local project discovery, archive status, checks, previews, notes and saves through MCP.
- Sync lists personal files in `.worktreeinclude`, so new worktrees created by Claude Code receive them.
- The performance benchmark measures warm runs with two and twenty repositories.

## Rust distribution

- [PR #70](https://github.com/nikazzio/engramma-cli/pull/70) builds static Linux packages for x86-64 and ARM64. [The Bash snapshot](https://github.com/nikazzio/engramma-cli/tree/archive/bash-beta6) preserves the previous implementation.
- [Migration and offline restore](docs/getting-started.md#switch-from-bash-to-rust) cover the switch from an installed Bash package. The installer checks both command links and rolls back a failed activation.
- [Release acceptance](https://github.com/nikazzio/engramma-cli/issues/29) includes checking the published assets, rehearsing recovery and confirming an upgrade between two published Rust versions when available.

## Next work

1. **Verify native Claude Code behavior.** Use an isolated profile to check repository skill loading, worktree memory, and `autoMemoryDirectory` before changing how Engramma distributes context. [#58](https://github.com/nikazzio/engramma-cli/issues/58)
2. **Define TOML, then link workspace context.** Settle the format and the shape of shared settings first. Provide a one-time conversion with preview and backup. Then add workspace relationships, an index, workspace summaries, and `eng prepare`, reusing cross-workspace search and existing team instruction imports. [#39](https://github.com/nikazzio/engramma-cli/issues/39)
3. **Share settings, then refine the CLI.** Define how archive settings and computer-specific overrides interact. Once that behavior is stable, improve command help, the light theme, and interactive screens. [#43](https://github.com/nikazzio/engramma-cli/issues/43), [#60](https://github.com/nikazzio/engramma-cli/issues/60)
4. **Audit memory, then automate session handoffs.** First surface stale, duplicated, or unlinked memories. Then add optional session-end saving and a session-start summary. [#54](https://github.com/nikazzio/engramma-cli/issues/54), [#53](https://github.com/nikazzio/engramma-cli/issues/53)
5. **Expand coverage.** In order, track external skill provenance, share MCP server definitions, add agents and macOS support, then encrypt selected archive files. [#55](https://github.com/nikazzio/engramma-cli/issues/55), [#51](https://github.com/nikazzio/engramma-cli/issues/51), [#59](https://github.com/nikazzio/engramma-cli/issues/59), [#56](https://github.com/nikazzio/engramma-cli/issues/56)

## Future exploration

- **More agent memory.** Study Codex memory formats and Copilot account selection and recovery after a partial push.
- **Layered archives.** A team archive for shared rules and skills, with a personal archive on top.
