<h1 align="center">
  <img src="docs/assets/engramma-logo.svg" width="528" alt="Engramma">
</h1>

<p align="center"><strong>Take your project context to the next computer.</strong></p>

<p align="center">
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/Rust-1.100.1-b7410e?logo=rust" alt="Rust 1.100.1"></a>
  <a href="docs/getting-started.md"><img src="https://img.shields.io/badge/Linux%20%2F%20WSL-x86--64%20%7C%20ARM64-305e83" alt="Linux and WSL"></a>
  <a href="https://github.com/nikazzio/engramma-cli/actions/workflows/ci.yml"><img src="https://github.com/nikazzio/engramma-cli/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://github.com/nikazzio/engramma-cli/actions/workflows/docs.yml"><img src="https://github.com/nikazzio/engramma-cli/actions/workflows/docs.yml/badge.svg?branch=main" alt="Docs build"></a>
  <a href="https://github.com/nikazzio/engramma-cli/releases"><img src="https://img.shields.io/github/v/release/nikazzio/engramma-cli?include_prereleases&label=release" alt="GitHub release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/nikazzio/engramma-cli" alt="License"></a>
</p>

Engramma keeps your project instructions, personal notes, skills and optional Claude Code memory in a private Git archive. Use the terminal app to see what will change and sync a workspace across computers. Use direct CLI commands from a shell, script or agent.

[**Read the docs**](https://nikazzio.github.io/engramma-cli/) · [Quickstart](docs/getting-started.md) · [Terminal app](docs/terminal-app.md) · [CLI reference](docs/commands.md) · [Agent setup](docs/agents.md)

## Get started

Engramma runs on Linux and WSL on x86-64 and ARM64. The release includes the executable. Install Git, OpenSSH for SSH remotes and mise for project tools. The installer uses Bash 5, Python 3, curl and sha256sum.

```bash
curl -fsSL https://raw.githubusercontent.com/nikazzio/engramma-cli/main/install.sh | bash
```

The installer verifies the release and starts the guided setup. Create a private archive or connect an existing one. The [local demo](docs/getting-started.md#try-the-local-demo) uses sample data and local Git remotes.

## Use Engramma

> **Overview is in development for beta.14.** The beta.13 release opens the dashboard tree. To try the recorded workflow on sample data, run `make app` from this source checkout.

Run `eng app` to see **Overview**. Blocked checkouts come first. Each item names the affected workspace or repository and shows a next step. Inside a registered checkout, the dashboard selects that repository directly.

Press `/` to filter by name or problem, Enter to keep the filter and Enter again to open the selected target. Esc clears the filter or returns to the tree. Browsing uses local data only. Run `eng` for a local summary or `eng check` to compare with the remotes.

| Key | In the dashboard tree |
|---|---|
| Enter | Expand or collapse a workspace. |
| `[` / `]` | Collapse or expand all workspaces. Collapsing keeps the selected repository’s workspace in focus. |
| Page Up / Page Down | Move by a page of selectable items. |
| → | Expand a closed workspace. Press again to inspect files, or press once on a repository. Use ↑ and ↓ to choose a file, then Space to open its diff. Inside the diff, ← and → switch files. Esc returns to the selected file. |
| `s` | Preview a sync. On a repository, sync only its checkout and local context. |
| `c` | Check the selected target. Press `v` on the same row to revisit the results. |
| `a` | Open Archive actions. Select an operation to preview its scope. Enter opens confirmation for writes. |
| `f` | Refresh the archive’s remote state. |
| `n` `+` | Add a workspace, or a repository to the selected workspace. |
| `:` | List all commands and type to find one. |
| `?` | Open offline help. |

**Repository sync** uses local notes, files, skills and memory. It leaves archive commits on this computer. Select **All workspaces + shared** or run `eng sync` to exchange changes with the private archive remote.

**↓ Incoming** comes from the last fetched remote. **↑ Outgoing** means commits already saved here. Engramma sends archive commits only. Project code stays local until you push it yourself. **● Local** marks unsaved edits. **▲** means something needs attention.

In Overview, Tab cycles through the tree, findings and commands. Shift+Tab goes back. Use ← and → to choose a command and Enter to run it. Esc returns to the finding. Press Esc twice from the tree to quit.

In the three-column dashboard, hover over a divider to highlight it. Drag to resize and release to save the proportions locally. Try `make app SAMPLE=large` to navigate 12 workspaces and 55 repositories in a temporary home.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/engramma-app.png">
  <img src="docs/assets/engramma-app.gif" alt="Filter Overview, highlight Review address with Tab and Right, inspect incoming code, preview a repository sync and read an archive diff.">
</picture>

Run the same operations directly when you know what you want to do. In these examples, `studio` is the workspace and `catalog-api` is one of its repositories.

```bash
eng diff studio --repo catalog-api --patch    # Inspect code and archive changes offline
eng check studio                     # Find problems and new commits
eng sync studio --repo catalog-api --dry-run  # Preview a single repository
eng sync                             # Show the plan, ask, then bring everything here in line
eng sync studio                      # Only this workspace
eng log browse                       # Read earlier runs
```

**Running a script?** Use `eng sync studio --dry-run --json` for a plan. Add `--local` for an offline preview. To apply, run `eng sync studio --yes --json`. Only `--yes` approves sync, setup, detach and update without a question.

| Task | Where to start |
|---|---|
| See what is on this computer and what is pending | `eng list` and `eng status` |
| Find, record and send notes | `eng search`, `eng note` and `eng save` |
| Use Engramma with Claude Code, Codex or GitHub Copilot CLI | [Agent setup](docs/agents.md) and [optional MCP plugin](docs/agent-plugin.md) |
| Describe workspaces, linked files and required programs | [Archive format](docs/archive-format.md): two TOML files, `engramma.toml` and `workspace.toml` |
| Share settings between computers | `eng config set <key> <value> --shared` |
| Configure the computer or diagnose a problem | [Configuration](docs/configuration.md) and [troubleshooting](docs/troubleshooting.md) |

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/engramma-demo.png">
  <img src="docs/assets/engramma-demo.gif" alt="The CLI previews an archive change, retries a rejected push, and checks delivery.">
</picture>

[Watch the CLI demo](https://nikazzio.github.io/engramma-cli/#terminal-demo)

[Releases](https://github.com/nikazzio/engramma-cli/releases) · [Changelog](CHANGELOG.md) · [Roadmap](ROADMAP.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)
