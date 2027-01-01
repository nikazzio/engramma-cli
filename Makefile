.DEFAULT_GOAL := test
.PHONY: app rust-cli test-rust test test-bats test-python lint check-tools check dist dist-source demo-gif

# Bats files to run and an optional regular expression on test names:
#   make test-bats TESTS=tests/sync.bats FILTER='single repo'
TESTS ?= tests
FILTER ?=
# Parallel Bats jobs: GNU parallel from PATH or .tools/bin, one job per CPU.
JOBS ?= $(shell nproc 2>/dev/null || echo 1)
TARGET ?= $(shell uname -m)-unknown-linux-musl
RUST_BINARY ?= target/$(TARGET)/release/eng

# CI supplies the packaged executable. Local checks and recordings use the current build.
ifndef ENG_TEST_BINARY
export ENG_TEST_BINARY := $(CURDIR)/target/release/eng
rust-cli:
	cargo build --locked --release
else
rust-cli:
	@test -x "$(ENG_TEST_BINARY)"
endif

# Opens this checkout's terminal app on sample data in a temporary home.
# SAMPLE=incoming starts with a commit to receive, SAMPLE=diverged with new
# commits on both sides of the archive. SAMPLE=offline restores a failed check.
SAMPLE ?=
app:
	cargo build --locked
	@ENG_TEST_BINARY="$(CURDIR)/target/debug/eng" bash scripts/sample-app.sh $(SAMPLE)

test-rust:
	cargo test --locked

test: test-bats test-python

test-bats: rust-cli
	@PATH="$(CURDIR)/.tools/bin:$$PATH"; export PATH; \
	if command -v parallel >/dev/null; then jobs="--jobs $(JOBS)"; else jobs=""; echo "GNU parallel missing: Bats runs one test at a time"; fi; \
	bats $$jobs $(if $(FILTER),--filter '$(FILTER)') $(TESTS)

test-python:
	python3 -B -m unittest discover -s tests -p 'test_*.py'

lint:
	shellcheck -x install.sh tests/*.bash scripts/*.sh completions/eng.bash
	zsh -n completions/_eng
	python3 -c 'import ast, pathlib; root = pathlib.Path("."); files = (p for pattern in ("scripts/*.py", "plugins/**/*.py", "tests/test_*.py") for p in root.glob(pattern)); [ast.parse(p.read_bytes(), filename=str(p)) for p in files]'

check-tools:
	bash scripts/check-release.sh --versions-only
	.tools/bin/actionlint
	.tools/bin/gitleaks dir . --redact --no-banner

check: lint test-rust test check-tools

dist: dist-source
	cargo build --locked --release --target "$(TARGET)"
	python3 scripts/package.py --target "$(TARGET)" --binary "$(RUST_BINARY)"

dist-source:
	python3 scripts/package.py

# Records the terminal walkthroughs and their still frames.
# Needs ffmpeg; vhs and ttyd come from: python3 scripts/devtools.py install vhs ttyd
demo-gif: rust-cli
	@mkdir -p dist
	PATH="$(CURDIR)/.tools/bin:$$PATH" vhs scripts/demo.tape
	PATH="$(CURDIR)/.tools/bin:$$PATH" vhs scripts/screenshots.tape
	PATH="$(CURDIR)/.tools/bin:$$PATH" vhs scripts/cli-preview.tape
	PATH="$(CURDIR)/.tools/bin:$$PATH" vhs scripts/picker.tape
	ffmpeg -v error -y -i docs/assets/engramma-demo.gif -movflags +faststart -pix_fmt yuv420p docs/assets/engramma-demo.mp4
