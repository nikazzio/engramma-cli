# Development

Engramma uses Bash 5 and the Python standard library. Developer tools are separate from the runtime.

| Path | Contents |
|---|---|
| `bin/`, `lib/` | Command entry point and implementation |
| `completions/` | Bash and Zsh completions |
| `tests/` | Bats and Python tests with isolated profiles and local Git remotes |
| `examples/archive/` | Sample archive layout |

## Checks

```bash
make test
make test-bats TESTS=tests/sync.bats FILTER='single repo'
make lint
python3 scripts/devtools.py install
make check-tools
make check
make dist
python3 scripts/demo-gif.py
```

Install Bats, ShellCheck, Zsh, and Make. The developer tool installer verifies pinned actionlint, Gitleaks and GNU parallel checksums and installs them into `.tools/bin`. With GNU parallel, `make test` runs Bats tests in parallel, one job per CPU (`JOBS` changes it). `TESTS` selects files and `FILTER` a regular expression on test names. Tests use fake archives, HOME, XDG, agent directories, and remotes. `scripts/demo-gif.py` redraws the README demo in `docs/assets/` with ffmpeg and the Lato and DejaVu Sans Mono fonts; its scenes repeat the output of the [demo](tutorial.md).

## Documentation site

Use Python 3.11 or later in an isolated environment.

```bash
python -m pip install 'zensical==0.1.3'
zensical build --clean --strict
zensical serve
```

CI checks the build and links. GitHub Pages uses GitHub Actions as the source. Deploy from the documentation workflow on `main` with the explicit deployment option.

## Compatibility rehearsal

Before migrating a workstation, use a fake mixed archive containing the older program. Follow the [migration guide](migration.md). Verify a switch, an interruption, a retry, and a rollback. Compare checkout state, stashes, ignored files, and memory. Confirm a note written after the switch is still available after rollback.

## Optional native memory verification

Use two independent authenticated Claude profiles on Linux or WSL, A and B, with separate HOME and XDG directories. Use identical Claude profile locations for `CLAUDE_CONFIG_DIR` and `ENGRAMMA_CLAUDE_HOME` within each environment.

1. Set up both with the same private test archive. On A choose `eng setup --agents claude --claude-memory on` and sync a workspace containing one sample repository.
2. In a new Claude session launched in that repository, save a convention with a unique sample value. Verify its location with `/memory`, close the session, then sync and confirm the push.
3. On B, sync the workspace and launch a new session. Ask for the convention without supplying its value. Verify the answer and the memory path.
4. Write a second convention on B and sync it. On A, sync and verify the second convention in a new session.
5. Repeat checks for the main checkout, a worktree, and a custom memory location. Include distinguishable team instructions and personal notes.

Log agent and version, workstation, launch directory, checkout type, loaded files, effective memory path, and result.

## Optional native Codex and Copilot checks

On both test profiles, verify that a new session reads a team rule, a personal note, and a shared skill. In Copilot, also run `copilot instruction list --json` and `copilot skill list --json`. Send a general rule change from B with `eng save global` and receive it with `eng sync global` on A. Record the native version actually tested.

## CI and releases

PRs and pushes to `main` run lint and tests on Ubuntu 22.04 and 24.04, validate repository workflows and secrets, and build the documentation. Both Linux jobs check the source distribution checksum, version, and tutorial from the extracted package.

For a release, set `VERSION` and update the changelog. Run `make check` and `make dist`, review the packaged files and Git history, and verify the checksum and tutorial from the archive in `dist/`. The **Draft release** workflow expects an existing tag matching `v<VERSION>` and tests the extracted package before creating a draft.

Download the archive and checksums from the draft and repeat the first-use check. Verify that the documentation matches the release revision. Before publishing, verify tag protection and enable private vulnerability reporting. GitHub release notes are generated from PR labels. Tagging, deploying documentation, and publishing the release are separate steps.
