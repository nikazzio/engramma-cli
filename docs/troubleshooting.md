# Troubleshooting

Start with the summary at the end of the run. It lists where the run changed something, then the messages in three groups: to fix, local changes and outdated repos, and warnings. Under each place come its messages, and under a message the command that fixes it. Use `eng log` for earlier details.

## Installation and upgrades

| Message | What to check |
|---|---|
| `Bash installation found` | Follow [Switch from Bash to Rust](getting-started.md#switch-from-bash-to-rust). The regular installer leaves an existing installation alone. |
| `Bash backup already exists` | Keep the backup. Check `eng --version` and both links with `readlink ~/.local/bin/{eng,engramma}`. If Rust is active, use `eng update` or [restore Bash offline](getting-started.md#restore-bash-offline). |
| `The installed package has local changes` | Compare your changes with the published package and preserve them separately before reinstalling. |
| `CLAUDE.local.md already exists` | Review the personal file before changing it. Engramma leaves its contents intact. See [Claude Code](agents.md#claude-code). |

## Archive

| Message | What to check |
|---|---|
| `Archive not configured` | Run `eng init` for a new archive or pass its path or URL to `eng setup`. |
| `Invalid archive` | The selected directory must be a Git root containing `workspaces/`. |
| `Local-only archive` | Set an upstream with `git -C <archive> push -u origin main` after adding a private remote. |
| `a rebase is needed` | Local and remote archive commits have diverged. Review and reconcile them with Git before retrying. |
| `Pending merge in the archive` | Resolve the pending Git merge or abort it before retrying. |
| `push failed` | The commit stays local. Check the connection and SSH key, then rerun the same save or sync command. |

## Paths and links

| Message | What to check |
|---|---|
| `different origin` | Compare the checkout’s fetch URL with its manifest entry. Sync leaves the selected projects in place. |
| `contested destination` | Read the reported owners and [correct the destination](archive-format.md#destination-checks). |
| `local file differs from engramma's` | Compare the local and archive copies. Keep needed changes before replacing the local copy. |
| `adoption interrupted` | Look at the saved original. Restore it to the path reported before retrying. |
| `is a git clone` | Move the checkout out of the notes directory and declare it in the manifest. |
| `team file` or `tracked in the repo` | Use the team file or choose a different name for your personal file. |
| `merge suspended` | Compare the setting copies or use separate destinations for different archives. See [Merged settings](multi-computer.md#merged-settings). |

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
