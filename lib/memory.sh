# shellcheck shell=bash

# Files are counted per operation: a file can be acquired locally, committed and
# sent during the same run. The terminal and the log share these records.
declare -A MEMORY_COUNTS=()
MEMORY_DETAILS=()
MEMORY_DIAGNOSTICS=()
MEMORY_LAST_COMMIT_BASE=""

memory_record() {
	local operation="$1" status="$2" scope="$3" file="$4" reason="${5:-}" line
	printf -v line '   memory · %s · %s · scope %q' "$operation" "$status" "$scope"
	if [[ -n "$file" ]]; then printf -v line '%s · file %q' "$line" "$file"; fi
	if [[ -n "$reason" ]]; then line+=" · $reason"; fi
	log_line "$line"
	if $VERBOSE; then MEMORY_DETAILS+=("$line"); fi
	if [[ -n "$file" ]]; then
		local key="$operation/$status"
		MEMORY_COUNTS[$key]=$((${MEMORY_COUNTS[$key]:-0} + 1))
	elif [[ "$status" == blocked ]]; then
		MEMORY_DIAGNOSTICS+=("$line")
	fi
}

print_memory_inventory() {
	local operation key line count totals shown=false
	local -a operations=("computer" "receive" "save" "push")
	local -a statuses=("copied" "available" "identical" "already linked" "to copy" "to link" "excluded" "conflict" "blocked" "received" "to receive" "saved" "to save" "pushed" "to push" "push to retry" "already on the remote")
	local status label
	for operation in "${operations[@]}"; do
		totals=()
		for status in "${statuses[@]}"; do
			key="$operation/$status"
			count="${MEMORY_COUNTS[$key]:-0}"
			((count)) || continue
			label="$status"
			if ((count != 1)) && [[ "$status" == conflict ]]; then label="conflicts"; fi
			totals+=("$count $label")
		done
		(("${#totals[@]}")) || continue
		if ! $shown; then put " ${TITLE}Claude memory${RESET} ${DIM}· inventory${RESET}"; shown=true; fi
		printf -v line '%s · ' "${totals[@]}"
		put "   $operation ${DIM}·${RESET} ${line% · }"
	done
	if $VERBOSE; then
		for line in "${MEMORY_DETAILS[@]}"; do printf '%s\n' "$line"; done
	else
		for line in "${MEMORY_DIAGNOSTICS[@]}"; do printf '%s\n' "$line"; done
	fi
	if $shown || (("${#MEMORY_DIAGNOSTICS[@]}")); then
		[[ -z "$LOG_FILE" ]] || put "   ${DIM}per-file detail:${RESET} ${CMD}eng log${RESET}"
		put ""
	fi
	return 0
}

# The status marker keeps find/sort errors detectable even with process
# substitution. NUL delimiters preserve whitespace and control bytes in names.
memory_directory_entries() {
	local directory="$1"
	local -n entries="$2"
	entries=()
	[[ ! -L "$directory" ]] || return 1
	[[ -e "$directory" ]] || return 0
	[[ -d "$directory" ]] || return 1
	mapfile -d '' -t entries < <(
		find -P "$directory" -mindepth 1 ! -type d -printf '%P\0' | LC_ALL=C sort -z
		printf '%s\0' "$?"
	)
	(("${#entries[@]}")) || return 1
	local status="${entries[-1]}"
	unset 'entries[-1]'
	[[ "$status" == 0 ]]
}

# Scan a single workspace or repository. An already managed link points to
# the archive, so read that directory only once and count each file once.
inventory_memory_scope() {
	local target="$1" link="$2" scope="$3" label="$4" file path_state
	local local_entries=() archive_entries=() order=() verified_copies=()
	local -A local_files=() archived_files=() classifications=() verified=()
	local managed=false linked_elsewhere=false scan_failed=false
	if [[ -L "$link" ]]; then
		if [[ "$(readlink "$link")" == "$target" ]]; then managed=true; else linked_elsewhere=true; fi
	else
		memory_directory_entries "$link" local_entries || scan_failed=true
	fi
	memory_directory_entries "$target" archive_entries || scan_failed=true
	for file in "${local_entries[@]}"; do local_files[$file]=1; order+=("$file"); done
	for file in "${archive_entries[@]}"; do
		archived_files[$file]=1
		[[ -v 'local_files[$file]' ]] || order+=("$file")
	done

	local special=false comparison
	for file in "${order[@]}"; do
		if { [[ -v 'local_files[$file]' ]] && [[ ! -f "$link/$file" || -L "$link/$file" ]]; } ||
			{ [[ -v 'archived_files[$file]' ]] && [[ ! -f "$target/$file" || -L "$target/$file" ]]; }; then
			classifications[$file]=special
			special=true
		elif [[ -v 'local_files[$file]' && -v 'archived_files[$file]' ]]; then
			cmp -s -- "$link/$file" "$target/$file"
			comparison=$?
			case "$comparison" in
				0) classifications[$file]=same ;;
				1) classifications[$file]=conflict ;;
				*) classifications[$file]=unreadable; scan_failed=true ;;
			esac
		elif [[ -v 'local_files[$file]' ]]; then
			if [[ -d "$target/$file" ]]; then classifications[$file]=conflict; else classifications[$file]=local; fi
		elif ! $managed && ! $linked_elsewhere && [[ -d "$link/$file" ]]; then
			classifications[$file]=conflict
		else
			classifications[$file]=archive
		fi
	done

	if $scan_failed; then
		path_state="incomplete inventory: unreadable directory or unexpected type"
		memory_record computer blocked "$scope" "" "$path_state"
		if [[ "$CLAUDE_MEMORY" == on ]]; then problem "$label: $path_state"; fi
	fi

	local before="$PROBLEM_COUNT" now_linked=false issue=""
	if [[ "$CLAUDE_MEMORY" == off ]]; then
		if (("${#order[@]}" == 0)); then memory_record computer excluded "$scope" "" "memory sync is off"; fi
	elif $scan_failed; then
		issue="incomplete inventory"
	elif $special; then
		issue="items of unsupported type"
		problem "$label: $issue"
	elif $linked_elsewhere; then
		issue="directory linked elsewhere"
		problem "$label: $issue"
		memory_record computer blocked "$scope" "" "$issue"
	elif [[ -d "$target" || "${#local_entries[@]}" -gt 0 ]]; then
		ensure_link "$target" "$link" "$label" adopt verified_copies
		if [[ -L "$link" && "$(readlink "$link")" == "$target" ]]; then
			now_linked=true
		elif [[ "$MODE" == run ]]; then
			issue="link failed; see the workspace diagnosis"
			if ((PROBLEM_COUNT == before)); then problem "$label: link not created"; fi
		fi
	else
		memory_record computer identical "$scope" "" "no memory found"
	fi

	for file in "${verified_copies[@]}"; do
		verified[$file]=1
		if [[ ! -v 'classifications[$file]' ]]; then
			classifications[$file]=local
			order+=("$file")
		fi
	done
	local status reason
	local conflict=false
	for file in "${order[@]}"; do
		if [[ "${classifications[$file]}" == conflict ]]; then conflict=true; fi
	done
	for file in "${order[@]}"; do
		reason=""
		if [[ "$CLAUDE_MEMORY" == off ]]; then
			status=excluded reason="memory sync is off"
		elif [[ -v 'verified[$file]' ]]; then
			status=copied reason="$issue"
		elif [[ "${classifications[$file]}" == special ]]; then
			status=excluded reason="unsupported file type"
		elif [[ "${classifications[$file]}" == unreadable ]]; then
			status=blocked reason="cannot compare the copies"
		elif [[ "${classifications[$file]}" == conflict ]]; then
			status=conflict reason="local and archive versions differ"
		elif [[ "${classifications[$file]}" == same ]]; then
			status=identical
		elif [[ "${classifications[$file]}" == local ]]; then
			if [[ -n "$issue" ]] || $conflict; then
				status=blocked reason="${issue:-another file in conflict in the same scope}"
			elif [[ "$MODE" != run ]]; then
				status="to copy"
			elif $now_linked && [[ -f "$target/$file" ]]; then
				status=identical reason="already present when linked"
			else
				status=blocked reason="file changed during acquisition"
			fi
		elif $managed && ! $scan_failed && ! $special; then
			status="already linked"
		elif $now_linked; then
			status=available
		elif [[ -n "$issue" ]] || $conflict; then
			status=blocked reason="${issue:-another file in conflict in the same scope}"
		else
			status="to link"
		fi
		memory_record computer "$status" "$scope" "$file" "$reason"
	done
}

# Changes to an entire Git archive can include other workspaces. Report net
# changes for the exact refs involved, including deleted files, without diffs
# containing their contents. A failed command yields a scoped diagnostic.
memory_git_changes() {
	local operation="$1" status="$2" reason="$3"
	shift 3
	local -a records=()
	mapfile -d '' -t records < <(
		engramma_git diff --name-status --no-renames -z "$@" -- ':(glob)workspaces/*/memory/**' 2>/dev/null
		printf '%s\0' "$?"
	)
	if [[ "${records[-1]:-1}" != 0 ]]; then
		memory_record "$operation" blocked archive "" "cannot rebuild the files from the Git references"
		return 1
	fi
	unset 'records[-1]'
	local i
	for ((i = 0; i + 1 < ${#records[@]}; i += 2)); do
		memory_archive_change "$operation" "$status" "${records[i+1]}" "${records[i]}" "$reason"
	done
}

# Commit and push can include files that do not participate in local linking.
memory_scope_note() {
	local workspace="$1" name="$2" entry
	local notes_dir="$ENGRAMMA_DIR/workspaces/$workspace"
	if [[ "$name" == _workspace ]]; then
		if [[ "$(workspace_memory_setting "$notes_dir")" == off ]]; then
			printf '%s' "directory memory excluded from local links"
		fi
		return
	fi
	while read -r entry _; do
		[[ "$entry" != "$name" ]] || return 0
	done < <(repo_entries "$notes_dir")
	printf '%s' "undeclared scope: excluded from local links"
}

memory_archive_change() {
	local operation="$1" status="$2" file="$3" change="$4" reason="$5" remainder scope extra workspace scope_note=""
	remainder="${file#workspaces/}"
	workspace="${remainder%%/*}"
	scope="$workspace"
	remainder="${remainder#*/memory/}"
	if [[ "$remainder" == */* ]]; then
		scope+="/${remainder%%/*}"
		if [[ "$operation" != receive && "$status" != excluded ]]; then
			scope_note="$(memory_scope_note "$workspace" "${remainder%%/*}")"
		fi
		remainder="${remainder#*/}"
	fi
	case "$change" in
		A) extra="added" ;;
		D) extra="deleted" ;;
		T) extra="type change" ;;
		*) extra="modified" ;;
	esac
	memory_record "$operation" "$status" "$scope" "$remainder" "$extra${reason:+ · $reason}${scope_note:+ · $scope_note}"
}

memory_unregistered_scope() {
	local root="$1" scope="$2" file files=()
	if [[ ! -d "$root" || -L "$root" ]]; then
		memory_record computer excluded "${scope%/*}" "${root##*/}" "item outside a declared scope"
		return 0
	fi
	if ! memory_directory_entries "$root" files; then
		memory_record computer blocked "$scope" "" "undeclared scope or unreadable path"
	fi
	for file in "${files[@]}"; do
		memory_record computer excluded "$scope" "$file" "scope not declared in the workspace"
	done
}

# Git prepares a temporary index for path-limited commits. Check exactly that
# index, including new files, and preserve any hooks already used by the archive.
checked_archive_commit() (
	local hooks original entry
	original="$(engramma_git rev-parse --path-format=absolute --git-path hooks)" || return 1
	hooks="$(mktemp -d)" || return 1
	trap 'rm -rf -- "$hooks"' EXIT
	if [[ -d "$original" ]]; then
		for entry in "$original"/*; do
			[[ -f "$entry" && -x "$entry" && "${entry##*/}" != pre-commit ]] || continue
			# Invoke each hook by its original path, including hooks that
			# locate helpers relative to $0 or forward their standard input.
			# shellcheck disable=SC2016
			printf '%s\n' '#!/bin/sh' 'exec "$ENGRAMMA_ORIGINAL_HOOKS/${0##*/}" "$@"' >"$hooks/${entry##*/}" &&
				chmod +x "$hooks/${entry##*/}" || return 1
		done
	fi
	ln -s -- "$LIB_DIR/check_secrets.py" "$hooks/pre-commit" || return 1
	ENGRAMMA_ORIGINAL_HOOKS="$original" engramma_git -c core.hooksPath="$hooks" commit "$@"
)

commit_archive_with_memory_report() {
	local message="$1" previous spec
	shift
	previous="$(engramma_git rev-parse --verify HEAD 2>/dev/null)" ||
		previous="$(engramma_git hash-object -t tree /dev/null)" || previous=""
	if ! engramma_git add -A -- "$@" || ! checked_archive_commit -q -m "$message" -- "$@"; then
		log_line "   Git · local archive save failed"
		if [[ "$CLAUDE_MEMORY" == on ]]; then
			for spec in "$@"; do
				[[ "$spec" != workspaces/* ]] ||
					memory_worktree_changes "${spec#workspaces/}" blocked "commit failed"
			done
		fi
		return 1
	fi
	MEMORY_LAST_COMMIT_BASE="$previous"
	if [[ -n "$previous" ]]; then memory_git_changes save saved "" "$previous" HEAD || true; fi
	return 0
}

memory_unsent_without_remote() {
	[[ -n "$MEMORY_LAST_COMMIT_BASE" ]] || return 0
	memory_git_changes push excluded "remote branch missing; commits kept locally" "$MEMORY_LAST_COMMIT_BASE" HEAD || true
}

memory_worktree_changes() {
	local area="$1" outcome="$2" reason="$3" repo="${4:-}" entry change file
	local -a records=() order=()
	local -A changes=()
	mapfile -d '' -t records < <(
		engramma_git status --porcelain=v1 -z --no-renames --untracked-files=all -- ":(top,literal)workspaces/$area/memory${repo:+/$repo}" 2>/dev/null
		printf '%s\0' "$?"
	)
	if [[ "${records[-1]:-1}" != 0 ]]; then
		memory_record save blocked "$area" "" "cannot read the changed files in the archive"
		return 0
	fi
	unset 'records[-1]'
	for entry in "${records[@]}"; do
		file="${entry:3}"
		[[ -n "$file" ]] || continue
		change="${entry:0:2}"
		if [[ -v 'changes[$file]' ]]; then
			changes[$file]=M
			continue
		fi
		case "$change" in
			'??' | *A*) changes[$file]=A ;;
			*D*) changes[$file]=D ;;
			*T*) changes[$file]=T ;;
			*) changes[$file]=M ;;
		esac
		order+=("$file")
	done
	for file in "${order[@]}"; do
		memory_archive_change save "$outcome" "$file" "${changes[$file]}" "$reason"
	done
}

preview_memory_transfers() {
	[[ "$(engramma_git rev-parse --show-toplevel 2>/dev/null)" == "$ENGRAMMA_DIR" ]] || return 0
	if has_engramma_remote; then
		memory_git_changes receive "to receive" "last known remote state; preview without network" 'HEAD...@{upstream}' || true
		memory_git_changes push "to push" "local commits compared with the last known remote state" '@{upstream}...HEAD' || true
	fi
	local area preview_status="to save" preview_reason="local preview"
	if [[ "$CLAUDE_MEMORY" == off ]]; then
		preview_status=excluded preview_reason="memory sync is off"
	fi
	for area in "$@"; do
		memory_worktree_changes "$area" "$preview_status" "$preview_reason" "$REQUESTED_REPO"
	done
}

memory_pending_send() {
	has_engramma_remote || return 0
	memory_git_changes push "push to retry" "$1" '@{upstream}...HEAD' || true
}

# Use the range Git actually reports, which may differ from the cached remote
# ref (especially for save, which deliberately does not fetch).
push_archive_with_memory_report() {
	local output status ref flag mapping result from to confirmed=false
	local courier=false own_display=false
	if $LIVE && [[ "$(config_value courier)" == true ]]; then
		courier=true
		[[ -n "$LIVE_PID" ]] || own_display=true
		start_activity
		# shellcheck disable=SC2153 # start_activity sets LIVE_DIR in lib/ui.sh.
		touch "$LIVE_DIR/courier"
	fi
	ref="$(engramma_git symbolic-ref -q HEAD)" || ref=""
	output="$(GIT_TERMINAL_PROMPT=0 GIT_SSH_COMMAND="ssh -o BatchMode=yes -o ConnectTimeout=10" engramma_git push --porcelain 2>/dev/null)"
	status=$?
	while IFS=$'\t' read -r flag mapping result; do
		[[ -n "$ref" && "${mapping%%:*}" == "$ref" && "$mapping" == *:* ]] || continue
		[[ "$flag" != '!' ]] || continue
		if [[ "$flag" == = ]]; then
			confirmed=true
			memory_git_changes push "already on the remote" "Git confirms the branch is up to date" '@{upstream}...HEAD' || true
			continue
		fi
		if [[ "$flag" == '*' ]]; then
			from="$(engramma_git hash-object -t tree /dev/null)" || from=""
			to=HEAD
		elif [[ "$result" =~ ^([[:xdigit:]]+)\.{2,3}([[:xdigit:]]+)([[:space:]]|$) ]]; then
			from="${BASH_REMATCH[1]}" to="${BASH_REMATCH[2]}"
		else
			from=""
		fi
		if [[ -n "$from" ]]; then
			confirmed=true
			memory_git_changes push pushed "" "$from" "$to" || true
		fi
	done <<<"$output"
	if $courier; then
		rm -f -- "$LIVE_DIR/courier"
		if ((status == 0)) && $confirmed; then
			put "  ${GREEN}(^v^)  Archive branch confirmed by remote.${RESET}"
		else
			put "  ${YELLOW}(.v.)[=]  Delivery unconfirmed. Keep the local copy.${RESET}"
		fi
		$own_display && stop_activity
	fi
	if ((status)); then
		log_line "   Git · archive push failed (exit $status)"
		if ! $confirmed; then memory_pending_send "push failed; commits kept locally"; fi
	elif ! $confirmed; then
		memory_record push blocked archive "" "push succeeded; branch or range cannot be verified from the Git result"
		if $REQUIRE_PUSH; then
			say_fail "Git did not confirm the push of the current archive branch."
			return 1
		fi
	fi
	return "$status"
}
