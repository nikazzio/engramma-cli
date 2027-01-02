# Terminal app

Run `eng app` in an interactive terminal. The dashboard groups the archive, computer-wide commands, workspaces and tools. Section headings appear when there is room. Opening it reads local data only. `eng app sync` and `eng app check` open the same tree.

Inside a registered checkout, the app opens with that repository selected. Engramma checks the checkout location and its origin. Outside a recognized checkout, including an ambiguous match, `eng app` opens **Overview**. The direct Check and Sync menus start on Archive when there is no current repository. Explicit sections such as `eng app log` open directly.

## Find the next action

Overview puts blocked checkouts first, followed by decisions, updates and local changes. Each entry names its owner and the reason to review it. The selected entry explains the effect and shows the available action. Local results appear as background scans finish. Opening Overview, moving through the list and filtering leave managed files untouched and never contact remotes.

**How recent is this?** A local scan can read old Git references. Its age tells you when Engramma read them. Archive branch entries show the age of the last fetch when available. Press `r` to scan locally, `f` to refresh the archive or open a repository and press `c` to check its remote.

- Tab moves from the tree to the findings, then to the command bar and back to the tree. Shift+Tab reverses the order. Use Left and Right to choose a command and Enter to run it. Esc returns to the finding. Read-only explanations stay visible without taking focus.
- Use Up and Down to select an item. Press `/` to filter by owner or cause and Enter to keep the filter.
- Press Enter on a finding to open its owner. For a file change, press Right to inspect the matching files, then Space to read the diff.
- Use the shortcut shown for the selected item. For example, `o` compares the repository addresses and `s` previews a repository sync. Writes still require confirmation.
- Esc goes back, clears an active filter or returns to the tree. Select **All workspaces + shared** in the tree for computer-wide operations.

For example, filter for `worker` in the [sample app](#try-the-app-on-sample-data). Select **platform / worker** and press `o` to compare the registered address with the checkout’s origin. Esc cancels the repair and returns to the filtered list. After a successful repair the active warning clears. **Last check** still shows the earlier result for that session.

## Move and run commands

The dashboard shows the tree, the selected target’s files and the details of the current file. During an operation the middle column lists actions or results and the right column explains the selected row. The breadcrumb names the selected workspace and repository. Narrow windows show the list or the details, one at a time.

| Key | Effect |
|---|---|
| Up, Down | Move the `>` marker, or scroll the details |
| Page Up, Page Down | Move one page through the tree or findings. The range above the tree counts selectable items. |
| `[`, `]` | Collapse or expand all workspaces. Collapsing from a repository selects its workspace. |
| Tab, Shift+Tab | Cycle through available areas in either direction. Skip empty lists and read-only details that fit on screen. |
| Right | Expand a closed workspace. Enter the file list only when it has rows. Inside a diff, move to the next file |
| Space | In the file list, open a full-screen diff. Press again to return to the current file |
| `l` | Open the read-only run log from Sync results. Scroll with Up and Down. Esc returns to the same result |
| `v` | Reopen the last check on this row during the current session |
| Left | In a diff, move to the previous file. In the file list, return to the tree |
| Esc | Go back. On the dashboard, press Esc twice to quit |
| While you type a text | Arrows, Home and End move the cursor. Enter confirms, Ctrl-U clears and Esc goes back |
| Enter | Run the chosen command. In the tree, open or close a workspace |
| `s` `c` `a` | Preview sync, run a check or open Archive actions for the selected row |
| `f` | Refresh the archive state from its remote |
| `r` | Scan local checkouts again |
| `n` | Add a workspace |
| `+` | Add a repository to the selected workspace |
| `:` | List all commands |
| `/` | Find a row, including repositories in closed workspaces |
| `!` | In a report, show only what needs attention |
| `?` | Help |

Commands with shortcuts show the key beside the label. The line under the bar names the suggested next step and its reason. Select a workspace to target all its repositories. **All workspaces + shared** covers the shared files and every workspace present, for both check and sync. **Shared files**, the row below it, covers only what every computer uses: rules, agent settings, skills and programs.

Press `:` on the dashboard to list every command of the selected row and of the whole app, such as **Sync studio/catalog-api**, **Settings** or **Help**. Type to filter and press Enter to run one. It does the same as its button or shortcut, with the same confirmations. Esc clears the filter, then goes back to the same row. While you type in the filter of the tree, `:` is text.

## The same commands in the shell

The app and the CLI run the same operations on the same files.

| In the app | In the shell |
|---|---|
| Check | `eng check <ws> [--repo <repo>]` |
| Sync, before you apply | `eng sync <ws> [--repo <repo>] --dry-run` |
| Apply sync | `eng sync <ws> [--repo <repo>]`, then `y`, or `--yes` |
| Use registered address | `eng repair <ws> <repo>` |
| Sync, on All workspaces + shared | `eng sync` |
| Sync, on Shared files | `eng sync shared` |
| Choose version | `eng conflicts <ws>` or `eng conflicts shared` |
| Inspect a repository | `eng diff <ws> --repo <repo> --patch` |
| Archive differences | `eng diff <ws> --patch` |
| Save and send | `eng save <ws> --require-push` |
| Save locally | `eng save <ws> --no-push` |
| Save everything and send | `eng save --require-push` |
| Save everything locally | `eng save --no-push` |
| Send saved commits | `eng save --push-only` |
| Refresh state | `eng receive --dry-run` |
| Receive | `eng receive` |
| New workspace | `eng new <ws> [directory]` |
| Add repository | `eng add <ws> <url> [branch]` |
| Update Engramma | `eng update` |
| Logs | `eng log browse` |
| Settings | `eng config set <key> <value>` or `eng config unset <key>`, with `--shared` for every computer |

After a dashboard sync, the app checks the same target using the references just fetched. The shell equivalent for one workspace is `eng check <ws> --local`.

## Inspect changes without syncing

Select a workspace, repository, the archive or shared files. The inspector compares local files and the last fetched references. Moving through the tree never fetches or marks a review as read. Press `c` to check the selected target against its remotes.

On terminals with mouse reporting, hover over either divider in the three-column dashboard to highlight it. Hold the left mouse button and drag to resize. A double line marks the active divider. Release to save the proportions on this computer. The tree keeps at least 28 columns and each working pane keeps at least 32. Narrow windows use automatic sizing. Hold Shift while dragging to select text in terminals that support it.

Run `eng app --timings` to see the first frame, first result, time waiting for input and cumulative phase durations after you exit. The first result is the first visible Overview finding or a completed scan. Worker tasks can overlap.

At 140 columns and 18 rows, the tree, file list and details fit side by side. At 76 columns, the tree stays visible. Right opens the file list beside it, then Space opens the diff. In smaller windows Right opens the file list on its own. Space works only in the file list and the diff. Change **Settings → Appearance & output → layout** or run `eng config set layout split` to prefer two panes. Use `auto` to restore automatic sizing.

In the sample app, expand **platform** with Right and select **gateway**. The first file is an incoming change to `README.md`. Press Right and Down to select the outgoing archive note. Press Space to read the diff. Left and Right switch between files with a diff. Up and Down scroll the text. Press Esc to return to the file list and Esc again to return to the tree. Select **worker** to compare its current and registered Git addresses. Press `c` to check the mismatch before deciding whether to repair it.

The detail column identifies the owner above the file path. **REPO** shows the workspace and repository together. **WORKSPACE** covers workspace-wide files, including workspace memory. **SHARED FILES** applies across workspaces. The lines below explain what changed and where. Large patches, binary files and potentially sensitive files may show an explanation instead of the diff. File markers mean added (`A`), modified (`M`), deleted (`D`) or unmerged (`U`).

## Read the state at a glance

| Symbol | Meaning |
|---|---|
| `●` | Local changes, or archive files to save |
| `↑` | Outgoing commits. A workspace or full sync sends the archive branch. A repository sync leaves it local. You push your own project code separately. |
| `↓` | Commits to receive |
| `▲` | Needs attention |
| `○` | Not on this computer, or not cloned |
| `✔` | Clean |

In a window with at least 24 rows and 76 columns, the header of every screen shows where the archive is on this computer, its remote repository and branch, and what is waiting to be saved, sent or received. `as of 2 days ago` is the age of the last successful refresh.

At 76 columns or wider, the details show the facts for the selected row: checkout changes, archive files to save, programs to install, and the latest recorded check and sync. Repository counts use local Git references. ASCII icons are available in Settings.

Select **All workspaces + shared** for the sum:

- **Needs attention** names each place with a problem and its reason, such as a checkout that points to another address or programs to install. It comes from the local scan and shows its age. Press `r` to scan again.
- **Last runs** shows the outcome and the age of the latest check and sync. When a run did not cover everything, its target follows.
- **Run history** counts how many recorded runs ended well, without warnings, failures or something left to solve. Previews stay out. It appears when the window has room for it.

A workspace, a repository and **Shared files** show the last check and sync run specifically for that selection. For example, a check of all of `studio` can report five problems without assigning those five to each repository. The workspace and computer panels name the affected checkouts and show their local changes and pending commits. If neither operation has a recorded run for the selection, the panel says so. The `logs_keep` setting decides how many runs stay.

## Save, send and sync

The archive is a Git repository on this computer with a copy on its remote, such as GitHub. Saving and sending are separate steps.

| Word in the app | Git operation | Where the change goes |
|---|---|---|
| Save | commit | This computer only |
| Send | push | The archive remote, for your other computers |
| Receive | fetch and fast-forward | From the remote to this computer |
| Refresh | fetch | Updates the counts. Files and commits stay as they are |

| Action | Contacts the remote | Changes files or commits |
|---|---|---|
| Open the app, `r` | No | No |
| `n` New workspace, `+` Add repository | No | Changes files in the archive folder, without a commit |
| `c` Check | Selected project remotes and, outside single-repository scope, the archive | Updates Git references |
| `f` Refresh state | Archive only | No |
| `s` before you apply | Selected project remotes and, outside single-repository scope, the archive | Updates Git references |
| Apply sync on a repository | Selected project only | Updates the checkout and links local context |
| Apply sync on a workspace or all workspaces | Archive and selected repositories | Receives archive changes, updates code, saves and pushes archive commits |
| Receive the archive | Archive only | Fast-forwards the archive. Project code stays as it is |
| Save locally | No | One commit in the local archive |
| Save and send | Archive only | One commit, then a push of the archive branch |
| Send saved commits | Archive only | Pushes existing commits. Later edits stay local |

If a refresh fails, the previous state and its age stay on screen.

## Try the app on sample data

From a source checkout, run `make app`. It builds the current code and opens the app in a temporary home with local Git remotes. Leaving the app deletes the data. Use `make app SAMPLE=large` to try Overview with 12 workspaces and 55 repositories. Use `make app SAMPLE=offline` to reopen a failed comparison and press `c` to check the restored local remote. The first archive push is rejected on purpose so that you can retry it. `make app SAMPLE=diverged` starts with new commits on both sides of the archive, and `make app SAMPLE=incoming` with a commit to receive.

## Add workspaces and repositories

Press `n`, or choose **New workspace** on **All workspaces + shared**. Enter the name, then the directory of the code relative to the workspaces root. The directory is optional: the screen shows the one that Enter keeps. When a name is invalid or already in use, the screen gives the reason and you can correct it there.

Select a workspace and press `+`. Enter the Git address, then the main branch. The branch is optional: without it, sync uses `develop` if it exists, otherwise `main`.

Both end on a confirmation that lists the effects, with the focus on **Cancel**. Esc goes back one question and keeps what you typed. The dashboard then selects the new row and names the next step: add a repository, then **Sync** to clone it. The new files wait in **Archive actions** until you save them.

## Update Engramma

Open **Update Engramma** or run `eng app update`. The app contacts the release server only from this screen. When a later version is available, the screen shows it beside the installed one. Choose **Install** to download the release, verify its checksum and install it. The progress bar counts completed steps, including download, verification and installation. The previous version is kept beside the new one.

After an update, read the release notes and close the app from the same screen. Open it again to use the new version. If a download or a checksum fails, or you press Ctrl+C, the screen gives the reason and the installed version stays. When the update of an installation clone stops halfway, open the screen again and choose **Finish update**.

## Review the archive

To inspect files, select **Archive**, press Right and use Up and Down. Space opens the diff. The global counts in the header cover the entire archive.

To plan an operation, press `a`. **Archive actions** lists the available operations. Up and Down change the preview. In a single pane, press Enter to see the preview. Before a save, send or receive, Enter opens a confirmation with **Cancel** selected. Press Esc to go back without applying it. The save preview lists every file. In the confirmation, scroll with Up and Down to review long lists. If the remote changes during Receive, the app stops and shows an updated preview before applying any new commits.

| Selection | What the action affects |
|---|---|
| Unsaved archive file | **Save locally** commits the entire workspace or shared group that owns the file. The commit stays on this computer. |
| Archive file to send | **Send** pushes every saved commit on the archive branch, including earlier commits from other workspaces. Unsaved edits stay local. |
| Archive file to receive | **Receive** updates the whole local archive and its linked files. Project code stays unchanged. |
| All eligible changes | **Save everything** makes one commit per group. When the label includes **and send**, it also pushes the archive branch. |
| Refresh | Updates remote counts without changing files. |

From a workspace, repository or **Shared files**, the preview stays within that selection. If saving would include other files in the workspace, choose **Open whole archive** to review the wider scope. This step also makes branch operations available. Files outside eligible groups require Git.

Engramma checks the reviewed files again before saving. If a file changed, return to the file list and inspect it again. A change during the commit or a failed push leaves the commit on this computer. **Last operation** opens the run log.

When both sides have new commits, sending pauses. The preview explains how to align the archive and identifies files changed on both sides.

The direct commands are `eng save studio --require-push` and `eng save --push-only`.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="assets/engramma-demo.png">
  <img loading="lazy" src="assets/engramma-demo.gif" alt="The CLI previews an archive change, retries a rejected push, and checks delivery.">
</picture>

## Sync

1. Select the target and press `s`. On a repository, Engramma checks only that project remote. It uses the local archive for context and leaves archive commits and pending pushes alone.
2. Read **Summary**. Review the project names, changes and warnings. For wider syncs, **Outgoing archive files** lists changes in pending archive commits. These can belong to other workspaces. Engramma never pushes project code.
3. If the app verifies that a single repository is up to date and there is no other work, choose **Back**. Otherwise, move from **Cancel** to **Apply sync** and press Enter. Esc closes the screen without changes.

On wide terminals, the right column shows progress during checks and syncs. Two-pane layouts show it below the tree. A short terminal gives the activity more space.

Even when the commits match, **Apply sync** stays available if there are finished branches to review. If the remote is unreachable, the preview warns you that it could not verify the checkout.

A repository that points to an unexpected address is skipped, and the others go on. **Fix address** starts the repair. Confirm with **Use registered address**. When it is the only target, the sync starts after the correction.

If receiving the archive changes the selected repositories or their destinations, the app asks for a new confirmation before touching the checkouts. After you close the results, the dashboard keeps the sync outcome visible while a local check updates the badges.

The tree refreshes before the results appear. Only the selected checkouts are scanned again. A single repository result shows its outcome and path directly. Wider runs include a summary, repository rows and archive delivery. Esc returns to the dashboard. Press `l` to read the run log. After a rejected push, `p` sends the recorded commits again. When repositories have finished branches, sync asks about all of them once at the end of the run. Every branch of the list starts selected: Space keeps one, Enter opens the confirmation and Esc keeps them all. In the shell, `eng sync` prints the same list: `y` deletes the branches, `n` keeps them and `c` opens this selection.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="assets/engramma-app.png">
  <img loading="lazy" src="assets/engramma-app.gif" alt="Filter Overview, highlight Review address with Tab and Right, inspect incoming code, preview a repository sync and read an archive diff.">
</picture>

| What you want to do | Direct command |
|---|---|
| Preview a named workspace | `eng sync studio --dry-run` |
| Sync one repository | `eng sync studio --repo catalog-api` |
| Give an agent a structured preview | `eng sync studio --repo catalog-api --dry-run --json` |

## Check and read past runs

Select a workspace or repository and press `c`, or select **Shared files** for what every computer uses. A check compares this computer with the archive and the remotes. Branches and files stay as they are. When a remote cannot be reached, the result says so. On wide terminals the tree stays on the left, the selected finding is highlighted in the middle and its details appear on the right. Use Up and Down to move through findings, `/` to search and Tab to scroll long explanations. A narrow terminal uses the full screen for the report. The results are grouped by severity, and the last groups list what passed and the log.

Press Left or Esc to return to the tree. Press `v` on the same target to reopen the previous results at the selected finding. This view is read-only. Press `c` for fresh results and actions. **Last check · findings** keeps the explanations and next steps on the checked row during this app session. Workspace and computer checks also update findings on the repositories they inspect. Archive-wide findings such as pending pushes appear on the Archive row. A new check of a row replaces its previous findings. After closing the app, use **Logs** to find earlier runs.

Overview can restore remote check times and selected context warnings for up to 30 days. A failed check preserves the last successful fetch. A comparison older than a day is marked stale. A local scan uses current tracking references and leaves remote failures in place. Switching archives or changing the checkout origin prevents reuse of an unrelated comparison.

For example, if Claude Code might miss `deploy.md` in `studio/catalog-api`, open `workspaces/studio/memory/catalog-api/MEMORY.md` in the archive. Add `[Deployment notes](deploy.md)` if the note is still relevant, then press `c` again.

Each finding explains the problem and how to solve it:

- **Sync solves this.** The **Sync** command handles it: new commits to receive, archive files to save and send, a missing clone, link, note, Git exclusion or program that mise installs.
- **It needs a decision.** For a checkout that points to another address, **Use registered address** corrects it after verifying that both addresses hold the same project.
- **The same file has two versions.** **Choose version** shows the archive and the computer version side by side and keeps the one you pick. For a [merged settings file](multi-computer.md#merged-settings) it compares one key at a time. Both are backed up first. If either file changes while you compare them, reopen the comparison before choosing.
- **It needs a change from you.** The details show the command or the file to edit. When one command solves it, press `y` to see it alone and copy it. Enter goes back.
- **Work that exists only here.** Uncommitted files and local branches of a project stay as they are until you commit or push them.

**Check again** repeats the check. After applying a sync, the app returns to the dashboard with the sync outcome and refreshes the local status.

Use `eng status` for direct CLI status. [Check and status commands](commands.md#inspect)

Open **Logs** or run `eng app log`. Runs are grouped by day. The details show the summary, any warnings and the full log. Press Tab to scroll them. If a push failed, `p` sends the same commits without repeating the sync. From the CLI, list IDs with `eng log browse --ids`, read one with `eng log <id>`, or retry its failed push with `eng save --push-only --run <id>`. [Logs and troubleshooting](commands.md#read-the-log) · [Troubleshooting guide](troubleshooting.md)

## Settings

Open **Settings** to see the value in use of each setting and where it comes from: a variable, this computer, the shared settings or the default. Press Tab to choose on the right. A setting with a fixed list shows its values, with the default marked. For a number or a path choose **edit** and type the value. **Share … with every computer** writes the value in use to the archive, **Stop sharing** removes it, and **Remove from this computer** goes back to the shared value or the default. [Configuration](configuration.md)

## Find context and add notes

Open **Search & notes → Search** to search the entire archive or one workspace. Choose **All context**, **Instructions**, **Notes**, or **Memory**, then type a query. Open a result to read the matching line and its location. The direct command is `eng search`.

Open **Search & notes → Add note** and choose a workspace or one repository. Enter the note, verify its destination, and choose **Save note locally** in the command bar. Cancel returns to the text. Use **Archive actions** or `eng save <workspace>` when you are ready to send it. The direct command for recording a note is `eng note <workspace> [repo] <text>`.

## Help

Open **Help** and press `/` to filter the list by command name. Select a command to read its description, syntax and example. Esc clears the filter. Press `?` in a work screen for its help topic or key shortcuts. From the CLI, use `eng help <command>` for syntax and examples. [Command reference](commands.md)
