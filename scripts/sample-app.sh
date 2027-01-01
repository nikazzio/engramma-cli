#!/usr/bin/env bash
# Open the terminal app on sample workspaces in a throwaway home. Every remote
# is a local directory. Run it with `make app`. Leaving the app deletes the data.
set -euo pipefail

mode="${1:-}"
# shellcheck source=scripts/demo-env.sh
source "$(dirname -- "${BASH_SOURCE[0]}")/demo-env.sh"
trap 'cd /; rm -rf "$DEMO"' EXIT
archive="$HOME/engramma-data"

commit() { git -C "$1" add -A && git -C "$1" commit -qm "$2"; }

# project <workspace> <repo>: a bare remote registered under a readable address.
project() {
	local url="https://example.com/team/$2.git"
	git clone -q --bare "$DEMO/seed" "$DEMO/$2.git"
	git config --file "$GIT_CONFIG_GLOBAL" --add url."$DEMO/$2.git".insteadOf "$url"
	eng add "$1" "$url" >/dev/null
}

# Add 49 local checkouts to the six registrations in the standard sample.
large_sample() {
	local group number name
	for group in analytics billing commerce data design infrastructure mobile; do
		eng new "$group" >/dev/null
		for number in {1..7}; do
			name="project-$number"
			printf '%s = "%s"\n' "$name" "$DEMO_PROJECT_URL" >>"$archive/workspaces/$group/workspace.toml"
			git clone -q "$DEMO_PROJECT_URL" "$HOME/workspace/$group/$name"
		done
	done
	mkdir -p "$HOME/workspace/demo"
}

printf '# Demo\n' >"$DEMO/seed/README.md"
commit "$DEMO/seed" "Add readme"
{
	project studio storefront
	for name in platform labs travel; do eng new "$name"; done
	project platform gateway
	project platform worker
	project labs prototype
	project travel booking
	eng sync studio platform --yes --non-interactive --plain
} >/dev/null 2>&1 || true
if [[ "$mode" == large ]]; then
	large_sample
	git clone -q https://example.com/team/booking.git "$HOME/workspace/travel/booking"
fi
rm -f "$DEMO/remote.git/hooks/rejected-once"

git config --file "$GIT_CONFIG_GLOBAL" url."$DEMO/remote.git".insteadOf https://github.com/example/notes.git
git -C "$archive" remote set-url origin https://github.com/example/notes.git

notes="$archive/workspaces/studio/repo-notes"
mkdir -p "$notes" "$archive/shared/claude"
printf '# Storefront\n\nStaging uses port 8080.\nDeploy on Friday.\nAsk the design team before changing the checkout page.\n' >"$notes/storefront.md"
printf '# Shared rules\n\nKeep answers short.\n' >"$archive/shared/claude/CLAUDE.md"
commit "$archive" "Describe storefront"
git -C "$archive" push -q 2>/dev/null || git -C "$archive" push -q
rm -f "$DEMO/remote.git/hooks/rejected-once"

# Waiting for review: one commit to send, edits in two areas and a new note.
mkdir -p "$archive/workspaces/platform/repo-notes"
printf '# Gateway\n\nRestart it after a certificate change.\n' >"$archive/workspaces/platform/repo-notes/gateway.md"
commit "$archive" "Add gateway note"
printf '# Storefront\n\nStaging uses port 9090.\nDeploy on Friday.\nAsk the design team before changing the checkout page.\nThe payment sandbox resets every night.\n' >"$notes/storefront.md"
printf '# Catalog API\n\nThe search index needs a rebuild after a schema change.\n' >"$notes/catalog-api.md"
printf '# Shared rules\n\nKeep answers short.\nRun focused tests first.\n' >"$archive/shared/claude/CLAUDE.md"

# One checkout for each state of the tree.
printf 'Local edit\n' >>"$HOME/workspace/studio/storefront/README.md"
git clone -q "$DEMO/gateway.git" "$DEMO/colleague"
printf 'Update\n' >>"$DEMO/colleague/README.md"
commit "$DEMO/colleague" "Update from a colleague"
git -C "$DEMO/colleague" push -q
git -C "$HOME/workspace/platform/gateway" fetch -q
if [[ "$mode" == offline ]]; then
	# Simulate a previous session losing connectivity after a good check.
	# Restore the local remote before startup so Check again can recover.
	eng check platform --repo gateway --plain >/dev/null 2>&1 || true
	mv "$DEMO/gateway.git" "$DEMO/disconnected.git"
	eng check platform --repo gateway --plain >/dev/null 2>&1 || true
	mv "$DEMO/disconnected.git" "$DEMO/gateway.git"
else
	git -C "$HOME/workspace/platform/worker" remote set-url origin https://example.com/other/worker.git
fi
mkdir -p "$HOME/workspace/labs"

if [[ "$mode" == incoming ]]; then
	touch "$DEMO/remote.git/hooks/rejected-once"
	git -C "$archive" push -q
	git clone -q "$DEMO/remote.git" "$DEMO/desktop"
	printf '# Gateway\n\nRestart it after a certificate change.\nThe staging certificate expires in March.\n' >"$DEMO/desktop/workspaces/platform/repo-notes/gateway.md"
	commit "$DEMO/desktop" "Edit from the desktop"
	git -C "$DEMO/desktop" push -q
	rm "$DEMO/remote.git/hooks/rejected-once"
	git -C "$archive" fetch -q
elif [[ "$mode" == diverged ]]; then
	git clone -q "$DEMO/remote.git" "$DEMO/desktop"
	printf '# Storefront\n\nStaging uses port 7070.\nDeploy on Friday.\nAsk the design team before changing the checkout page.\n' >"$DEMO/desktop/workspaces/studio/repo-notes/storefront.md"
	commit "$DEMO/desktop" "Edit from the desktop"
	touch "$DEMO/remote.git/hooks/rejected-once"
	git -C "$DEMO/desktop" push -q
	rm "$DEMO/remote.git/hooks/rejected-once"
	git -C "$archive" fetch -q
fi

eng app || true
