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

```toml
# workspaces/studio/workspace.toml
[repos]
api = { url = "git@example.com:team/api.git", exclude = [".env"] }
```

Engramma reports the names of required Docker Compose variables that are missing or empty in the repository’s `.env`.

## Detach Engramma

```bash
eng detach all
```

A successful detach replaces managed links with independent local copies. `detach all` also removes the command and completion links and clears the selected archive. Checkouts, installed plugins, local settings, logs, and backups remain available. If detach reports an error, keep the archive and check the path in the report.

Use `eng detach <workspace>` for one workspace or `eng detach shared` for workstation configuration. To reconnect after `detach all`, copy any changes from the local copies back into the archive, run `~/.local/share/engramma/program/bin/eng setup ~/engramma-data`, then sync again.

## Uninstall Engramma

```bash
eng detach all --uninstall
```

Uninstall detaches the active archive, removes unchanged workstation files recorded by Engramma and removes the Claude Code session-start hook, as `detach all` does. It preserves the program checkout, private archive, project checkouts, local edits, and plugins managed by the agents. Workspace notes and memory become independent local copies. For older installations, Engramma detaches existing managed links and keeps workstation files whose origin it cannot verify.

To reinstall, use `~/.local/share/engramma/program/bin/eng setup <archive>` and then sync the workspace. Reconcile any edits to the detached copies with the archive first.

## Update the program

For an installed Rust release, run

```bash
eng update
```

`eng update` installs the latest release after checking its checksum and shows the changes since your previous version. It works for an installed package and for a clean clone on `main`.

The CLI shows both versions and asks `Install this update? [y/N]` before downloading. Enter cancels. Use `eng update --dry-run` to check only. Scripts need `eng update --yes` to install. If an update is available without a terminal, the command exits with status 1 unless you choose one of those options.

The app and CLI show release lookup, download, verification, unpacking and installation. The updater also downloads the current release to check for local changes before replacing it. A clone needs the source package to check the tag. If a step fails, the error names the step and gives the reason. Use `eng update --plain` or `--non-interactive` for static progress. Pipes get static lines automatically.

`eng sync` updates the private archive independently of the program.

## Switch from a clone to the installed package

Move the clone out of its place (or delete it, if it has no work of yours), then run the installer:

```bash
mv ~/engramma-cli ~/code/engramma-cli
curl -fsSL https://raw.githubusercontent.com/nikazzio/engramma-cli/main/install.sh | bash
```

The archive and its settings stay as they are. Setup points `eng`, `engramma` and their completions to the installed copy, because the path they pointed to no longer exists. Links to a copy that still exists are never taken over: `eng check` reports them and gives the command to move them. A Claude Code or Codex plugin added from the clone's `plugins/` folder must be added again from the new program directory (see [Agent plugin](agent-plugin.md)).

## Fix shell completion

Setup links Bash completions under `$XDG_DATA_HOME/bash-completion/completions/` and Zsh completions under `$XDG_DATA_HOME/zsh/site-functions/`. `XDG_DATA_HOME` defaults to `~/.local/share`. In Zsh, add the directory to `fpath` before `compinit`. `compinit` can run before `~/.zshrc` (Ubuntu calls it in `/etc/zsh/zshrc`), so the safe place is `~/.zshenv`:

```zsh
fpath=("${XDG_DATA_HOME:-$HOME/.local/share}/zsh/site-functions" $fpath)
```

In Zsh, `eng check` reports a completion that no active line of `~/.zshenv`, `~/.zprofile` or `~/.zshrc` puts in `fpath`.

## Limits

- Supported platforms are Linux and WSL.
- Archive paths and the home directory may contain spaces. Workspace path overrides and the `location` of a workspace cannot.
- Merge applies to JSON settings. An array is treated as one value.
