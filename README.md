<h1 align="center">
  <img src="docs/assets/engramma-logo.svg" width="528" alt="Engramma">
</h1>

Engramma keeps your project instructions, personal notes, skills and optional Claude Code memory in a private Git archive. Use the terminal app to see what will change and sync a workspace across computers. Use direct CLI commands from a shell, script or agent.

[Quickstart](docs/getting-started.md) · [Terminal app](docs/terminal-app.md) · [CLI reference](docs/commands.md) · [Agent setup](docs/agents.md)

## Get started

Engramma runs on Linux and WSL on x86-64 and ARM64. The release includes the executable. Install Git, OpenSSH for SSH remotes and mise for project tools. The installer uses Bash 5, Python 3, curl and sha256sum.

```bash
curl -fsSL https://raw.githubusercontent.com/nikazzio/engramma-cli/main/install.sh | bash
```

The installer verifies the release and starts the guided setup. Create a private archive or connect an existing one. The [local demo](docs/getting-started.md#try-the-local-demo) uses sample data and local Git remotes.

## Use Engramma

Run `eng` for a quick local check or `eng check` to compare with the remotes. Open `eng app` to explore a workspace. Inside a registered checkout the dashboard selects that repository.

| Key | On the dashboard |
|---|---|
| `s` | Preview a sync. Choose **Apply sync** to proceed. |
| `c` | Check the selected target and see what sync can fix. |
| `a` | Review archive changes, save a local commit or send saved commits. |
| `f` | Refresh the archive’s remote state. |
| `?` | Open offline help. |

Press Tab to reach the command bar. Press Esc twice on the dashboard to quit.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/engramma-app.png">
  <img src="docs/assets/engramma-app.gif" alt="Select a repository, read the numbered effects of a sync, then compare archive files side by side.">
</picture>

Run the same operations directly when you know what you want to do. In these examples, `studio` is the workspace and `catalog-api` is one of its repositories.

```bash
eng check studio                     # Find problems and new commits
eng sync studio --repo catalog-api --dry-run  # Preview a single repository
eng sync studio                      # Show the plan, ask, then update and send
eng log browse                       # Read earlier runs
```

**Running a script?** Use `eng sync studio --dry-run --json` for a plan. Add `--local` for an offline preview. To apply, run `eng sync studio --yes --json`. The `--non-interactive` option also approves sync, setup and detach.

| Task | Where to start |
|---|---|
| See what is on this computer and what is pending | `eng list` and `eng status` |
| Find, record and send notes | `eng search`, `eng note` and `eng save` |
| Use Engramma with Claude Code, Codex or GitHub Copilot CLI | [Agent setup](docs/agents.md) and [optional MCP plugin](docs/agent-plugin.md) |
| Configure the computer or diagnose a problem | [Configuration](docs/configuration.md) and [troubleshooting](docs/troubleshooting.md) |

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/engramma-demo.png">
  <img src="docs/assets/engramma-demo.gif" alt="The CLI previews an archive change, retries a rejected push, and checks delivery.">
</picture>

[Watch the CLI demo](https://nikazzio.github.io/engramma-cli/#terminal-demo)

[Releases](https://github.com/nikazzio/engramma-cli/releases) · [Changelog](CHANGELOG.md) · [Roadmap](ROADMAP.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)
