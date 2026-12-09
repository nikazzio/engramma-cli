# FAQ

## Workspace or repository?

A **workspace** groups one or more **repositories** under one project or client. `sync`, `save`, `detach`, and `list` can target a workspace. See [Concepts](concepts.md).

## Where do secrets go?

Keep secret values in an excluded local file instead of the archive. A Docker Compose file kept in the archive can refer to the environment variable.

```yaml
# workspaces/studio/repo-files/api/compose.yaml
environment:
  API_KEY: "${API_KEY}"
```

```text
# workspaces/studio/excludes.txt
api .env
```

Engramma reports the names of required Docker Compose variables that are missing or empty in the repository’s `.env`.

## Detach Engramma

```bash
eng detach all -n
eng detach all
```

A successful detach replaces managed links with independent local copies. `detach all` also removes the command and completion links and clears the selected archive. Checkouts, installed plugins, local settings, logs, and backups remain available. If detach reports an error, keep the archive and check the path in the report.

Use `eng detach <workspace>` for one workspace or `eng detach global` for workstation configuration. To reconnect after `detach all`, copy any changes from the local copies back into the archive, run `~/engramma/bin/sync.sh setup ~/engramma-data`, then sync again.

## Uninstall Engramma

```bash
eng detach all --uninstall --dry-run
eng detach all --uninstall
```

Uninstall detaches the active archive and removes unchanged workstation files recorded by Engramma. It preserves the program checkout, private archive, project checkouts, local edits, and plugins managed by the agents. Workspace notes and memory become independent local copies. For older installations, Engramma detaches existing managed links and keeps workstation files whose origin it cannot verify.

To reinstall, use `~/engramma/bin/sync.sh setup <archive>` and then sync the workspace. Reconcile any edits to the detached copies with the archive first.

## Update the program

```bash
git -C ~/engramma pull --ff-only
```

`eng sync` updates the private archive independently of the program checkout.

## Fix shell completion

Setup links Bash completions under `$XDG_DATA_HOME/bash-completion/completions/` and Zsh completions under `$XDG_DATA_HOME/zsh/site-functions/`. `XDG_DATA_HOME` defaults to `~/.local/share`. In Zsh, add the directory to `fpath` before `compinit`. `compinit` can run before `~/.zshrc` (Ubuntu calls it in `/etc/zsh/zshrc`), so the safe place is `~/.zshenv`:

```zsh
fpath=("${XDG_DATA_HOME:-$HOME/.local/share}/zsh/site-functions" $fpath)
```

In Zsh, `eng check` reports a completion that no active line of `~/.zshenv`, `~/.zprofile` or `~/.zshrc` puts in `fpath`.

## Limits

- Supported platforms are Linux and WSL.
- Archive paths and the home directory may contain spaces. Workspace path overrides and manifest fields use space-free values.
- Merge applies to JSON settings. An array is treated as one value.
