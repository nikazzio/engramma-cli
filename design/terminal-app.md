# Dashboard and workspace navigation

## Decision

Open the dashboard on Overview by default. Keep the tree on the left, findings in the middle and the selected impact and next step on the right. When there are no findings, keep focus on the tree. From a registered checkout, open its workspace with the current repository selected. Left selects the parent workspace, then collapses it. Keep other expanded branches open. Esc twice exits the dashboard. Resolve this shortcut only on startup, so Back cannot reopen the workspace. Explicit entry points such as `eng app log` and direct shell commands keep their own behavior.

## Local diagnostics

Build typed checkout states once per dashboard visit. Run local Git validation and status reads on a worker and share each result across the repository, workspace and overview. Discard late worker replies from previous visits. Restore check timestamps and context warnings only for the matching archive, computer and target. Press r for a fresh local scan. Full workstation diagnostics and remote refresh remain explicit. Filter across closed branches and reveal the selected child on clearing the filter.

## Dashboard

    Overview                     Filter local findings and open the affected target
    Archive                      Review, save, send, refresh
    All workspaces + shared  Sync or check the shared files and every workspace, add a workspace
      Shared files               Sync or check what every computer uses
    studio                       Workspace scope, add a repository
      catalog-api                Single repository scope
    Logs, Settings, Search & notes, Update Engramma, Help

The tall header names this computer, the archive folder, the remote and the counts between them. It is shared by every screen and needs 24 rows and 76 columns. A panel never repeats facts already in the header.

All workspaces + shared holds the sum: what needs attention and where, the last check and sync, and how the recorded runs ended. Every fact comes from the local scan or the run logs and shows its age. State an absent fact in words, never as zero. An unfinished scan is not a clean one. Workspaces, repositories and the shared files show their own last runs. Keep note contents out of summaries and automatic previews. Show the selected patch only on an explicit inspection request.

Opening the dashboard or moving the selection must never fetch, clone, push, apply settings, contact the release server or mark a review as read. Show absent workspaces explicitly and exclude them from the local scope.

Resolve the current Git root once. Compare the canonical checkout location with registered destinations including workstation path overrides. Require a valid origin and one unambiguous owner. Fall back to the dashboard for unregistered nested repositories, unrelated clones, missing origins and ambiguous paths. Never infer ownership from a folder name or remote URL alone.

## Interaction

The breadcrumb identifies the screen. A separate line shows the operation target throughout the workspace, preview, confirmation and results. Budget space for each name independently in narrow terminals. Highlight the current screen using the existing focus role. Keep explicit workspace and repository labels when color is off.

- Keep the tree’s section gaps stable when workspaces expand. Put the visible range on the separator and count only selectable rows. Page navigation accounts for headings and gaps.
- In Overview, Tab visits the tree, findings and commands. Skip the explanation pane when it only displays text. Keep the selected owner when entering the command bar.
- Highlight a hovered divider and distinguish an active drag without relying on color. Save proportions on release and use the automatic layout in narrow terminals.
- Use one structure on every screen: list, details, command bar. Tab moves between them. Left and Esc go back. Space temporarily expands the file diff and restores the previous focus.
- Up and Down move or scroll. Right opens files for the selected scope and then the diff. Discard late inspection results when the selection changes. Enter runs a command and opens or closes a workspace.
- Every command has a shortcut and an equivalent `eng` command. The bar states the suggested next step and its reason. Never evaluate text from a diagnostic as a shell command.
- Use one vocabulary. Save is a commit on this computer. Send is a push. Refresh is a fetch. Show the Git word beside the plain one before a write.
- Use one set of symbols for repositories and archive: changed, to send, to receive, attention, absent, clean.
- Colon lists all commands: those of the selected row, then those of the whole app, with the target in the label. Build the list from the buttons and rows of the dashboard, so that a command never exists only there. Choosing one follows the same path as its button, with the same confirmations. Letters filter at once.
- Slash enters filter mode. While editing, letters are text. Esc clears the filter before leaving the screen. Keep the selection when returning from a report.
- Show a persistent shortcut bar. Keep the right pane aligned through dashboard, workspace, target actions and report lists at 76 columns or wider. Stack the context below the list on narrower boards with at least 17 rows. Give full details and confirmations the whole width. Compact screens retain the current target, status, range and shortcuts. Color is supplementary to labels and the selection marker.
- Confirm writes explicitly. Keep the existing confirmation if archive reception changes the reviewed selection. After an interrupted operation, show what completed and which actions are safe to retry.

## Check and sync

The quick look uses local data. A check answers whether this computer matches the archive and the remotes, so it fetches references and never says that all is in place when a remote was not reached. A sync plan starts from the same fresh references. The app and the CLI show the same steps and apply nothing before an answer or `--yes`.

## Confirmations and reports

Show the effects of a write on one screen. Group the interactive plan by effect and omit empty transfers. Keep numbered steps in the full CLI plan. The focus starts on Cancel and typed text has no effect. Hide the apply button when the steps do not fit or the sync is blocked.

Check, Sync, Logs, Settings and Help share one report. Each check finding says whether sync solves it, a decision is needed or the user has to act. A running operation lists its steps, and its log stays available in the result. Repeat the check after an action or a sync and report the recorded outcomes.

Bind a save to the reviewed contents. Compare a listing built in a temporary index under the archive lock, then compare the commit before sending it.

## Questions

Adding a workspace or a repository asks one thing per screen, then uses the shared confirmation. An optional answer says what Enter keeps. The command code checks each answer, and its reason appears above the text, which stays editable. The arrows move the cursor inside the text. Esc goes back one question with the draft. The dashboard selects the new row and names the next step.

## Program update

Update Engramma is a row of the dashboard. Entering it reads the published releases on the progress screen, and the shared confirmation shows the installed and the latest version. The operation holds the update lock until the screen closes. After the switch the running process is still the previous program, now in the backup directory, so the result has one button that closes the app. A failure or a cancellation returns to the dashboard and says which version is installed.

## Acceptance

Use fake archives and local remotes. Verify dashboard, nested checkout, explicit section, incorrect origin, ambiguous ownership, path override, absent workspace and empty archive. Check scoped actions, cancel without writes and return to the same selection. Exercise resize, keyboard navigation and terminal restoration at 120×40, 80×24 and 55×12, with both themes and no color. Keep CLI output and exit codes stable.

Review the first increment with daily users before expanding the action set.

## Engramma visual identity

Use the shared Style roles for titles, brand rules, body text, focus, muted labels and status. Reuse the application header and the > marker. Respect light, mocha, basic, ASCII icons and disabled color. Never embed a palette or terminal color codes in a screen.

The detail pane is a stack of sections in priority order: target and warnings, state, then optional sections such as statistics. A dashboard row declares its optional sections apart from the others. Each appears only when the whole panel fits without scrolling, and the last one is dropped first. An optional companion is one more section at the end of that list. Keep navigation, errors and actions accessible without the companion. Do not reserve empty rows, start animation timers or introduce background work for future features.
