#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
}

teardown() {
	teardown_sandbox
}

@test "update shows linked release notes without commit links or repeated bullets" {
	local current=0.1.0-beta.41 next=0.1.0-beta.42 target version stem
	local builds="$TEST_ROOT/build" releases="$TEST_ROOT/releases" program="$TEST_ROOT/program"
	target="$(uname -m)-unknown-linux-musl"
	mkdir -p "$program"

	for version in "$current" "$next"; do
		stem="engramma-$version-$target"
		mkdir -p "$builds/$stem/bin" "$releases/v$version"
		cp "$SYNC" "$builds/$stem/bin/eng"
		echo "$version" >"$builds/$stem/VERSION"
		cat >"$builds/$stem/CHANGELOG.md" <<'NOTES'
## [0.1.0-beta.42](https://example.test/compare) (2026-12-18)

### Features

* add menus ([#41](https://example.test/issues/41)) ([1f323ea](https://example.test/commit/1f323ea))
* fix stale list ([b273c82](https://example.test/commit/b273c82)), closes [#27](https://example.test/issues/27)
* add menus ([#41](https://example.test/issues/41)) ([abcdef0](https://example.test/commit/abcdef0))
NOTES
		tar -czf "$releases/v$version/$stem.tar.gz" -C "$builds" "$stem/bin/eng" "$stem/VERSION" "$stem/CHANGELOG.md"
		(cd "$releases/v$version" && sha256sum "$stem.tar.gz" >SHA256SUMS)
		if [[ "$version" == "$current" ]]; then
			cp -a "$builds/$stem"/. "$program/"
		fi
	done
	printf '[{"tag_name":"v%s","draft":false},{"tag_name":"v%s","draft":false}]\n' "$current" "$next" >"$TEST_ROOT/releases.json"
	ENGRAMMA_RELEASES_API="file://$TEST_ROOT/releases.json" ENGRAMMA_DOWNLOADS="file://$releases" run "$program/bin/eng" update
	[ "$status" -eq 0 ]
	[[ "$output" == *"0.1.0-beta.42 · 2026-12-18"* ]]
	[[ "$output" == *"• fix stale list (closes #27)"* ]]
	[ "$(grep -Fc '• add menus (#41)' <<<"$output")" -eq 1 ]
	[[ "$output" != *"https://example.test"* ]]
	[ "$(cat "$program/VERSION")" = "$next" ]
}
