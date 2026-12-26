# Tools

Engramma uses [mise](https://mise.jdx.dev) to install tool versions for the workstation, a workspace, or a repository.

| Scope | File | Applies in |
|---|---|---|
| All your computers | `shared/mise/config.toml` | Everywhere, on each computer that uses the archive |
| One computer | `~/.config/mise/config.toml` | Everywhere on that computer. Engramma does not sync it |
| Workspace | `workspaces/<ws>/mise.toml` | The workspace and its repositories |
| Repository | Team `mise.toml` or `.tool-versions` | The repository, with precedence over the workspace |

```toml
# workspaces/studio/mise.toml
[tools]
node = "22"
php = "8.3"
```

The archive file is linked as `~/.config/mise/conf.d/engramma.toml`. mise reads it together with your own `config.toml`, which stays on the computer. If both list the same tool, your own file wins, and a project wins over both.

- **On this computer only.** Run `mise use -g <tool>`. mise writes to your own file.
- **On all your computers.** Add the tool to `shared/mise/config.toml`, then run `eng save shared`. If the tool is already listed there, `mise use -g` updates that file.
- **In one project.** Run `mise use <tool>` in its folder.

A file that sets only tool versions under `[tools]` can be used without `mise trust`.

## Check and install

`check` looks and `sync` installs, as for the rest of Engramma.

| Programs | Look | Install |
|---|---|---|
| Of a workspace | `eng check studio` | `eng sync studio` |
| Shared by your computers | `eng check shared` | `eng sync shared` |
| All of them, alone | `eng check tools` | `eng sync tools` |

The plan of a sync lists the programs to install and asks before downloading them. They come last, after the archive is saved and sent. A failed download leaves the other programs and the rest of the sync in place, and the next sync tries again. Ctrl+C stops the installation at once and keeps the programs already installed. It also stops the plugins that `eng sync shared` installs for the agents. In the app it shows the results so far. If receiving the archive changes the list, sync shows the new plan.

`eng sync tools` covers the shared list and those of the workspaces on this computer. It receives the archive first and leaves repositories and settings alone. In a terminal it asks only when there is something to install. If the archive cannot be received, it says that the lists can be out of date and exits with 1. A sync of one repository with `--repo` and the Claude Code session start never install programs. Setup from a cloned archive reports the missing programs and leaves them to a sync, because its plan cannot list them before the clone.

If mise cannot read a list, check reports the reason. For a file that needs your trust, it shows the `mise trust` command.

## Set up mise

If mise is missing, or inactive in `.bashrc` or `.zshrc`, check and setup report it. Install it with:

```bash
curl https://mise.run | sh
```

## Programs outside mise

Declare commands such as Git, SSH or Docker under `[requires]`, in `engramma.toml` for every computer or in a `workspace.toml`. Engramma reports the missing ones and never installs them. `optional = true` marks an optional command.

```toml
# engramma.toml
[requires]
docker = "sudo apt install docker.io"
netlify = { install = "npm install -g netlify-cli", optional = true }
```

```toml
# workspaces/studio/workspace.toml
[requires]
php = "legacy site"
node = { note = "build", optional = true }
```

In `engramma.toml` the text is the command that installs the program, or `""` when it is unknown. Check prints it to copy, and in the app `y` shows it alone, ready to copy. It stays out of JSON output and logs. In a workspace the text describes why the program is needed. Engramma can also report multiple installations.
