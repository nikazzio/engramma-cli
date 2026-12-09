# Quickstart

You need Linux or WSL with Bash 5+, Python 3.10+, Git, OpenSSH, and [mise](https://mise.jdx.dev). Set your Git name and email first. Install [Claude Code](https://code.claude.com/docs/en/setup) if you want to sync its memory.

## 1. Install

```bash
git clone https://github.com/nikazzio/engramma-cli.git ~/engramma-cli
~/engramma-cli/bin/sync.sh setup --wizard
```

The wizard asks for:

1. **Archive.** Create one, attach an existing directory, or clone a private Git URL. Write a full path, starting with `/` or `~/`. New archives go to `~/engramma-data`.
2. **Agents.** Any combination of `claude`, `codex`, and `copilot`, or `none`.
3. **Claude memory.** On or off, when Claude is selected. Off by default.
4. **Integrations.** For an archive already on the computer, the integrations active here. A cloned archive keeps them all; change them later with `eng setup --integrations`.
5. **Confirmation.** A preview of every change: nothing changes until you press `y` to apply. `e` edits, Enter cancels.
6. **First workspace.** Optionally sync one right away.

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
~/engramma-cli/bin/sync.sh init
~/engramma-cli/bin/sync.sh setup --agents codex,copilot --dry-run
~/engramma-cli/bin/sync.sh setup --agents codex,copilot --non-interactive
```

To attach an existing archive, pass its path or Git URL to `setup`. See [Commands](commands.md) for every option.
