# Engramma

**Take your project context to the next computer.**

Engramma keeps agent instructions, notes, and skills in a private Git archive. It links them into your projects and can sync Claude Code’s local memory.

[![CI](https://github.com/nikazzio/engramma-cli/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/nikazzio/engramma-cli/actions/workflows/ci.yml)
[![Docs build](https://github.com/nikazzio/engramma-cli/actions/workflows/docs.yml/badge.svg?branch=main)](https://github.com/nikazzio/engramma-cli/actions/workflows/docs.yml)
[![GitHub release](https://img.shields.io/github/v/release/nikazzio/engramma-cli?include_prereleases&label=release)](https://github.com/nikazzio/engramma-cli/releases)
[![License](https://img.shields.io/github/license/nikazzio/engramma-cli)](LICENSE)

[**Read the docs**](https://nikazzio.github.io/engramma-cli/) · [**Run the demo**](docs/tutorial.md) · [**Quickstart**](docs/getting-started.md)

![Terminal demo showing an Engramma preview, project sync, a failed push and a successful retry](docs/assets/engramma-demo.gif)

## Contents

[⚡ Quickstart](#quickstart) · [⌨ Common commands](#common-commands) · [◎ Agents](#agents) · [↗ Project links](#project-links)

## Quickstart

**Status:** `0.1.0-beta.1` candidate. **Platforms:** Linux and WSL. Requires Bash 5+, Python 3.10+, Git, OpenSSH, `flock`, and [mise](https://mise.jdx.dev).

```bash
git clone git@github.com:nikazzio/engramma-cli.git ~/engramma
~/engramma/bin/sync.sh setup --wizard
```

| Starting point | Next step |
|---|---|
| New to Engramma | [Create a private archive and set up your workstation](docs/getting-started.md). |
| Already have an archive | [Attach your existing archive](docs/getting-started.md#choose-an-archive). |
| Moving from the old installation | [Rehearse the migration and rollback](docs/migration.md). |

## Common commands

```bash
eng sync studio --dry-run  # Preview using local state
eng sync studio            # Sync the workspace and its repositories
eng sync studio --repo app  # Sync just one repository
eng check studio           # Verify local links and checkout status
eng save studio            # Commit and push workspace changes, or retry an earlier push
eng sync global            # Apply workstation settings and install declared agent plugins
```

Use `studio` from the [runnable demo](docs/tutorial.md) or substitute your workspace name. See the [command reference](docs/commands.md) for network and write effects.

## Agents

| Agent | Context | Memory |
|---|---|---|
| Claude Code | Instructions, personal notes, skills, settings | Local memory can sync through the archive |
| Codex | Instructions, personal notes, skills, configuration | Native memory integration planned |
| GitHub Copilot CLI | Instructions, personal notes, skills | Managed by GitHub |

[Agent setup and verification status](docs/agents.md)

## Project links

[Documentation](docs/README.md) · [Troubleshooting](docs/troubleshooting.md) · [Roadmap](docs/roadmap.md) · [Security](SECURITY.md) · [Contributing](CONTRIBUTING.md)
