#!/usr/bin/env bash
# Measure warm, unchanged workspaces against local Git remotes.
set -eo pipefail
root="$(CDPATH="" cd -- "$(dirname -- "$0")/.." && pwd)"
# shellcheck source=scripts/demo-env.sh
source "$root/scripts/demo-env.sh"
trap 'rm -rf -- "$DEMO"' EXIT
unset CI ENGRAMMA_VERBOSE
export LC_ALL=C
export NO_COLOR=1
printf '%-6s %-6s %10s %10s\n' Repos Action Seconds 'Git calls'
manifest="$HOME/engramma-data/workspaces/studio/workspace.toml"
for count in 2 20; do
	{
		echo '[repos]'
		for ((i=1; i<=count; i++)); do
			printf 'project-%02d = "%s"\n' "$i" "$DEMO_PROJECT_URL"
		done
	} >"$manifest"
	git -C "$HOME/engramma-data" add -- workspaces/studio/workspace.toml
	git -C "$HOME/engramma-data" commit -qm 'Prepare benchmark'
	touch "$DEMO/remote.git/hooks/rejected-once"
	git -C "$HOME/engramma-data" push -q
	eng sync --yes studio --plain >"$DEMO/warmup"
	for action in check sync; do
		trace="$DEMO/git-trace"
		: >"$trace"
		start="$(date +%s%N)"
		GIT_TRACE2_EVENT="$trace" eng "$action" studio --plain >"$DEMO/output"
		stop="$(date +%s%N)"
		python3 - "$count" "$action" "$start" "$stop" "$trace" <<'PY'
import json
import sys

repos, action, start, stop, trace = sys.argv[1:]
with open(trace) as events:
    calls = sum(json.loads(line)["event"] == "start" for line in events)
print(f"{repos:<6} {action:<6} {(int(stop) - int(start)) / 1e9:10.2f} {calls:10}")
PY
	done
done
