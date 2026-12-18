# Quickstart

You need Linux or WSL with Bash 5+, Python 3.10+, Git, OpenSSH, and `curl`, `tar` and `sha256sum` for the installer. Setup offers to install [mise](https://mise.jdx.dev) when it is missing. Set your Git name and email first. Install [Claude Code](https://code.claude.com/docs/en/setup) if you want to sync its memory.

## 1. Install

```bash
curl -fsSL https://raw.githubusercontent.com/nikazzio/engramma-cli/main/install.sh | bash
```

The installer downloads the latest release, betas included, and checks it against the `SHA256SUMS` of the release: on a mismatch nothing is installed. It unpacks the program in `~/.local/share/engramma/program` and starts the guided setup. Without an interactive terminal, or with `bash -s -- --no-setup`, it prints the setup command instead. If Engramma is already installed there, it changes nothing and points to `eng update`.

To read the script before running it:

```bash
curl -fsSLO https://raw.githubusercontent.com/nikazzio/engramma-cli/main/install.sh
less install.sh
bash install.sh
```

First, the interactive wizard shows three symbol samples. Pick the row your terminal displays clearly. Applying setup remembers the choice on this computer. Use `eng setup --wizard` to choose again. Plain mode and an explicit `ENGRAMMA_ICONS` skip the sample.

At the archive, agent, integration and first-workspace prompts, type `?` and press Enter to open the keyboard menu. Type to filter, move with the arrow keys, and press Space to toggle agent or integration selections. Enter accepts and Esc returns to the prompt. The header shows how many choices match and how many are selected, including selections hidden by the filter. Ctrl-U clears the search. Press `?` inside the menu for navigation keys. Plain mode uses text prompts.

![Agent selection filtered to matching names, with the current row and selection count visible](assets/agent-picker.png)

The wizard asks for:

1. **Archive.** Create one, attach an existing directory, or clone a private Git URL. Write a full path, starting with `/` or `~/`. New archives go to `~/engramma-data`.
2. **Agents.** Any combination of `claude`, `codex`, and `copilot`, or `none`.
3. **Claude memory.** On or off, when Claude is selected. Off by default.
4. **Session start.** When Claude is selected, what Engramma does when a Claude Code session starts on this computer: `check` (proposed) reports what changed in the archive without touching files, `update` also applies it, `off` does nothing. See [Update at Claude session start](multi-computer.md#update-at-claude-session-start).
5. **Integrations.** For an archive already on the computer, the integrations active here. A cloned archive keeps them all; change them later with `eng setup --integrations`.
6. **Confirmation.** A preview of every change: nothing changes until you press `y` to apply. `e` edits, Enter cancels.
7. **First workspace.** Optionally sync one right away.

Setup then installs the `eng` command in `~/.local/bin` and configures the selected agents. If your shell cannot find `eng`, add `~/.local/bin` to your PATH.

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

[Sync across computers →](multi-computer.md)

## Without the wizard

```bash
curl -fsSL https://raw.githubusercontent.com/nikazzio/engramma-cli/main/install.sh | bash -s -- --no-setup
~/.local/share/engramma/program/bin/sync.sh init
~/.local/share/engramma/program/bin/sync.sh setup --agents codex,copilot --dry-run
~/.local/share/engramma/program/bin/sync.sh setup --agents codex,copilot --non-interactive
```

To attach an existing archive, pass its path or Git URL to `setup`. See [Commands](commands.md) for every option.
