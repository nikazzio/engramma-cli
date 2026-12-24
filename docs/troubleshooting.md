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
| `Local-only archive` | Set an upstream with `git -C <archive> push -u origin main` after adding a private remote. |
| `a rebase is needed` | Local and remote archive commits have diverged. Review and reconcile them with Git before retrying. |
| `Pending merge in the archive` | Resolve the pending Git merge or abort it before retrying. |
| `push failed` | The commit stays local. Use **Send recorded commits** in the app or `eng save --push-only` to retry delivery. If it still fails, check access to the configured push destination. |

## Paths and links

| Message | What to check |
|---|---|
| `different origin` | The checkout points to another address, so sync skips it and updates the others. Run `eng repair <ws> <repo>` when it is the same project. Move the folder elsewhere when it is another one, then sync to clone. Correct `repos.txt` when the registered address is wrong. |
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
| A sync was interrupted | Read the changed and pending items in the summary. If archive delivery is unconfirmed, run `eng check --refresh` before retrying. |
| The default branch is wrong | Add the correct branch as the third field in `repos.txt`. |
| A hostname is missing | Add the suggested entry to the hosts file. On WSL, this can be the Windows hosts file. |
| mise is missing or inactive | Install and activate [mise](tools.md#set-up-mise) in your shell. |
| A plugin or marketplace is missing | Check the declaration and run `eng setup` for the selected agent. |
| A shared skill is unversioned | Move it into the archive or list it in `skills-ignore.txt`. |

### Node checks

If a repository declares Node in its `.nvmrc`, open that repository before checking the version. Run `mise ls node` if it uses mise, or `node --version` to check the Node executable on your current PATH. Compare the result with the major version reported by Engramma.

Engramma runs the mise probe offline with automatic installation disabled. If the diagnostic reports a startup error, check that the named executable is available. If mise or Node reports an execution error, resolve that message in the affected repository and rerun `eng check`. Use the installation steps in [Tools](tools.md) when the required version is missing.
