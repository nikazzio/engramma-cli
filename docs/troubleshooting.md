# Troubleshooting

Start with the summary at the end of the run. Use `eng log` for earlier details. The CLI quotes below are in Italian so you can match them to the output.

## Archive

| Message | What to check |
|---|---|
| `Archivio non configurato` | Run `eng init` for a new archive or pass its path or URL to `eng setup`. |
| `Archivio non valido` | The selected directory must be a Git root containing `workspaces/`. |
| `Archivio solo locale` | Set an upstream with `git -C <archive> push -u origin main` after adding a private remote. |
| `serve un rebase` | Local and remote archive commits have diverged. Review and reconcile them with Git before retrying. |
| `Merge pendente nell'archivio` | Resolve the pending Git merge or abort it before retrying. |
| `push fallito` | The commit stays local. Check the connection and SSH key, then rerun the same save or sync command. |

## Paths and links

| Message | What to check |
|---|---|
| `origin diverso` | Compare the checkout’s fetch URL with its manifest entry. Sync leaves the selected projects in place. |
| `destinazione contesa` | Read the reported owners and [correct the destination](archive-format.md#destination-checks). |
| `file locale diverso da engramma` | Compare the local and archive copies. Keep needed changes before replacing the local copy. |
| `acquisizione interrotta` | Look at the saved original. Restore it to the path reported before retrying. |
| `è un clone git` | Move the checkout out of the notes directory and declare it in the manifest. |
| `file del team` or `versionato nel repo` | Use the team file or choose a different name for your personal file. |
| `merge sospeso` | Compare the setting copies or use separate destinations for different archives. See [Merged settings](multi-computer.md#merged-settings). |

## Repositories and agents

| Symptom | What to check |
|---|---|
| SSH authentication failed | Load the appropriate key with `ssh-add`, then retry. |
| A repository is skipped | Check for uncommitted files, an active branch, or detached HEAD. |
| The default branch is wrong | Add the correct branch as the third field in `repos.txt`. |
| A hostname is missing | Add the suggested entry to the hosts file. On WSL, this can be the Windows hosts file. |
| mise is missing or inactive | Install and activate [mise](tools.md#set-up-mise) in your shell. |
| A plugin or marketplace is missing | Check the declaration and run `eng setup` for the selected agent. |
| A shared skill is unversioned | Move it into the archive or list it in `skills-ignore.txt`. |
