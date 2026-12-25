#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
}

teardown() {
	teardown_sandbox
}

@test "update shows linked release notes without commit links or repeated bullets" {
	fake_releases
	run "$PROGRAM/bin/eng" update --dry-run
	[ "$status" -eq 0 ]
	[[ "$output" == *"would update $INSTALLED_VERSION"*"$PUBLISHED_VERSION"*"Nothing changed"* ]]
	[ "$(cat "$PROGRAM/VERSION")" = "$INSTALLED_VERSION" ]
	run "$PROGRAM/bin/eng" update
	[ "$status" -eq 0 ]
	[[ "$output" == *"0.1.0-beta.42 · 2026-12-18"* ]]
	[[ "$output" == *"• fix stale list (closes #27)"* ]]
	[ "$(grep -Fc '• add menus (#41)' <<<"$output")" -eq 1 ]
	[[ "$output" != *"https://example.test"* ]]
	[[ "$output" == *"Previous version kept in"* ]]
	[ "$(cat "$PROGRAM/VERSION")" = "$PUBLISHED_VERSION" ]
	run "$PROGRAM/bin/eng" update
	[ "$status" -eq 0 ]
	[[ "$output" == *"Engramma is up to date"* ]]
}

@test "a failed download or checksum gives its reason and keeps the installed program" {
	fake_releases
	local package="$TEST_ROOT/releases/v$PUBLISHED_VERSION"
	echo damaged >>"$(echo "$package"/*.tar.gz)"
	run "$PROGRAM/bin/eng" update
	[ "$status" -eq 1 ]
	[[ "$output" == *"Update stopped: Release checksum mismatch"* ]]
	rm "$package"/*.tar.gz
	run "$PROGRAM/bin/eng" update
	[ "$status" -eq 1 ]
	[[ "$output" == *"Update stopped: Cannot download engramma-$PUBLISHED_VERSION"*"curl: (37)"* ]]
	[ "$(cat "$PROGRAM/VERSION")" = "$INSTALLED_VERSION" ]
	[ -z "$(find "$TEST_ROOT" -maxdepth 1 -name '.engramma-download-*')" ]
}

# The program in a clone of the project, whose remote answers from a local directory.
installed_clone() {
	fake_releases
	local project="$TEST_ROOT/project.git" next="engramma-$PUBLISHED_VERSION"
	rm "$PROGRAM/CHANGELOG.md"
	echo /bin/ >"$PROGRAM/.gitignore"
	git -C "$PROGRAM" init -q
	git -C "$PROGRAM" add .
	git -C "$PROGRAM" commit -qm installed
	git clone -q "$PROGRAM" "$TEST_ROOT/$next"
	echo "$PUBLISHED_VERSION" >"$TEST_ROOT/$next/VERSION"
	git -C "$TEST_ROOT/$next" commit -qam published
	git -C "$TEST_ROOT/$next" tag "v$PUBLISHED_VERSION"
	git clone -q --bare "$TEST_ROOT/$next" "$project"
	(
		cd "$TEST_ROOT/releases/v$PUBLISHED_VERSION"
		tar -czf "$next.tar.gz" -C "$TEST_ROOT" "$next/VERSION" "$next/.gitignore"
		sha256sum "$next.tar.gz" >>SHA256SUMS
	)
	git -C "$PROGRAM" remote add origin git@github.com:nikazzio/engramma-cli.git
	printf '#!/bin/sh\nexec git upload-pack "%s"\n' "$project" >"$TEST_ROOT/ssh"
	chmod +x "$TEST_ROOT/ssh"
	export GIT_SSH="$TEST_ROOT/ssh" GIT_SSH_VARIANT=simple
}

@test "an update of a clone stopped halfway is finished from the app and from the CLI" {
	installed_clone
	local git
	git="$(command -v git)"
	cp -a "$PROGRAM" "$TEST_ROOT/installed"
	mkdir -p "$HOME/.local/bin"
	for finish in cli app; do
		rm -rf "$PROGRAM"
		cp -a "$TEST_ROOT/installed" "$PROGRAM"
		# shellcheck disable=SC2016
		printf '#!/bin/sh\ncase " $* " in *" merge "*) echo "no merge today" >&2; exit 1 ;; esac\nexec %s "$@"\n' "$git" >"$HOME/.local/bin/git"
		chmod +x "$HOME/.local/bin/git"
		SYNC="$PROGRAM/bin/eng"
		run_in_terminal 100 '\033[C\n\n' 'timeout 9 "$SYNC" --color never app update'
		[ "$status" -eq 0 ]
		[[ "$output" == *"Update stopped: no merge today"*"stopped halfway. Open Update Engramma again"* ]]
		[ "$(cat "$PROGRAM/VERSION")" = "$INSTALLED_VERSION" ]
		rm "$HOME/.local/bin/git"
		if [[ "$finish" == cli ]]; then
			run "$SYNC" update
		else
			run_in_terminal 100 '\033[C\n\n' 'timeout 9 "$SYNC" --color never app update'
			[[ "$output" == *"[ Finish update"* ]]
		fi
		[ "$status" -eq 0 ]
		[[ "$output" == *"Updated Engramma to $PUBLISHED_VERSION"* ]]
		[ "$(cat "$PROGRAM/VERSION")" = "$PUBLISHED_VERSION" ]
		[ "$(tail -c 14 "$PROGRAM/bin/eng")" = "$PUBLISHED_VERSION" ]
		[ -z "$(git -C "$PROGRAM" status --porcelain)" ]
	done
}
