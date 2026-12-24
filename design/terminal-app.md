# Dashboard and workspace navigation

## Decision

Open the dashboard by default. From a registered checkout, open its workspace with the current repository selected. Left selects the parent workspace, then collapses it. Keep other expanded branches open. Esc twice exits the dashboard. Resolve this shortcut only on startup, so Back cannot reopen the workspace. Explicit entry points such as `eng app log` and direct shell commands keep their own behavior.

## Local diagnostics

Build typed checkout states once per dashboard visit. Run local Git validation and status reads on a worker and share each result across the repository, workspace and overview. Discard results from previous visits. Press r for a fresh local scan. Full workstation diagnostics and remote refresh remain explicit. Filter across closed branches and reveal the selected child on clearing the filter.

## First increment

The dashboard answers two questions at a glance. What is pending in the archive? Which projects are available here? Show the last known archive state, counts of present and registered workspaces, and clone counts. Opening the dashboard or moving the selection must never fetch, clone, push, apply settings or mark a review as read.

    Dashboard
      All local workspaces       Check or preview sync
      studio                     Expand or target all repositories
        catalog-api              Single repository scope
        web-app
      Check this computer        Workstation diagnostics
      Run history
      Search & notes
      Settings
      Help

Keep the workspace archive preview in the contextual panel. Press a on the workspace to review all changes. Reserve child rows for repositories. Show absent workspaces explicitly. Exclude them from the default local scope. Keep workstation configuration separate from workspace sync. The combined local check includes the computer. State this difference in the action labels.

Resolve the current Git root once. Compare the canonical checkout location with registered destinations including workstation path overrides. Require a valid origin and one unambiguous owner. Fall back to the dashboard for unregistered nested repositories, unrelated clones, missing origins and ambiguous paths. Never infer ownership from a folder name or remote URL alone.

## Interaction

The breadcrumb identifies the screen. A separate line shows the operation target throughout the workspace, preview, confirmation and results. Budget space for each name independently in narrow terminals. Highlight the current screen using the existing focus role. Keep explicit workspace and repository labels when color is off.

- Left returns to the parent and stops at the dashboard. Esc on the dashboard asks for a second Esc before quitting. Any other key cancels the exit.
- Up and Down change focus. Enter or Right opens the selected workspace or the actions for a target. Show the selected target and consequences before writes.
- On a target, C runs local diagnostics. S opens the sync preview. Both use the same Rust operations as the CLI. Never evaluate text from a diagnostic as a shell command.
- Slash enters filter mode. While editing, letters are text. Esc clears the filter before leaving the screen. Keep the selection when returning from a report.
- Show a persistent shortcut bar. Keep the right pane aligned through dashboard, workspace, target actions and report lists at 76 columns or wider. Stack the context below the list on narrower boards with at least 17 rows. Give full details and confirmations the whole width. Compact screens retain the current target, status, range and shortcuts. Color is supplementary to labels and the selection marker.
- Confirm writes explicitly. Keep the existing confirmation if archive reception changes the reviewed selection. After an interrupted operation, show what completed and which actions are safe to retry.

## Report actions

Check links missing checkouts to scoped previews, unsaved workspaces to archive review and matching failed pushes to a recorded retry. Refresh the original report on return. Sync keeps its primary shortcut visible during filtering. Ctrl+R acts on the original scope. Confirmations start on Cancel and ignore typed filter text.

## Follow-up increments

1. Bring the direct Sync and Check pickers onto the same target list. Keep the CLI selection and scripting contracts stable. Add one archive overview with local, incoming and outgoing changes, conflicts and delivery status.
2. Label external requirements explicitly and keep CLI equivalents in help.
3. Add recent runs and attention counts from local evidence with freshness labels. Introduce a searchable command palette backed by the same operations. Refresh recordings after interaction review.

## Acceptance

Use fake archives and local remotes. Verify dashboard, nested checkout, explicit section, incorrect origin, ambiguous ownership, path override, absent workspace and empty archive. Check scoped actions, cancel without writes and return to the same selection. Exercise resize, keyboard navigation and terminal restoration at 120×40, 80×24 and 55×12, with both themes and no color. Keep CLI output and exit codes stable.

Review the first increment with daily users before expanding the action set.

## Engramma visual identity

Use the shared Style roles for titles, brand rules, body text, focus, muted labels and status. Reuse the application header and the > marker. Respect light, mocha, basic, ASCII icons and disabled color. Never embed a palette or terminal color codes in a screen.

The detail pane is a stack of sections in priority order. Put the active target and operational information first. Additional information, statistics and a future optional Tamagotchi can fill remaining space. Collapse optional content before reducing list usability. Keep navigation, errors and actions accessible without the companion. Do not reserve empty rows, start animation timers or introduce background work for future features.
