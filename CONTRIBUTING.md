# Contributing

Use Linux or WSL with Rust 1.100.1, Git, Bats, Bash 5, Python 3.10+, ShellCheck, Zsh, and Make. Rust builds the executable. Bash and Python run the development and distribution tools. `python3 scripts/devtools.py install` adds actionlint, Gitleaks and GNU parallel only to `.tools/bin`, with versions and checksums recorded in `tools.lock.json`.

To report a bug, describe what happens, what you expected and how to reproduce it with fictitious data. To propose a feature or change a behavior, open an issue with the expected result.

In the PR, explain what changes for people who use the program and how you verified it. Update the tests and the relevant guide. While working, run focused tests, and before delivery run `make check`. Tests use temporary archives and Git remotes. Use invented examples in reports and attached logs too.

Write commit messages as [Conventional Commits](https://www.conventionalcommits.org/): `feat:`, `fix:`, `perf:`, `refactor:`, `docs:`, `test:`, `ci:`, `chore:`. They drive the version and the changelog. Releases are published by merging the release PR, see [CI and releases](docs/development.md#ci-and-releases).
