# Engramma development

- Runtime: Bash 5 and Python standard library on Linux/WSL. Program code and private archives have separate roots.
- Read `README.md`, `CONTRIBUTING.md` and the relevant pages of `docs/` before changing behavior.
- Keep native Claude memory as the first supported memory workflow. Codex configuration exists; broader agent memory support needs its own proposal and tests.
- Use fake archives and isolated HOME, XDG and Claude directories for tests. Never run setup, sync or migration against the maintainer's live archives to verify a change.
- Preserve originals on copy, backup, link and Git failures. Never resolve divergent data by overwriting it.
- Write code, user-facing messages and documentation in English. Do not introduce runtime Node dependencies for developer tools.
- Write commit messages as Conventional Commits (`feat:`, `fix:`, `docs:`, `test:`, `ci:`, `chore:`). release-please derives the version and the changelog from them.
- Verify a change with the test files that cover it and `make lint`. The complete suite runs in CI; run it locally only on request.
- Keep examples generic. Do not import personal notes, archive contents, credentials or private Git history.
- Publishing, tagging releases and migrating real projects require explicit user authorization. Do not change Git identity.
