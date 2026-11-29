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
| Documentation and packaging | Runnable demo script, strict documentation build, and first-use test from the extracted package |

## Current work

| Capability | Status |
|---|---|
| Sync one repository | [In review](https://github.com/nikazzio/engramma-cli/pull/5) with `eng sync <workspace> --repo <folder>`. Covered by preview, checkout, and archive-scoping tests. |

## Backlog

- Add versioned JSON output for `check` and `list`.
- Measure elapsed time and Git calls on small and large sets of workspaces.
- Investigate Codex’s memory formats and an explicit, recoverable import workflow for Copilot.
