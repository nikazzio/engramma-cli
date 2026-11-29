# Roadmap

## Available in the beta candidate

| Capability | Automated evidence |
|---|---|
| Separate workspace and workstation sync | Project sync updates selected projects. Global sync applies settings and installs declared plugins. |
| Guided setup | Preview, confirmation, cancellation, and repeat setup on an isolated workstation |
| Destination checks | Wrong remotes, contested paths, worktrees, and manifests received from the archive |
| Safe writes | Failed exclusions and settings writes, team note protection, and retry |
| Settings and memory reporting | Isolated merge bases, value-free logs, and retry of earlier archive commits |
| Uninstall | Preview, removal, and reinstall with modified settings and dirty checkouts protected |
| Checkout and detach | Detached checkouts, stash reporting, and memory copies at moved paths |
| Compatibility rehearsal | Switch, interruption, retry, and rollback with a fake legacy archive |
| Documentation and packaging | Runnable tutorial, strict documentation build, and first-use test from the extracted package |

## Before publication

| Item | Completion criterion |
|---|---|
| Repository settings | Verify tag protection and enable private vulnerability reports. Pull requests and four required checks already protect `main`. |
| Beta artifact | Verify the checksum and first-use workflow from the actual draft artifact. Publish the guide for the same revision. |
| Real migration | Obtain approval and repeat the [compatibility rehearsal](development.md#compatibility-rehearsal) before touching a live workstation. |

## After beta

- Add versioned JSON output for `check` and `list`.
- Measure elapsed time and Git calls on small and large sets of workspaces.
- Investigate Codex’s memory formats and an explicit, recoverable import workflow for Copilot.
