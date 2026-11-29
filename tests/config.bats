#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	CONFIG="$XDG_CONFIG_HOME/engramma/config"
	mkdir -p "$(dirname "$CONFIG")"
}

teardown() {
	teardown_sandbox
}

@test "config lists every setting with its default and what it does" {
	run "$SYNC" config
	[ "$status" -eq 0 ]
	[[ "$output" == *"~/.config/engramma/config"* ]]
	[[ "$output" == *"threads"*"3"*"default"*"repos cloned or updated at the same time"* ]]
	[[ "$output" == *"parallel"*"true"*"default"* ]]
	[[ "$output" == *"icons"*"auto"*"default"* ]]
	[[ "$output" == *"theme"*"auto"*"default"* ]]
	[[ "$output" == *"workspaces_root"*"~/workspace"*"default"* ]]
	[[ "$output" == *"logs_keep"*"20"*"default"* ]]
}

@test "config shows values from the file and the variables that override it" {
	printf 'threads = 5  # more at once\ntheme = basic\nicons = ascii\n' >"$CONFIG"
	run env ENGRAMMA_ICONS=nerd "$SYNC" config
	[ "$status" -eq 0 ]
	[[ "$output" == *"threads"*"5"*"file"* ]]
	[[ "$output" == *"theme"*"basic"*"file"* ]]
	[[ "$output" == *"icons"*"nerd"*"ENGRAMMA_ICONS"* ]]
}

@test "invalid values and unknown keys fall back to the default and are reported" {
	printf 'threads = many\nlog_keep = 5\n' >"$CONFIG"
	run "$SYNC" config
	[[ "$output" == *"threads"*"3"*"default"* ]]
	[[ "$output" == *"threads = many is not valid (expected a number from 1): using 3"* ]]
	[[ "$output" == *"unknown key 'log_keep'"* ]]
	run "$SYNC" check
	[[ "$output" == *"configuration: threads = many is not valid"* ]]
	[[ "$output" == *"configuration: unknown key 'log_keep'"* ]]
}

@test "config rejects arguments and options" {
	run "$SYNC" config demo
	[ "$status" -eq 2 ]
	run "$SYNC" config -v
	[ "$status" -eq 2 ]
}

@test "workspaces_root chooses where workspace directories are created" {
	printf 'workspaces_root = ~/dev\n' >"$CONFIG"
	"$SYNC" sync demo >/dev/null
	[ -d "$HOME/dev/demo/alpha/.git" ]
	[ ! -e "$HOME/workspace/demo" ]
	run "$SYNC" new other ../outside
	[ "$status" -eq 2 ]
	[[ "$output" == *"relative to ~/dev"* ]]
}

@test "logs_keep limits the logs kept" {
	printf 'logs_keep = 2\n' >"$CONFIG"
	"$SYNC" check >/dev/null || true
	"$SYNC" check >/dev/null || true
	"$SYNC" check >/dev/null || true
	[ "$(find "$XDG_STATE_HOME/engramma/logs" -name '*.log' | wc -l)" -eq 2 ]
}
