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

Engramma is a Rust CLI for keeping project instructions, personal notes, skills and optional Claude Code memory in a private Git archive. Preview what will change, sync your checkouts in parallel and see which commits still need to reach the next computer.

[**Read the docs**](https://nikazzio.github.io/engramma-cli/) · [**Quickstart**](docs/getting-started.md)

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/engramma-demo.png">
  <img src="docs/assets/engramma-demo.gif" alt="A project note is saved locally, then sent on retry. The final status compares notes and code with their remote branches.">
</picture>

[Watch with playback controls and chapter links](https://nikazzio.github.io/engramma-cli/#terminal-demo)

## Contents

[⚡ Quickstart](#quickstart) · [⌨ Common commands](#common-commands) · [◎ Agents](#agents) · [↗ Project links](#project-links)

## Quickstart

**Already using Bash?** Keep your existing archive and follow the [migration and rollback guide](docs/getting-started.md#switch-from-bash-to-rust) before running an update.

**New installation.** Each [Rust beta](https://github.com/nikazzio/engramma-cli/releases) ships a static executable for Linux and WSL on x86-64 or ARM64. You can run it without a Rust toolchain. Install Git, OpenSSH for SSH remotes and mise for project tools. The installer requires Bash 5 and Python 3. Keep curl and sha256sum available for installation and updates.

```bash
curl -fsSL https://raw.githubusercontent.com/nikazzio/engramma-cli/main/install.sh | bash
```

The installer downloads the latest release, verifies its checksum, installs it in `~/.local/share/engramma/program` and starts the guided setup. The wizard creates a private archive or attaches the one you already have. After switching to Rust, use `eng update` for subsequent releases. See the [quickstart](docs/getting-started.md).

After installation, run a demo with fake data and local Git remotes in a temporary directory.

```bash
~/.local/share/engramma/program/scripts/demo.sh
```

## Common commands

```bash
eng search "staging" --workspace studio  # Find a note or instruction
eng diff studio           # Show each file to save, send or receive
eng status --browse       # Search projects and inspect local commits
eng sync studio --dry-run  # Preview using local state
eng sync studio           # Sync the workspace and its repositories
eng sync studio --repo app  # Sync just one repository
eng check studio           # Verify local links and checkout status
eng save studio            # Commit and push workspace changes, or retry an earlier push
eng sync global            # Apply workstation settings and install declared agent plugins
```

Replace `studio` with your workspace name. See the [command reference](docs/commands.md) for network and write effects.

## Agents

| Agent | Context | Memory |
|---|---|---|
| Claude Code | Instructions, personal notes, skills, settings | Local memory can sync through the archive |
| Codex | Instructions, personal notes, skills, configuration | Native memory integration planned |
| GitHub Copilot CLI | Instructions, personal notes, skills | Managed by GitHub |

[Agent setup and verification status](docs/agents.md) · [Optional Claude Code and Codex plugin](docs/agent-plugin.md)

## Project links

[Documentation](docs/README.md) · [Troubleshooting](docs/troubleshooting.md) · [Changelog](CHANGELOG.md) · [Roadmap](ROADMAP.md) · [Security](SECURITY.md) · [Contributing](CONTRIBUTING.md)
