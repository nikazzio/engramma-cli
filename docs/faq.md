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

Use `eng detach <workspace>` for one workspace or `eng detach global` for workstation configuration. To reconnect after `detach all`, copy any changes from the local copies back into the archive, run `~/engramma/bin/sync.sh setup ~/engramma-dati`, then sync again.

## Update the program

```bash
git -C ~/engramma pull --ff-only
```

`eng sync` updates the private archive independently of the program checkout.

## Fix shell completion

Setup links Bash completions under `$XDG_DATA_HOME/bash-completion/completions/` and Zsh completions under `$XDG_DATA_HOME/zsh/site-functions/`. `XDG_DATA_HOME` defaults to `~/.local/share`. In Zsh, add the directory to `fpath` before `compinit`.

## Limits

- Supported platforms are Linux and WSL.
- Archive paths and the home directory may contain spaces. Workspace path overrides and manifest fields use space-free values.
- Merge applies to JSON settings. An array is treated as one value.
