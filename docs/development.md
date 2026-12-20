# Development

Engramma builds with Rust 1.100.1 and the 2024 edition. Linux releases contain an executable linked statically against musl. The development tools use Bash and Python.

| Path | Contents |
|---|---|
| `src/` | Command entry point, archive and Git operations, agent configuration, and terminal output |
| `completions/` | Bash and Zsh completions |
| `tests/` | Bats and Python tests with isolated profiles and local Git remotes |
| `examples/archive/` | Sample archive layout |

## Development checkout

Build in a development clone. Keep the `eng` command on an installed release and run the development executable by its full path.

```bash
git clone git@github.com:nikazzio/engramma-cli.git ~/code/engramma-cli
cd ~/code/engramma-cli
mise install
cargo build --locked
./target/debug/eng check
```

## Checks

```bash
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
cargo build --locked --release
ENG_TEST_BINARY="$PWD/target/release/eng" make test-bats TESTS=tests/sync.bats FILTER='single repo'
make lint
python3 scripts/devtools.py install
make check-tools
make check
make dist
python3 scripts/devtools.py install vhs ttyd
make demo-gif
```

Install Bats, ShellCheck, Zsh, and Make. The developer tool installer verifies pinned actionlint, Gitleaks and GNU parallel checksums and installs them into `.tools/bin`. With GNU parallel, `make test` runs Bats tests in parallel, one job per CPU (`JOBS` changes it). `TESTS` selects files and `FILTER` a regular expression on test names. Tests use fake archives, HOME, XDG, agent directories, and remotes. `make demo-gif` records the README demo in `docs/assets/` with [vhs](https://github.com/charmbracelet/vhs): `scripts/demo.tape` types the commands in a real terminal, inside the fake home prepared by `scripts/demo-env.sh`. It needs ffmpeg; vhs and ttyd are optional pinned tools, installed only when named.

The recording shows a file preview, a rejected push, the retry and the final handoff. The site uses a video player with chapter links and a static poster. After recording, match the chapter times on the home page to the new video. The same target records the wizard picker for the quickstart.

## Performance

Run `ENG_TEST_BINARY="$PWD/target/release/eng" scripts/benchmark.sh` to time warm checks and syncs for two and twenty repositories. The script uses an isolated workstation, local remotes, and Git Trace2 process counts.

## Documentation site

Use Python 3.11 or later in an isolated environment.

```bash
python -m pip install 'zensical==0.1.3'
zensical build --clean --strict
zensical serve
```

CI checks the build and links. GitHub Pages uses GitHub Actions as the source. Each release deploys the site. To deploy between releases, run the documentation workflow on `main` with the deployment option.

## Compatibility rehearsal

Before migrating a workstation, use a fake mixed archive containing the older program. `tests/migration.bats` switches the command links with a rollback register. Verify a switch, an interruption, a retry, and a rollback. Compare checkout state, stashes, ignored files, and memory. Confirm a note written after the switch is still available after rollback.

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

PRs and pushes to `main` run lint and Python unit tests on Ubuntu 24.04, validate repository workflows and secrets, and build the documentation. The lint job checks Python syntax in the CLI, developer scripts, plugin, and unit tests. The repository checks cache pinned tools by installer and lockfile version.

Lint and Python unit tests run in a separate CI job. Code PRs build the x86-64 musl package and run the Rust and Bats tests on Ubuntu 24.04. Pushes to `main` also run Bats with the packaged executable on Ubuntu 22.04. Documentation-only PRs keep the required checks and skip the CLI build and package tests. Release CI verifies both architecture packages and publishes their checksums together.

Releases are automated with release-please. Commit messages follow Conventional Commits: `feat`, `fix`, `perf`, and `refactor` appear in the changelog, other types are hidden. After each merge to `main`, release-please updates a release PR that bumps `VERSION` and adds the changelog entry. Versions stay in the `0.1.0-beta.N` series.

Merging the release PR creates a draft release and its tag. The **Release** workflow then runs `make check`, builds the x86-64 and ARM64 musl packages, verifies the checksums, version and executable from each archive, attaches both packages and the source archive with their checksums, publishes the release, and deploys the documentation. If a check fails, the release stays a draft.
