# Engramma development

- Implement CLI behavior in Rust 1.100.1 (edition 2024). Linux and WSL releases use static musl builds for x86-64 and ARM64. Keep program files separate from private archives.
- Use Bash and Python for installation, packaging, development tools and tests. Keep terminal demos on the compiled Rust executable. The archived Bash implementation is available on `archive/bash-beta6`.
- Keep the terminal app and the CLI on the same operations. Every app action needs a command with the same effect and a case in `tests/parity.bats`. Every command belongs to one of the lists of rules in `tests/commands.bats`.
- Read `README.md`, `CONTRIBUTING.md` and the relevant pages of `docs/` before changing behavior.
- Keep native Claude memory as the first supported memory workflow. Codex configuration exists; broader agent memory support needs its own proposal and tests.
- Use fake archives and isolated HOME, XDG and Claude directories for tests. Never run setup, sync or migration against the maintainer's live archives to verify a change.
- Preserve originals on copy, backup, link and Git failures. Never resolve divergent data by overwriting it.
- Write code, user-facing messages and documentation in English. Do not introduce runtime Node dependencies for developer tools.
- Write commit messages as Conventional Commits (`feat:`, `fix:`, `docs:`, `test:`, `ci:`, `chore:`). release-please derives the version and the changelog from them.
- Use `make test-bats TESTS=tests/sync.bats FILTER=...` for focused CLI checks, `cargo test --locked <filter>` for Rust units and `make lint` for script checks. The complete suite runs in CI; run it locally only on request.
- Keep examples generic. Do not import personal notes, archive contents, credentials or private Git history.
- Publishing, tagging releases and migrating real projects require explicit user authorization. Do not change Git identity.
