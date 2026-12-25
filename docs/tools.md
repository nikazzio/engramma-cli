# Tools

Engramma uses [mise](https://mise.jdx.dev) to install tool versions for the workstation, a workspace, or a repository.

| Scope | File | Applies in |
|---|---|---|
| All your computers | `global/mise/config.toml` | Everywhere, on each computer that uses the archive |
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
- **On all your computers.** Add the tool to `global/mise/config.toml`, then run `eng save global`. If the tool is already listed there, `mise use -g` updates that file.
- **In one project.** Run `mise use <tool>` in its folder.

A file that sets only tool versions under `[tools]` can be used without `mise trust`.

## Set up mise

Engramma checks for mise and its activation in `.bashrc` or `.zshrc`. If it is missing, interactive setup can offer to run the official installer. In a non-interactive session, setup prints the installer command.

```bash
curl https://mise.run | sh
```

## Check and install

```bash
eng tools
eng tools studio
eng tools install studio
```

`tools` reports installed and missing programs for the workstation and present workspaces, or for the given target. It exits with status 1 when requirements are missing. `tools install` asks mise to install the missing versions from their configuration directories. If mise fails to read the configuration, Engramma reports that error before installation.

## Programs outside mise

Declare commands such as Git, SSH, or Docker in `requires.txt`. Engramma checks availability. The manifest keyword `optional` marks an optional command.

```text
# global/requires.txt
docker               # sudo apt install docker.io
netlify optional  # npm install -g netlify-cli
```

In `global/requires.txt` a comment is an installation hint for a missing command. Engramma can also report multiple installations. In a workspace manifest the comment describes the reason for the requirement.
