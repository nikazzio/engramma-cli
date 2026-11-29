.PHONY: test test-bats test-python lint check-tools check dist

# Bats files to run and an optional regular expression on test names:
#   make test-bats TESTS=tests/sync.bats FILTER='single repo'
TESTS ?= tests
FILTER ?=
# Parallel Bats jobs: GNU parallel from PATH or .tools/bin, one job per CPU.
JOBS ?= $(shell nproc 2>/dev/null || echo 1)

test: test-bats test-python

test-bats:
	@PATH="$(CURDIR)/.tools/bin:$$PATH"; export PATH; \
	if command -v parallel >/dev/null; then jobs="--jobs $(JOBS)"; else jobs=""; echo "GNU parallel missing: Bats runs one test at a time"; fi; \
	bats $$jobs $(if $(FILTER),--filter '$(FILTER)') $(TESTS)

test-python:
	python3 -B -m unittest discover -s tests -p 'test_*.py'

lint:
	shellcheck -x bin/*.sh lib/*.sh tests/*.bash scripts/*.sh completions/eng.bash
	zsh -n completions/_eng
	python3 -c 'import ast, pathlib; [ast.parse(p.read_text()) for p in [*pathlib.Path("lib").glob("*.py"), *pathlib.Path("scripts").glob("*.py")]]'

check-tools:
	.tools/bin/actionlint
	.tools/bin/gitleaks dir . --redact --no-banner

check: lint test check-tools

dist:
	python3 scripts/package.py
