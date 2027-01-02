# Development

Engramma builds with Rust 1.100.1 and the 2024 edition. Linux releases contain an executable linked statically against musl. The development tools use Bash and Python.

| Path | Contents |
|---|---|
| `src/main.rs` | Process entry point, hooks and exit codes |
| `src/cli.rs`, `src/cli/` | Global options, command inventory and dispatch |
| `src/help.rs`, `src/help.txt` | Offline command descriptions and general help |
| `src/check.rs`, `src/check/` | Check arguments, inspection, suggested actions and output |
| `src/app.rs`, `src/app/` | Dashboard, direct app sections, new workspaces and repositories, program update |
| `src/workspace_edit.rs`, `src/update.rs` | Operations of `eng new`, `eng add` and `eng update`, for the CLI and the app |
| `src/picker.rs`, `src/picker/` | Shared controls, header and list layout, scan progress and terminal session |
| `src/archive_overview.rs`, `src/review.rs`, `src/review/screen.rs` | Archive state and the review with side-by-side differences |
| `src/programs.rs`, `src/mise.rs` | Programs listed in the archive, for check, sync and the app |
| `src/receive.rs`, `src/repair.rs` | Receive the archive and correct a checkout address, for the CLI and the app |
| `src/workspace_picker.rs` | Workspace and repository selection for `--select` and Add note |
| `src/project_sync.rs`, `src/project_sync/` | Sync preview, scope validation, workspace and checkout operations, delivery and results |
| `src/wizard.rs`, `src/wizard/`, `src/wizard_ssh.rs` | Guided setup: questions, archive source, SSH access, plan and application |
| `src/detach.rs`, `src/detach/` | Detach request and order, replacement of each link, targets, agents left out by setup and uninstall records |
| `src/report.rs`, `src/report/` | Command output and diagnostics |
| `src/manifest.rs`, `src/manifest/` | `engramma.toml` and `workspace.toml`: the only code that knows their keys |
| `completions/` | Bash and Zsh completions |
| `tests/` | Bats and Python tests with isolated profiles and local Git remotes |
| `examples/archive/` | Sample archive layout |

## Adding a command

Register the command, usage and example in `src/cli/commands.rs`. The shell, offline help and workspace name validation share this inventory. Route the command in `src/cli/dispatch.rs` and describe it in `src/help.rs`. Update general help, completions and the [command guide](commands.md).

Add the command to the appropriate group in `tests/commands.bats`. These groups specify which commands can change files immediately, which offer a preview and which require approval of a plan.

## Development checkout

Build in a development clone. Keep the `eng` command on an installed release and run the development executable by its full path.

```bash
git clone git@github.com:nikazzio/engramma-cli.git ~/code/engramma-cli
cd ~/code/engramma-cli
mise install
cargo build --locked
./target/debug/eng --version
```

## Checks

Install Bats, ShellCheck, Zsh and Make. For a focused change, choose a relevant filter and run the matching tests.

```bash
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
make test-bats TESTS=tests/sync.bats FILTER='single repo'
make lint
```

`make test-bats` builds `target/release/eng` with locked dependencies. To check a packaged executable, pass an absolute path in `ENG_TEST_BINARY`. The tests use fake archives, isolated user directories and local remotes. GNU parallel runs one job per CPU by default. Set `JOBS` to limit concurrency.

For a complete local run, install the pinned repository tools, then run `make check`. This includes Rust unit tests, Bats acceptance, Python tests, script lint, workflow validation and secret scanning.

```bash
python3 scripts/devtools.py install
make check
```

To build the distribution, install the musl target and use `make dist`. The source archive contains the Rust sources and the scripts needed for installation, development and distribution. The source archive and architecture-specific package have separate checksums.

```bash
rustup target add "$(uname -m)-unknown-linux-musl"
make dist
(cd dist && sha256sum --check SHA256SUMS)
```

### Record the terminal demo

Install ffmpeg, then use the pinned VHS and ttyd tools.

```bash
python3 scripts/devtools.py install vhs ttyd
make demo-gif
```

The recordings use the compiled Rust executable with sample data in a temporary home. They cover archive delivery and retry, Overview with a filtered checkout, a repository sync preview and a file diff, a direct CLI preview, and agent selection during setup. Review the GIFs, video and still frames in `docs/assets/`. Match the video chapter links to the recorded scenes.

To refresh only the dashboard recording and its stills, run the following from the repository root.

```bash
make rust-cli
PATH="$PWD/.tools/bin:$PATH" ENG_TEST_BINARY="$PWD/target/release/eng" vhs scripts/screenshots.tape
```

Check that the filter finds `platform / worker`. Tab and Right should highlight **Review address** without running it. Check that the preview for `studio / storefront` excludes archive transfers and Space opens the note diff. Esc should return to the selected file.

## Performance

Run `ENG_TEST_BINARY="$PWD/target/release/eng" scripts/benchmark.sh` to measure dashboard startup, first result, checks and syncs with 2, 20 and 55 repositories. The script uses an isolated workstation, local remotes, a 150 × 40 pseudo-terminal and Git Trace2 process counts. Cold runs start with empty Engramma state. Warm runs start after a check. Both use existing checkouts and leave operating system caches intact.

Use `eng check --timings`, `eng sync --timings` or `eng app --timings` to inspect phase durations. The report goes to standard error after the command exits. Execution excludes measured input waits. Nested phases and parallel workers overlap, so their times cannot be added to obtain wall time.

One local beta.14 development run on Linux x86-64 with a release build gave the following times in milliseconds. Use these as a sample for comparison. Repeat runs on the same host before setting a performance budget.

| Repositories | State | First frame | First result | Check | Sync |
| ---: | --- | ---: | ---: | ---: | ---: |
| 2 | Cold | 42 | 42 | 149 | 159 |
| 2 | Warm | 42 | 42 | 158 | 165 |
| 20 | Cold | 39 | 189 | 795 | 826 |
| 20 | Warm | 42 | 192 | 796 | 775 |
| 55 | Cold | 45 | 496 | 2106 | 1902 |
| 55 | Warm | 34 | 485 | 1793 | 1711 |

At 55 repositories, both runs counted 1,118 Git process starts for check and 1,019 for sync. The fixture uses one workspace. Use `make app SAMPLE=large` for the separate 12-workspace navigation exercise.

## Documentation site

Use Python 3.11 or later in an isolated environment.

```bash
python -m pip install 'zensical==0.1.3'
zensical build --clean --strict
zensical serve
```

CI checks the build and links. GitHub Pages uses GitHub Actions as the source. Each release deploys the site. To deploy between releases, run the documentation workflow on `main` with the deployment option.

## Compatibility rehearsal

`tests/install.bats` verifies that a package with a wrong checksum installs nothing and that an existing installation is left as it is.

`tests/migration.bats` rehearses the move from a legacy archive with an isolated workstation and a fake archive. The test switches the command and completion links itself, then interrupts, retries and rolls back the switch. It verifies that a sync preserves the repository's commit, local changes and stash. After the rollback, the old command runs and a note written after the switch is still there.

## Optional native memory verification

Run `bash scripts/check-claude.sh` with Claude Code installed to check native startup in a temporary Git repository and worktree. It uses a dummy key and a loopback endpoint to inspect skill discovery and memory paths before model inference. The probe depends on the debug output format tested with Claude Code 2.1.355. It does not verify recall.

Use two independent authenticated Claude profiles on Linux or WSL, A and B, with separate HOME and XDG directories. Use identical Claude profile locations for `CLAUDE_CONFIG_DIR` and `ENGRAMMA_CLAUDE_HOME` within each environment.

1. Set up both with the same private test archive. On A choose `eng setup --agents claude --claude-memory on` and sync a workspace containing one sample repository.
2. In a new Claude session launched in that repository, save a convention with a unique sample value. Verify its location with `/memory`, close the session, then sync and confirm the push.
3. On B, sync the workspace and launch a new session. Ask for the convention without supplying its value. Verify the answer and the memory path.
4. Write a second convention on B and sync it. On A, sync and verify the second convention in a new session.
5. Repeat checks for the main checkout, a worktree, and a custom memory location. Include distinguishable team instructions and personal notes.

Log agent and version, workstation, launch directory, checkout type, loaded files, effective memory path, and result.

## Optional native Codex and Copilot checks

On both test profiles, verify that a new session reads a team rule, a personal note, and a shared skill. In Copilot, also run `copilot instruction list --json` and `copilot skill list --json`. Send a general rule change from B with `eng save shared` and receive it with `eng sync shared` on A. Record the native version actually tested.

## CI and releases

PRs and pushes to `main` run lint and Python unit tests on Ubuntu 24.04, validate repository workflows and secrets, and build the documentation. The lint job checks shell scripts, completions and Python sources. The repository checks cache pinned tools by installer and lockfile version.

Code PRs build and verify native x86-64 and ARM64 musl packages on Ubuntu 24.04 and run Rust and Bats tests on x86-64. On code PRs and pushes to `main`, Ubuntu 22.04 downloads the same x86-64 package and checksums from the 24.04 job. It verifies installation, setup and one workspace sync with a temporary local remote. The full x86-64 Bats suite runs only on 24.04. Documentation-only PRs keep the required checks and skip the CLI build and package tests. Release CI verifies both architecture packages and publishes their checksums together.

Releases are automated with release-please. Commit messages follow Conventional Commits: `feat`, `fix`, `perf`, and `refactor` appear in the changelog, other types are hidden. After each merge to `main`, release-please updates a release PR that updates `VERSION`, the Cargo package and lockfile, and the release manifest, and adds the changelog entry. Versions stay in the `0.1.0-beta.N` series.

Merging the release PR creates a draft release and its tag. The **Release** workflow checks Rust formatting, Clippy and unit tests, builds the x86-64 and ARM64 musl packages, verifies checksums and installation, runs CLI acceptance on both architectures, attaches both packages and the source archive with their checksums, publishes the release, and deploys the documentation. If a check fails, the release stays a draft.
