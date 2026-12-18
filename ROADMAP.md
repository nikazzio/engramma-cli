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
| Machine-readable output | Versioned JSON for check and list, including partial results, local work, and checkout presence. |

## Everyday use

- `eng diff`, `eng resolve`, `eng note`, and `eng changes` support workspace review.
- Archive commits check common credential formats. `eng update` verifies release packages.
- `eng status --short` supplies prompt counts. Use `eng status -v` for the comparison table and `eng status --browse` for interactive project details.
- The optional Claude Code and Codex plugin offers local project discovery, archive status, checks, previews, notes and saves through MCP.
- Sync lists personal files in `.worktreeinclude`, so new worktrees created by Claude Code receive them.
- The performance benchmark measures warm runs with two and twenty repositories.

## Backlog

- **More agent memory.** For Codex, study the v1, v2, and mixed memory formats on dedicated profiles. For Copilot, add explicit account and repository selection and recovery after a partial push.

## Ideas

Not planned yet. Each idea starts from a problem seen in daily use.

### Everyday flow

- **Save when a session ends.** An optional Claude Code hook runs `eng save`, so memory and notes leave the computer without a manual push.
- **What changed since the last session.** The session-start hook tells the agent which notes, rules, and memories arrived from another computer.

### Safety

- **Encrypted files.** Optional encryption of selected archive files, for notes that should not sit in plain text on the Git host.

### Agents and integrations

- **More agents.** Adapters for other coding agents that read the same instructions and skills.

### Memory

- **`eng memory search`.** Search memories and notes across workspaces.
- **Memory review.** List memories that are stale, duplicated, or contradicted by a newer one, and propose a cleanup.

### Platform

- **macOS support.**
- **Layered archives.** A team archive for shared rules and skills, with a personal archive on top.
