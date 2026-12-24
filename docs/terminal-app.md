# Terminal app

Run `eng app` in an interactive terminal. The dashboard lists the archive, your workspaces and their repositories. Opening it reads local data only. `eng app sync` and `eng app check` open the same tree.

Inside a registered checkout, the app opens with that repository selected. Engramma checks the checkout location and its origin. Ambiguous or unrelated checkouts start on the archive. Explicit sections such as `eng app log` open directly.

## Move and run commands

| Key | Effect |
|---|---|
| Up, Down | Move the `>` marker |
| Right, Left | Open or close a workspace, or go back |
| Enter | Focus the buttons of the selected row, then run the chosen one |
| `s` `c` `a` | Sync, check or review the archive for the selected row |
| `f` | Refresh the archive state from its remote |
| `r` | Scan local checkouts again |
| `/` | Find a workspace or repository, including closed ones |
| `?` | Help |
| Esc | Go back. On the dashboard, press it twice to quit |

Every button shows its shortcut. The recommended one has the focus first. Select a workspace to target all its repositories. **All local workspaces** skips absent ones, and its check includes this computer.

## Read the state at a glance

| Symbol | Meaning |
|---|---|
| `●` | Local changes, or archive files to save |
| `↑` | Commits to send |
| `↓` | Commits to receive |
| `▲` | Needs attention |
| `○` | Not on this computer, or not cloned |
| `✔` | Clean |

At 76 columns or wider, a panel on the right shows the facts for the selected row: checkout changes, archive files to save, and the latest recorded check and sync. Narrow terminals show the details below the list when they fit, and the buttons in place of the list. Repository counts use local Git references. ASCII icons are available in Settings.

## What contacts the remote

| Action | Contacts the remote | Changes files or commits |
|---|---|---|
| Open the app, `r`, `c` | No | No |
| `f` | Archive only | No |
| `s` before you apply | No | No |
| Apply sync | Archive and selected repositories | Yes |
| Save and send | Archive only | Commits and sends the archive |

If a refresh fails, the previous state and its age stay on screen.

## Try the app on sample data

From a source checkout, run `make app`. It builds the current code and opens the app in a temporary home with local Git remotes. Leaving the app deletes the data. The first archive push is rejected on purpose so that you can retry it. `make app SAMPLE=diverged` starts with new commits on both sides of the archive.

## Review the archive

Press `a`. The header compares this computer with the remote. The list groups the files to save, to send and to receive, including the shared configuration. The panel shows the previous text beside the current one. Narrow panels use one column. Press Right to give the difference the whole window.

- **Save and send** commits the files of the selected area and sends the archive branch. The branch can include earlier commits from other workspaces.
- **Send** delivers existing commits and leaves later edits local.
- **Refresh** updates the remote state.

Saving stops if the archive changes after the review. If a delivery fails, the commit stays on this computer. Files outside workspaces and the shared configuration are listed, and you commit them with Git.

When both sides have new commits, sending is paused. The first row explains how to align the archive and lists the files changed on both sides. Saving keeps a local commit.

The direct commands are `eng save studio --require-push` and `eng save --push-only`.

![The CLI previews an archive change, retries a rejected push, and checks delivery.](assets/engramma-demo.gif)

## Sync a workspace or repository

1. Select the target and press `s`.
2. Read the effects on code and archive. **Show details** or Tab opens the full report. A missing repository is cloned from its configured remote.
3. Move from **Cancel** to **Apply sync** and press Enter. Esc closes the screen without changes.

If receiving the archive changes the selected repositories or their destinations, the app asks for a new confirmation before touching the checkouts. A blocked sync has no apply button.

In the results, open a row for details. **Ctrl+R** opens the run log or starts a retry, as shown in the shortcut bar. If Sync offers local branch cleanup, Space selects branches and Enter opens a confirmation. Esc keeps the branches.

![Open Sync from the terminal menu, preview the clone of studio/catalog-api and cancel at confirmation.](assets/engramma-app.gif)

| What you want to do | Direct command |
|---|---|
| Preview a named workspace | `eng sync studio --dry-run` |
| Sync one repository | `eng sync studio --repo catalog-api` |
| Give an agent a structured preview | `eng sync studio --repo catalog-api --dry-run --json` |

## Check and read past runs

Select a workspace or repository and press **c**, or open **Check this computer** from the dashboard. In a report, use Tab to focus on items that need attention. Open a result to see its details and the suggested next step.

When a checkout is missing, choose **Preview sync · studio/catalog-api** in the top-level Check report to inspect the proposed clone. Check also offers a workspace preview for registered workspaces absent from this computer. Opening a preview does not apply the plan. After you close the preview or results, the app runs the original check again.

For unsaved workspace changes, choose **Review archive changes**. If the archive is ahead and a recorded push failure still matches the branch, commits and destination, choose **Retry push** and check the run ID before confirming. This sends existing commits and leaves later edits local.

Other suggestions can still require a shell. Use `eng status` for direct CLI status. [Check and status commands](commands.md#inspect)

Open **Run history** or run `eng app log` to select a run and see its **Summary**, **Details**, or **Warnings and errors**. From the sync result, **Open run log** opens the same record. If the push failed, use **Retry push** there or from the history entry to send the same commits without repeating the sync. From the CLI, list IDs with `eng log browse --ids`, read one with `eng log <id>`, or retry its failed push with `eng save --push-only --run <id>`. [Logs and troubleshooting](commands.md#read-the-log) · [Troubleshooting guide](troubleshooting.md)

## Settings

Open **Settings** to see effective values and their sources. In **Appearance & output**, select **theme** or **icons**, choose a value, then preview and save the preference. Use **Reset to default** to remove the local override. An environment variable can still take precedence. [Configuration](configuration.md)

## Find context and add notes

Open **Search & notes → Search** to search the entire archive or one workspace. Choose **All context**, **Instructions**, **Notes**, or **Memory**, then type a query. Open a result to read the matching line and its location. The direct command is `eng search`.

Open **Search & notes → Add note** and choose a workspace or one repository. Enter the note, verify its destination, and choose **Save note locally**. Use **Review archive** or `eng save <workspace>` when you are ready to send it. The direct command for recording a note is `eng note <workspace> [repo] <text>`.

## Help

Open **Help** to filter offline topics by command or keyword. Press `/` within a topic to find text on that page. Press `?` in a work screen for its help topic or key shortcuts. From the CLI, use `eng help <command>` for syntax and examples. [Command reference](commands.md)
