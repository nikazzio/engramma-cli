# Roadmap

## In use

| Capability | Automated coverage |
|---|---|
| Guided setup and workstation sync | Preview, confirmation, cancellation, and repeat setup |
| Workspace sync | Destination validation, isolated project updates, and protected local changes |
| Notes, settings, and memory | Safe writes, separate merge bases, and retry after a failed push |
| Checkout and detach | Detached checkouts, stashes, and memory links at moved paths |
| Migration rehearsal | Switch, interruption, retry, and rollback using an isolated legacy archive |
| Documentation | Runnable tutorial, strict site build, and first use from the extracted package |

## Current work

| Capability | Status |
|---|---|
| Sync one repository | Implemented with `eng sync <workspace> --repo <folder>`. Covered by preview, checkout, and archive-scoping tests. |
| Uninstall workstation files | [In review](https://github.com/nikazzio/engramma-cli/pull/4). Preserve edits and checkouts, then verify retries and reinstall from a moved archive. |

## Backlog

- Add versioned JSON output for `check` and `list`.
- Measure elapsed time and Git calls on small and large workspaces.
- Investigate Codex’s memory formats and an explicit, recoverable import workflow for Copilot.
