# shellcheck shell=bash
# shellcheck disable=SC2153 # FILE, REF, CMD and the other colors come from lib/theme.sh

# Small commands that act on engramma itself and print a few lines, without the
# header and the blocks of sync and check: save, new, add, log.

say_done() { echo " ${GREEN}✓${RESET} $*"; }
say_fail() { echo " ${RED}✗${RESET} $*" >&2; }

workspace_save_paths() {
	printf 'workspaces/%s\n' "$1"
	if [[ "$CLAUDE_MEMORY" == off ]]; then
		printf ':(exclude,literal)workspaces/%s/memory\n' "$1"
	fi
}

workspace_sync_paths() {
	local area="$1" repo="$2" base="workspaces/$1" spec changed
	if [[ -z "$repo" ]]; then
		workspace_save_paths "$area"
		return
	fi

	local scopes=("$base/repo-notes/$repo.md" "$base/repo-files/$repo" "$base/skills/$repo")
	if [[ "$CLAUDE_MEMORY" == on ]]; then scopes+=("$base/memory/$repo"); fi
	for spec in "${scopes[@]}"; do
		spec=":(top,literal)$spec"
		changed="$(engramma_git status --porcelain -- "$spec")" || return 1
		if [[ -n "$changed" ]]; then printf '%s\n' "$spec"; fi
	done
}

has_unsynced_claude_memory() {
	[[ "$CLAUDE_MEMORY" == off && -n "$(engramma_git status --porcelain -- ":(top,literal)workspaces/$1/memory${2:+/$2}")" ]]
}

# Commits, and pushes, only the files of one workspace (or of the global part):
# the notes of different sessions stay in separate commits.
save_engramma() {
	local area="${1:-}" message="${2:-}" paths=() changed ahead
	[[ -n "$area" ]] || fail_usage "eng save needs a workspace, or global"
	if [[ "$area" == global ]]; then
		paths=(global)
		[[ -d "$ENGRAMMA_DIR/skills" ]] && paths+=(skills)
		message="${message:-chore(global): update global configuration}"
	else
		is_workspace "$area" || fail_usage "Unknown workspace: '$area' (available: $(available_workspaces), or global)"
		mapfile -t paths < <(workspace_save_paths "$area")
		message="${message:-docs($area): update notes and memory}"
	fi
	is_engramma_repo || { say_fail "$(path "$ENGRAMMA_DIR") is not a git repo"; return 1; }
	MODE=run check_git_lock "$ENGRAMMA_DIR"
	if [[ "$area" != global ]] && has_unsynced_claude_memory "$area"; then
		echo "   Claude memory excluded from the save of $area"
		memory_worktree_changes "$area" excluded "memory sync is off"
	fi
	changed="$(engramma_git status --porcelain --untracked-files=all -- "${paths[@]}" | wc -l)"
	if ((changed == 0)); then
		echo " ${DIM}nothing to save in $area${RESET}"
		if ! $REQUIRE_PUSH; then
			has_engramma_remote || return 0
			ahead="$(engramma_git rev-list --count '@{upstream}..HEAD' 2>/dev/null)" || {
				say_fail "cannot check the commits to push to the remote"
				return 1
			}
			((ahead)) || return 0
			echo " $(plural "$ahead" commit) already saved, to push to the remote"
		fi
	else
		if ! commit_archive_with_memory_report "$message" "${paths[@]}"; then
			say_fail "commit failed"
			return 1
		fi
		say_done "$(plural "$changed" file) in one commit ${REF}$(engramma_git rev-parse --short HEAD)${RESET} ${DIM}· $message${RESET}"
	fi
	if ! has_engramma_remote; then
		memory_unsent_without_remote
		if $REQUIRE_PUSH; then
			say_fail "Workspace saved locally. Nothing sent: no upstream branch configured."
			return 1
		fi
		return 0
	fi
	load_ssh_agent
	if push_archive_with_memory_report; then
		say_done "pushed: the other computers receive it with ${CMD}eng sync${RESET}"
	else
		say_fail "push failed ${DIM}(SSH key in the agent? then ${CMD}git -C $(tilde "$ENGRAMMA_DIR") push${RESET}${DIM})${RESET}"
		return 1
	fi
}

# The end of a sync: the archive saves and pushes the selected workspaces in its
# own block, then reports what is still only on this computer.
save_and_send_archive() {
	block "archive" "$(tilde "$ENGRAMMA_DIR")"
	send_workspace_updates "$@"
	report_engramma_unsaved
	block_end
}

# Exchange only the selected workspace data. Git pushes earlier commits on
# the same branch too, including a commit left by an interrupted sync.
send_workspace_updates() {
	local area paths=() selected_paths changed ahead behind
	[[ "$(engramma_git rev-parse --show-toplevel 2>/dev/null)" == "$ENGRAMMA_DIR" ]] || return 0
	for area in "$@"; do
		if ! selected_paths="$(workspace_sync_paths "$area" "$REQUESTED_REPO")"; then
			problem "Cannot read the archive changes"
			return
		fi
		if [[ -n "$selected_paths" ]]; then
			mapfile -t -O "${#paths[@]}" paths <<<"$selected_paths"
		fi
		if has_unsynced_claude_memory "$area" "$REQUESTED_REPO"; then
			warn "Claude memory excluded from the save of $area${REQUESTED_REPO:+/$REQUESTED_REPO}"
			memory_worktree_changes "$area" excluded "memory sync is off" "$REQUESTED_REPO"
		fi
	done
	if [[ -n "$(engramma_git ls-files -u)" ]] || engramma_git rev-parse -q --verify MERGE_HEAD >/dev/null; then
		problem "Pending merge in the archive: complete it before running eng sync again"
		return
	fi
	if ((${#paths[@]})); then
		changed="$(engramma_git status --porcelain -- "${paths[@]}")" || { problem "Cannot read the changes of the archive"; return; }
		if [[ -n "$changed" ]]; then
			if ! commit_archive_with_memory_report "Update workspace context" "${paths[@]}"; then
				problem "Local save failed: check the archive before switching computer"
				return
			fi
			ok "Context saved on this computer"
		fi
	fi
	if ! has_engramma_remote; then
		memory_unsent_without_remote
		problem "Local-only archive: configure the remote branch to push the context"
		return
	fi
	if [[ "$ENGRAMMA_FETCH" != ok ]]; then
		memory_pending_send "fetch failed; comparing with the last known remote state"
		problem "Archive kept on this computer: receive and push not confirmed. Retry with eng sync"
		return
	fi
	behind="$(engramma_git rev-list --count 'HEAD..@{upstream}')" || { problem "Remote state not verified"; return; }
	if ((behind)); then
		memory_pending_send "remote updates not applied"
		problem "Remote updates not applied: local context kept, push suspended"
		return
	fi
	ahead="$(engramma_git rev-list --count '@{upstream}..HEAD')" || { problem "Commits to push not verified"; return; }
	((ahead)) || return 0
	if push_archive_with_memory_report; then
		ok "$(plural "$ahead" "archive commit") pushed"
	else
		problem "Commits saved on this computer, push failed: retry with eng sync"
	fi
}

# The skeleton of a new workspace: README, folder and an empty list of repos.
new_workspace() (
	local name="${1:-}" location="${2:-}" dir staging root destination
	(( $# <= 2 )) || fail_usage "Usage: eng new <workspace> [directory]"
	[[ "$name" =~ ^[a-z0-9][a-z0-9._-]*$ ]] || fail_usage "eng new needs a workspace name (lowercase letters, digits, - . _)"
	# "eng <name>" must stay unambiguous: a command or "global" always wins.
	[[ " $RESERVED_NAMES " != *" $name "* ]] || fail_usage "'$name' is a name reserved for eng commands: choose another"
	if [[ -n "$location" ]]; then
		root="$(realpath -m -- "$DEFAULT_WORKSPACES_ROOT")" || return 1
		destination="$(realpath -m -- "$root/$location")" || return 1
		if [[ "$location" = /* || "$location" =~ [[:space:]#] || "/$location/" = */../* || "$destination" != "$root/"* ]]; then
			fail_usage "The directory must be relative to $(tilde "$DEFAULT_WORKSPACES_ROOT"), without spaces, # or .."
		fi
	fi
	dir="$ENGRAMMA_DIR/workspaces/$name"
	[[ ! -e "$dir" && ! -L "$dir" ]] || { say_fail "workspace $name already exists"; return 1; }
	staging="$(mktemp -d -- "$ENGRAMMA_DIR/workspaces/.new-XXXXXXXX")" || { say_fail "cannot prepare $name"; return 1; }
	trap 'rm -rf -- "$staging"' EXIT
	if [[ -n "$location" ]]; then
		printf '%s\n' "$location" >"$staging/location.txt" || { say_fail "writing the directory failed"; return 1; }
	fi
	printf '# <directory> <git url> [main branch]\n' >"$staging/repos.txt" || { say_fail "writing the repo list failed"; return 1; }
	if ! cat >"$staging/README.md" <<EOF
# $name

<what the workspace contains, in one line>

## Repo

| Repo | What | Main branch |
|---|---|---|

Directory: \`${location:-$name}\` under the workspaces root (\`eng config\`).
EOF
	then
		say_fail "writing the workspace description failed"
		return 1
	fi
	if ! mv -Tn -- "$staging" "$dir" || [[ -e "$staging" ]]; then
		say_fail "creating workspace $name failed"
		return 1
	fi
	say_done "workspace ${REPO}$name${RESET} created in $(path "$dir")"
	echo "   ${DIM}then:${RESET} ${CMD}eng add $name <git url>${RESET}${DIM}, the description in the README, and ${RESET}${CMD}eng sync $name${RESET}"
)

# Adds a repo to the list of a workspace; eng sync clones it.
add_repo() (
	local name="${1:-}" url="${2:-}" branch="${3:-}" folder file staging newline=""
	(( $# <= 3 )) || fail_usage "Usage: eng add <workspace> <git url> [main branch]"
	[[ -n "$name" && -n "$url" ]] || fail_usage "Usage: eng add <workspace> <git url> [main branch]"
	[[ "$name" =~ ^[a-z0-9][a-z0-9._-]*$ ]] || fail_usage "Invalid workspace name: '$name'"
	is_workspace "$name" || fail_usage "Unknown workspace: '$name' (available: $(available_workspaces))"
	folder="${url%.git}" folder="${folder##*[/:]}"
	[[ -n "$folder" && "$folder" != . && "$folder" != .. && "$folder" != .git && "$folder" != _workspace && "$folder" != -* && ! "$url" =~ [[:space:]#] ]] || fail_usage "Invalid URL or repo directory name"
	[[ -z "$branch" || ( ! "$branch" =~ [[:space:]#] && "$branch" != -* ) ]] || fail_usage "Invalid branch name"
	if is_reserved_repo_folder "$folder"; then
		fail_usage "'$folder' is a directory reserved for the workspace"
	fi
	file="$ENGRAMMA_DIR/workspaces/$name/repos.txt"
	if [[ "$(realpath -- "${file%/*}")" != "$ENGRAMMA_DIR/workspaces/"* ]]; then
		say_fail "the workspace directory must be inside the archive"
		return 1
	fi
	if [[ -L "$file" || ( -e "$file" && ! -f "$file" ) ]]; then
		say_fail "the repo list must be a regular file"
		return 1
	fi
	if [[ -f "$file" ]] && awk -v name="$folder" '$1 == name { found=1 } END { exit !found }' "$file"; then
		say_fail "$folder is already in $(path "$file")"
		return 1
	fi
	# A last line without its newline would swallow the new entry.
	staging="$(mktemp -- "${file%/*}/.repos-XXXXXXXX")" || { say_fail "cannot prepare the repo list"; return 1; }
	trap 'rm -f -- "$staging"' EXIT
	if [[ -f "$file" ]]; then
		cp -p -- "$file" "$staging" || { say_fail "copying the repo list failed"; return 1; }
		[[ -s "$staging" && "$(tail -c 1 "$staging")" != "" ]] && newline=$'\n'
	fi
	if ! printf '%s%s %s%s\n' "$newline" "$folder" "$url" "${branch:+ $branch}" >>"$staging" || ! mv -T -- "$staging" "$file"; then
		say_fail "writing the repo list failed"
		return 1
	fi
	say_done "${TEXT}$folder${RESET} added to $(path "$file")"
	echo "   ${DIM}then:${RESET} ${CMD}eng sync $name${RESET} ${DIM}clones it; also add it to the table in the workspace README${RESET}"
)

# The log of the last run: in the pager in a terminal, printed otherwise.
# eng config: every setting with the value in use, where it comes from and what
# it does, then the lines of the file that are not valid.
show_config() {
	local key problem CONFIG_VALUE CONFIG_SOURCE
	echo " ${TITLE}configuration${RESET}  ${DIM}$(tilde "$CONFIG_FILE")${RESET}"
	for key in "${CONFIG_KEYS[@]}"; do
		config_setting "$key"
		printf '   %s%-16s%s %s%-14s%s %s%-14s %s%s\n' "$TEXT" "$key" "$RESET" "$REF" "$CONFIG_VALUE" "$RESET" \
			"$DIM" "$CONFIG_SOURCE" "${CONFIG_DESCRIPTIONS[$key]}" "$RESET"
	done
	while IFS= read -r problem; do
		echo "   ${YELLOW}$ICON_WARN${RESET} $problem"
	done < <(config_problems)
}

# In check, sync and setup: the configuration lines that are not valid.
report_config() {
	local problem
	while IFS= read -r problem; do
		warn "configuration: $problem"
	done < <(config_problems)
}

show_last_log() {
	local last
	IFS= read -r -d '' last < <(logs_newest_first) || last=""
	[[ -n "$last" ]] || { say_fail "no log in $(path "$LOG_DIR")"; return 1; }
	if $IS_INTERACTIVE; then
		${PAGER:-less} "$last"
	else
		cat "$last"
	fi
}

note_content() {
	if [[ -e "$1" ]]; then cat -- "$1" || return 1; fi
	printf '\n%s\n' "$2"
}

append_note() {
	local text="${!#}" directory=docs filename=notes.md folder url found=false
	[[ "$text" =~ [^[:space:]] ]] || fail_usage "A note needs text"
	if (($# == 2)); then
		while read -r folder url _; do
			[[ "$folder" == "$1" && -n "$url" ]] && found=true
		done < <(repo_entries)
		if ! $found || [[ "$1" == */* || "$1" == . || "$1" == .. || "$1" == -* || "$1" =~ [[:cntrl:]] ]] || is_reserved_repo_folder "$1"; then
			fail_usage "Unknown or invalid repository: $1"
		fi
		directory=repo-notes filename="$1.md"
	fi
	local file="$WORKSPACE_NOTES_DIR/$directory/$filename"
	[[ "$(realpath -m -- "$file")" == "$file" && ( ! -e "$file" || -f "$file" ) ]] || {
		say_fail "Unsafe note destination: $file"; return 1
	}
	local before
	if ! before="$(installation_fingerprint "$file")" ||
		! write_file_atomically "$file" "$before" note_content "$file" "$text"; then
		say_fail "Cannot append note to $(tilde "$file"). Check for local edits or write errors."
		return 1
	fi
	say_done "Note added to $(tilde "$file"). Send it with eng save $WORKSPACE_NAME."
}

preview_files() {
	local mode="$1" symbol="$2" action="$3" color="$4" records="$5"
	local record code file mark label tint change
	[[ -n "$records" ]] || return 0
	while IFS= read -r record; do
		mark="$symbol" label="$action" tint="$color"
		if [[ "$mode" == local ]]; then
			code="${record:0:2}" file="${record:3}"
		else
			code="${record%%$'\t'*}" file="${record#*$'\t'}"
		fi
		case "$code" in
			UU|AA|DD|AU|UA|UD|DU) mark="!" label="Compare" tint="$YELLOW" change="unmerged" ;;
			*R*) change="renamed" ;;
			*C*) change="copied" ;;
			*D*) change="deleted" ;;
			*A*|"??") change="added" ;;
			*T*) change="type changed" ;;
			*) change="modified" ;;
		esac
		printf '  %s%s %-8s%s %s  %s(%s)%s\n' "$tint" "$mark" "$label" "$RESET" "$file" "$DIM" "$change" "$RESET"
	done <<<"$records"
}

workspace_diff() {
	local -a paths
	local changes outgoing="" incoming="" upstream=false ahead=0 behind=0
	local send="↑" receive="↓"
	if [[ "$ICON_SET" == ascii ]]; then send="->"; receive="<-"; fi
	mapfile -t paths < <(workspace_save_paths "$WORKSPACE_NAME")
	changes="$(engramma_git status --porcelain --untracked-files=all -- "${paths[@]}")" || return 1
	if has_engramma_remote; then
		upstream=true
		ahead="$(engramma_git rev-list --count '@{upstream}..HEAD')" || return 1
		behind="$(engramma_git rev-list --count 'HEAD..@{upstream}')" || return 1
		outgoing="$(engramma_git diff --name-status '@{upstream}...HEAD')" || return 1
		incoming="$(engramma_git diff --name-status 'HEAD...@{upstream}')" || return 1
	fi
	printf '\n  %s%s%s  %sArchive preview%s\n' "$REPO" "$WORKSPACE_NAME" "$RESET" "$TITLE" "$RESET"
	printf '  %sPreview only. Remote status is based on the last fetch.%s\n\n' "$DIM" "$RESET"
	if [[ -n "$changes" ]]; then
		printf '  %sWorkspace changes%s · files to save on this computer\n' "$TITLE" "$RESET"
		preview_files local "$ICON_DONE" Save "$YELLOW" "$changes"
	else
		printf '  %s%s%s  No workspace files to save.\n' "$GREEN" "$ICON_OK" "$RESET"
	fi
	if ! $upstream; then
		printf '  %s!%s  No upstream configured. Sending and receiving cannot be checked.\n' "$YELLOW" "$RESET"
		return 0
	fi
	if ((ahead == 0 && behind == 0)); then
		printf '  %s%s%s  No archive commits to send or receive as of the last known remote state.\n' "$GREEN" "$ICON_OK" "$RESET"
	else
		printf '\n  %sArchive branch%s · includes all workspaces\n' "$TITLE" "$RESET"
		printf '  %s%s to send%s · %s%s to receive%s\n' "$YELLOW" "$(plural "$ahead" commit)" "$RESET" "$CYAN" "$(plural "$behind" commit)" "$RESET"
		preview_files history "$send" Send "$YELLOW" "$outgoing"
		preview_files history "$receive" Receive "$CYAN" "$incoming"
	fi
	return 0
}

workspace_changes() (
	local key dir file previous head staging
	key="$(printf '%s' "$ENGRAMMA_DIR" | sha256sum)" || return 1
	dir="$ENGRAMMA_STATE_DIR/reviews/${key%% *}"
	file="$dir/$WORKSPACE_NAME"
	head="$(engramma_git rev-parse --verify HEAD)" || return 1
	umask 077
	mkdir -p -- "$dir" || return 1
	if [[ -f "$file" ]]; then
		read -r previous <"$file" || return 1
		[[ "$previous" =~ ^[a-f0-9]{40,64}$ ]] || return 1
		engramma_git diff --name-status "$previous" "$head" -- "workspaces/$WORKSPACE_NAME" || return 1
	else
		echo "Tracking committed changes in $WORKSPACE_NAME from this review."
	fi
	staging="$(mktemp -- "$dir/.review-XXXXXXXX")" || return 1
	trap 'rm -f -- "$staging"' EXIT
	printf '%s\n' "$head" >"$staging" && mv -T -- "$staging" "$file"
)
