# Troubleshooting

Start with the run summary. It groups problems, local work and warnings. Review the locations and the next step shown with each diagnosis. Run `eng check --browse` to inspect a diagnosis and its remedy by repository. Use `eng log` for operation details.

## Installation and upgrades

| Message | What to check |
|---|---|
| `The installed package has local changes` | Compare your changes with the published package and preserve them separately before reinstalling. |
| `CLAUDE.local.md already exists` | Review the personal file before changing it. Engramma leaves its contents intact. See [Claude Code](agents.md#claude-code). |

## Archive

| Message | What to check |
|---|---|
| `Archive not configured` | Run `eng init` for a new archive or pass its path or URL to `eng setup`. |
| `Invalid archive` | The selected directory must be a Git root containing `workspaces/`. |
| `No remote configured` | The archive stays on this computer. To share it, add a private remote and set an upstream with `git -C <archive> push -u origin main`. |
| `must be converted` | The archive has no [`engramma.toml`](archive-format.md#engrammatoml). Run `eng receive` if another computer has already converted it. |
| `engramma.toml, line` or `workspace.toml, line` | Correct the named key on that line. See [Archive format](archive-format.md#the-two-toml-files). |
| `workspace.toml: is missing` | Restore the file from the Git history of the archive. The other workspaces are not affected. |
| `On the remote, engramma.toml` | The file sent by another computer is wrong. Correct and send it there, then run `eng receive` here. |
| `uses format` | Another computer has a newer release. Run `eng update` here, then sync again. |
| `Both sides changed` | Your version is saved on this computer and nothing was sent. Run the Git command in the message, then sync again. |
| `a rebase is needed` | Local and remote archive commits have diverged. Review and reconcile them with Git before retrying. |
| `Pending merge in the archive` | Resolve the pending Git merge or abort it before retrying. |
| `push failed` | The commit stays local. Use **Send recorded commits** in the app or `eng save --push-only` to retry delivery. If it still fails, check access to the configured push destination. |

## Paths and links

| Message | What to check |
|---|---|
| `different origin` | The checkout points to another address, so sync skips it and updates the others. Run `eng repair <ws> <repo>` when it is the same project. Move the folder elsewhere when it is another one, then sync to clone. Correct `workspace.toml` when the registered address is wrong. |
| `contested destination` | Read the reported owners and [correct the destination](archive-format.md#destination-checks). |
| `local file differs from engramma's` | Compare the local and archive copies. Keep needed changes before replacing the local copy. |
| `adoption interrupted` | Look at the saved original. Restore it to the path reported before retrying. |
| `is a git clone` | Move the checkout out of the notes directory and declare it under `[repos]` in `workspace.toml`. |
| `team file` or `tracked in the repo` | Use the team file or choose a different name for your personal file. |
| `merge suspended` | Compare the setting copies or use separate destinations for different archives. See [Merged settings](multi-computer.md#merged-settings). |

## Repositories and agents

| Symptom | What to check |
|---|---|
| SSH authentication failed | Load the appropriate key with `ssh-add`, then retry. |
| A repository is skipped | Check for uncommitted files, an active branch, or detached HEAD. |
| A sync was interrupted | Read the changed and pending items in the summary. If archive delivery is unconfirmed, run `eng check` before retrying. |
| The default branch is wrong | Set `branch` for the repository in `workspace.toml`, such as `api = { url = "<address>", branch = "main" }`. |
| A hostname is missing | Add the suggested entry to the hosts file. On WSL, this can be the Windows hosts file. |
| mise is missing or inactive | Install and activate [mise](tools.md#set-up-mise) in your shell. |
| A plugin or marketplace is missing | Check the declaration and run `eng sync shared`. |
| A shared skill is unversioned | Move it into the archive or list it in `ignored_skills` in `engramma.toml`. |

### Node checks

If a repository declares Node in its `.nvmrc`, open that repository before checking the version. Run `mise ls node` if it uses mise, or `node --version` to check the Node executable on your current PATH. Compare the result with the major version reported by Engramma.

Engramma runs the mise probe offline with automatic installation disabled. If the diagnostic reports a startup error, check that the named executable is available. If mise or Node reports an execution error, resolve that message in the affected repository and rerun `eng check`. Use the installation steps in [Tools](tools.md) when the required version is missing.
