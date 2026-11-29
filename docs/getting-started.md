# Quickstart

You need Linux or WSL, Bash 5+, Python 3.10+, Git, OpenSSH, and mise. Configure Git with your name and email before creating the archive’s first commit. Install [Claude Code](https://code.claude.com/docs/en/setup) if you want to sync its memory.

## Install Engramma

```bash
git clone git@github.com:nikazzio/engramma-cli.git ~/engramma
~/engramma/bin/sync.sh setup --wizard
```

The program lives in its own checkout. Keep the archive that contains your personal context in a private Git repository.

## Choose an archive

1. **Archive.** Create an archive, attach an existing directory, or clone a private Git URL. The default for new archives and clones is `~/engramma-dati`. The wizard offers to reuse the archive already selected. To replace that selection, see [Detach Engramma](faq.md#detach-engramma).
2. **Agents.** Select `claude`, `codex`, and `copilot` in any combination, or choose `none`.
3. **Claude memory.** When Claude is selected, you can enable memory sync. A new archive defaults to off.
4. **Preview.** Press `s` to apply, `i` to revise, or Enter to cancel. Press `q` in the earlier prompts to quit. A remote archive is inspected after cloning.
5. **First workspace.** After setup, choose an available workspace to sync or press Enter to skip.

After confirmation, setup installs the `eng` and `engramma` command links under `~/.local/bin`, checks Git and mise, and configures your agents. If setup reports a conflict, review the copies before choosing one.

The wizard opens automatically on first interactive setup, including after `init` while the agent selection is pending. Reopen it with `eng setup --wizard`. If your shell cannot find `eng`, run the executable above and add `~/.local/bin` to your PATH.

### Add a remote to a new archive

Create an empty private Git repository. Replace `ACCOUNT/PRIVATE-ARCHIVE` and update the local path if needed.

```bash
git -C ~/engramma-dati remote add origin git@github.com:ACCOUNT/PRIVATE-ARCHIVE.git
git -C ~/engramma-dati push -u origin main
```

The upstream set by `git push -u` lets Engramma exchange commits between computers. See the [archive format](archive-format.md) for the directory layout.

### Set up without prompts

```bash
~/engramma/bin/sync.sh init
~/engramma/bin/sync.sh setup --agents codex,copilot --dry-run
~/engramma/bin/sync.sh setup --agents codex,copilot --non-interactive
```

To attach an existing archive, pass its path or Git URL to `setup`. If setup stops after attaching, resolve the reported problem and rerun setup. Use `eng agents` to review the selection and `eng tools install` to install managed tools.

## Add a workspace

```bash
eng new studio clients/studio
eng add studio git@github.com:EXAMPLE-ORG/api.git
eng sync studio --dry-run
eng sync studio
eng check studio
```

`eng new` writes the workspace definition to the archive. The first workspace sync creates the project directory. Use `eng sync global` to apply workstation updates after setup. Put workspace rules in `workspaces/studio/AGENTS.md`. See [Agents](agents.md) for how each tool reads them.

## Set up a second computer

Install Engramma there and choose **clone a private Git archive** in the wizard. Sync the workspace by name on the new machine. Once its directory exists, a plain `eng sync` includes it. Use `eng check studio` to verify the checkout and its links or `eng check --refresh` to refresh the archive’s remote status.

[Sync across computers →](multi-computer.md)
