# Terminal app

Run `eng app` in an interactive terminal to open Engramma. The menu shows the selected archive, local files to save, and pending commits based on the last known remote references. Open **Sync**, **Check**, **Run history**, **Settings**, **Search & notes**, or **Help**. To open Sync directly, use `eng app sync`. The **Setup Wizard** is a separate workflow available with `eng setup --wizard`.

The header shows the current path, scope and summary. The selected row has a `>` marker even with color disabled. Use Up and Down to select an action, then Enter or Right to open it. In workspace and repository lists, type to filter the names. Use Left or Esc to go back in a scope chooser or report. The footer shows the keys available on the current screen.

## Sync a workspace or repository

1. Open **Sync**. Choose **Sync all workspaces on this computer** or **Choose a workspace**.
2. Select an entire workspace or one repository. A registered workspace can be **Not on this computer**. A repository marked **Not cloned** will be cloned from its configured Git remote if you apply the sync.
3. Read the local preview. Open a repository for its destination and planned actions. A real sync checks the remote again. Downloading and pushing the private archive can also carry changes outside a selected repository.
4. Choose **Review and apply sync** and confirm the named scope. Press Esc to close the preview. If you selected a workspace or repository, you return to that workspace and can choose another repository or open **Review archive changes**.

If Sync offers local branch cleanup, Space selects branches. Enter opens a confirmation. Esc keeps the branches.

If receiving the archive changes the selected repositories, their configuration, or their destinations, Sync opens an updated preview for confirmation before touching the checkouts.

When the operation finishes, open workspace or repository rows for details. The archive delivery row shows whether a push was confirmed.

![Open Sync from the terminal menu, preview the clone of studio/catalog-api and cancel at confirmation.](assets/engramma-app.gif)

| What you want to do | Direct command |
|---|---|
| Preview a named workspace | `eng sync studio --dry-run` |
| Sync one repository | `eng sync studio --repo catalog-api` |
| Give an agent a structured preview | `eng sync studio --repo catalog-api --dry-run --json` |

## Review archive changes

From **Sync → Choose a workspace**, select a workspace, then open **Review archive changes**. **To save** lists the workspace files changed locally. **To send** and **Incoming** use the last fetched archive references and cover the entire archive branch.

Choose **Save and push** to commit the reviewed workspace changes and attempt delivery without updating the checkouts. If delivery fails, the commit stays local. Reopen **Review archive changes** and choose **Retry push** to send existing commits to the configured push destination, leaving later edits untouched. The direct commands are `eng save studio --require-push` and `eng save --push-only`.

![The CLI previews an archive change, retries a rejected push, and checks delivery.](assets/engramma-demo.gif)

## Check and read past runs

Open **Check** and choose the computer, a workspace, or one repository. In a report, use Tab to focus on items that need attention. Open a result to see its details and the suggested next step. Use `eng status` for direct CLI status. [Check and status commands](commands.md#inspect)

Open **Run history** or run `eng app log` to select a run and see its **Summary**, **Details**, or **Warnings and errors**. From the sync result, **Open run log** opens the same record. If the push failed, use **Retry push** there or from the history entry to send the same commits without repeating the sync. From the CLI, list IDs with `eng log browse --ids`, read one with `eng log <id>`, or retry its failed push with `eng save --push-only --run <id>`. [Logs and troubleshooting](commands.md#read-the-log) · [Troubleshooting guide](troubleshooting.md)

## Settings

Open **Settings** to see effective values and their sources. In **Appearance & output**, select **theme** or **icons**, choose a value, then preview and save the preference. Use **Reset to default** to remove the local override. An environment variable can still take precedence. [Configuration](configuration.md)

## Find context and add notes

Open **Search & notes → Search** to search the entire archive or one workspace. Choose **All context**, **Instructions**, **Notes**, or **Memory**, then type a query. Open a result to read the matching line and its location. The direct command is `eng search`.

Open **Search & notes → Add note** and choose a workspace or one repository. Enter the note, verify its destination, and choose **Save note locally**. Use **Review archive changes** or `eng save <workspace>` when you are ready to send it. The direct command for recording a note is `eng note <workspace> [repo] <text>`.

## Help

Open **Help** to filter offline topics by command or keyword. Press `/` within a topic to find text on that page. Press `?` in a work screen for its help topic or key shortcuts. From the CLI, use `eng help <command>` for syntax and examples. [Command reference](commands.md)
