#!/usr/bin/env bash
# Measure empty and populated check history against local Git remotes.
set -eo pipefail
root="$(CDPATH="" cd -- "$(dirname -- "$0")/.." && pwd)"
# shellcheck source=scripts/demo-env.sh
source "$root/scripts/demo-env.sh"
trap 'rm -rf -- "$DEMO"' EXIT
unset CI ENGRAMMA_VERBOSE
export LC_ALL=C
export NO_COLOR=1
printf '%-6s %-6s %-22s %10s %10s\n' Repos State Phase Millis 'Git calls'
manifest="$HOME/engramma-data/workspaces/studio/workspace.toml"
for count in 2 20 55; do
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
	XDG_STATE_HOME="$DEMO/seed" eng sync --yes studio --plain >"$DEMO/warmup"
	for mode in cold warm; do
		export XDG_STATE_HOME="$DEMO/state-$count-$mode"
		if [[ "$mode" == warm ]]; then
			eng check studio --plain >"$DEMO/prime"
		fi
		python3 "$root/scripts/benchmark-app.py" "$DEMO_PROGRAM" "$count" "$mode"
		for action in check sync; do
			if [[ "$mode" == warm ]]; then
				XDG_STATE_HOME="$XDG_STATE_HOME-$action" eng check studio --plain >"$DEMO/prime"
			fi
			trace="$DEMO/git-trace"
			: >"$trace"
			start="$(date +%s%N)"
			options=()
			if [[ "$action" == sync ]]; then options+=(--yes); fi
			GIT_TRACE2_EVENT="$trace" XDG_STATE_HOME="$XDG_STATE_HOME-$action" eng "$action" studio --plain --timings "${options[@]}" >"$DEMO/output"
			stop="$(date +%s%N)"
			python3 - "$count" "$mode" "$action" "$start" "$stop" "$trace" <<'PY'
import json
import sys

repos, mode, action, start, stop, trace = sys.argv[1:]
with open(trace) as events:
    calls = sum(json.loads(line)["event"] == "start" for line in events)
print(f"{repos:<6} {mode:<6} {action:<22} {(int(stop) - int(start)) / 1e6:10.2f} {calls:10}")
PY
		done
	done
done
