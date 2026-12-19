# Engramma

**Take your project context to the next computer.**

Engramma is a standalone executable that keeps agent instructions, notes, and skills in a private Git archive. It links them into your projects and can sync Claude Code’s local memory.

[![CI](https://github.com/nikazzio/engramma-cli/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/nikazzio/engramma-cli/actions/workflows/ci.yml)
[![Docs build](https://github.com/nikazzio/engramma-cli/actions/workflows/docs.yml/badge.svg?branch=main)](https://github.com/nikazzio/engramma-cli/actions/workflows/docs.yml)
[![GitHub release](https://img.shields.io/github/v/release/nikazzio/engramma-cli?include_prereleases&label=release)](https://github.com/nikazzio/engramma-cli/releases)
[![License](https://img.shields.io/github/license/nikazzio/engramma-cli)](LICENSE)

[**Read the docs**](https://nikazzio.github.io/engramma-cli/) · [**Quickstart**](docs/getting-started.md)

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/engramma-demo.png">
  <img src="docs/assets/engramma-demo.gif" alt="A project note is saved locally, then sent on retry. The final status compares notes and code with their remote branches.">
</picture>

[Watch with playback controls and chapter links](https://nikazzio.github.io/engramma-cli/#terminal-demo)

## Contents

[⚡ Quickstart](#quickstart) · [⌨ Common commands](#common-commands) · [◎ Agents](#agents) · [↗ Project links](#project-links)

## Quickstart

**Status:** beta. **Platforms:** Linux and WSL on x86-64 or ARM64. The executable uses Git, OpenSSH for SSH remotes, and mise for project tools. The installer uses Bash, Python 3, curl, and sha256sum.

```bash
curl -fsSL https://raw.githubusercontent.com/nikazzio/engramma-cli/main/install.sh | bash
```

The installer downloads the latest release, verifies its checksum, installs it in `~/.local/share/engramma/program` and starts the guided setup. The wizard creates a private archive or attaches the one you already have. Later updates: `eng update`. See the [quickstart](docs/getting-started.md).

Try it first with fake data and local remotes. Nothing outside a temporary directory is touched.

```bash
~/.local/share/engramma/program/scripts/demo.sh
```

## Common commands

```bash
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
