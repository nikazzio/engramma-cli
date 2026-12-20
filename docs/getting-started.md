# Quickstart

Engramma runs on Linux or WSL on x86-64 and ARM64. It uses Git, OpenSSH for SSH remotes, and [mise](https://mise.jdx.dev) for project tools. The installer needs Bash 5, Python 3, curl, and sha256sum. The wizard checks your Git identity and access to the private archive. Install [Claude Code](https://code.claude.com/docs/en/setup) if you want to sync its memory, or let setup run the install command your archive declares.

## 1. Install

```bash
curl -fsSL https://raw.githubusercontent.com/nikazzio/engramma-cli/main/install.sh | bash
```

The installer and `eng update` check all release pages for the highest published version, including betas. The installer verifies the download against `SHA256SUMS` and stops on a mismatch. It unpacks the program in `~/.local/share/engramma/program` and starts the guided setup. Without an interactive terminal, or with `bash -s -- --no-setup`, it prints the setup command instead. An existing installation is left untouched by default.

To read the script before running it:

```bash
curl -fsSLO https://raw.githubusercontent.com/nikazzio/engramma-cli/main/install.sh
less install.sh
bash install.sh
```

First, the interactive wizard shows three symbol samples. Pick the row your terminal displays clearly. Applying setup remembers the choice on this computer. Use `eng setup --wizard` to choose again. Plain mode and an explicit `ENGRAMMA_ICONS` skip the sample.

At the archive, agent, integration and first-workspace prompts, type `?` and press Enter to open the keyboard menu. Type to filter, move with the arrow keys, and press Space to toggle agent or integration selections. Enter accepts and Esc returns to the prompt. The header shows how many choices match and how many are selected, including selections hidden by the filter. Ctrl-U clears the search. Press `?` inside the menu for navigation keys. Plain mode uses text prompts.

![Agent selection filtered to matching names, with the current row and selection count visible](assets/agent-picker.png)

The wizard first shows the Git identity the archive commits will use, or the two `git config --global` commands to set it.

The wizard asks for:

1. **Archive.** Create one, attach an existing directory, or clone a private Git URL. Write a full path, starting with `/` or `~/`. New archives go to `~/engramma-data`. Before a clone over SSH, the wizard offers to create a key when `~/.ssh` has none and to load it into an agent when the agent holds no key; that agent lasts for the setup. Then it checks that the archive answers. If it does not, it shows your public key and the page where your Git host registers it, and lets you check again, go back or continue.
2. **Agents.** Any combination of `claude`, `codex`, and `copilot`, or `none`.
3. **Claude memory.** On or off, when Claude is selected. Off by default.
4. **Session start.** When Claude is selected, what Engramma does when a Claude Code session starts on this computer: `check` (proposed) reports what changed in the archive without touching files, `update` also applies it, `off` does nothing. See [Update at Claude session start](multi-computer.md#update-at-claude-session-start).
5. **Integrations.** For an archive already on the computer, the integrations active here. A cloned archive keeps them all; change them later with `eng setup --integrations`.
6. **Confirmation.** Review the archive and workstation settings. Press `y` to apply, `e` to edit, or Enter to cancel. SSH changes you approve during the access check take effect immediately. Cancelling setup keeps any keys you created and hosts you trusted.
7. **First workspace.** Optionally sync one right away.

Setup then installs the `eng` command in `~/.local/bin` and configures the selected agents. For a required program or a selected agent that is missing, it offers to run the install command written next to it in `global/requires.txt`, when that line starts with a program of this computer. The wizard ends with the next steps: `eng check`, `eng tools install global` and `eng sync <workspace>`. If your shell cannot find `eng`, add `~/.local/bin` to your PATH.

### Switch an installed Bash release to Rust

Save the Rust installer as `install.sh`. Close other Engramma sessions. On Linux or WSL run `bash install.sh --migrate-bash` on one computer at a time. Both commands in `~/.local/bin` must point to the installed `program/bin/sync.sh`. The installer checks the package, switches the program and both commands, and verifies their versions. It rolls back if activation fails. The archive, preferences and agent settings stay in place.

Keep the installer and the adjacent `program-bash-backup` directory. Check `eng --version` and `eng check` before syncing. For offline rollback run `bash install.sh --restore-bash`. The installer keeps the displaced Rust release separately. Use `eng update` for subsequent Rust releases.

## 2. Connect the archive to a private remote

Skip this if you cloned an existing archive. Otherwise create an empty private repository and push to it:

```bash
git -C ~/engramma-data remote add origin git@github.com:ACCOUNT/PRIVATE-ARCHIVE.git
git -C ~/engramma-data push -u origin main
```

## 3. Add a workspace

A workspace groups the repositories of one client or project.

```bash
eng new studio clients/studio
eng add studio git@github.com:EXAMPLE-ORG/api.git
eng sync studio --dry-run
eng sync studio
```

The first sync clones the repositories into the workspace directory and links their notes. Rules shared by the whole workspace go in `workspaces/studio/AGENTS.md` inside the archive.

## 4. Add a second computer

Install Engramma there and choose **clone a private Git archive** in the wizard. Then run `eng sync studio`.

The archive does not manage the shell, personal files outside it, or system packages. On a new computer:

- **Shell.** Keep your own `~/.zshrc` or `~/.bashrc` on each computer. A file copied from another computer can call tools that arrive only after `eng tools install global`: guard each such line, so a half-installed computer still opens a working terminal.

  ```bash
  command -v mise >/dev/null && eval "$(mise activate zsh)"
  command -v zoxide >/dev/null && eval "$(zoxide init zsh)"
  command -v eza >/dev/null && alias ls=eza
  ```

  `eng check` reports a missing mise activation, zoxide init or completion path, with the line to add.
- **Personal files.** Files that are the same everywhere can live in the archive and be linked by `global/links.txt`, for example `git/gitconfig ${HOME}/.gitconfig` or `starship/starship.toml ${XDG_CONFIG_HOME}/starship.toml`. Keep secrets out: link the non-secret part of `~/.ssh/config`, never the keys. Files on the Windows side of WSL, such as `.wslconfig`, stay out of the archive.
- **System packages.** List the commands you need in `global/requires.txt` with the install command after `#`, for example `git # sudo apt install git`. `eng check` reports the missing ones, and setup offers to run that command. Package names change between distribution releases, so keep the line in sync with the release you use.

[Sync across computers →](multi-computer.md)

## Without the wizard

```bash
curl -fsSL https://raw.githubusercontent.com/nikazzio/engramma-cli/main/install.sh | bash -s -- --no-setup
~/.local/share/engramma/program/bin/eng init
~/.local/share/engramma/program/bin/eng setup --agents codex,copilot --dry-run
~/.local/share/engramma/program/bin/eng setup --agents codex,copilot --non-interactive
```

To attach an existing archive, pass its path or Git URL to `setup`. See [Commands](commands.md) for every option.
