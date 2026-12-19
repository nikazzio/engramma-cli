# shellcheck shell=bash
# shellcheck disable=SC2153 # FILE, REF, CMD and the other colors come from lib/theme.sh

FETCH_TIMEOUT_SECONDS=120
CLONE_TIMEOUT_SECONDS=600
# A repo whose clone, fetch and alignment take longer is named in the summary.
SLOW_REPO_SECONDS="${ENGRAMMA_SLOW_REPO_SECONDS:-30}"

# Runs git without ever asking for a password (a prompt hidden behind the live
# zone would wait forever). Keep stderr out of the logged repository summary.
quiet_git() {
	local label="$1" errors status
	shift
	activity "$BLOCK_TITLE › ${REPO_NAME:-$BLOCK_TITLE} › $label"
	local wait_file=""
	if [[ -n "$LIVE_DIR" ]]; then
		wait_file="$LIVE_DIR/remote-$BASHPID"
		printf '%s\t%s\n' "$EPOCHSECONDS" "$BLOCK_TITLE/${REPO_NAME:-$BLOCK_TITLE}" >"$wait_file.tmp" &&
			mv -- "$wait_file.tmp" "$wait_file"
	fi
	errors="$(mktemp)"
	GIT_SSH_COMMAND="${GIT_SSH_COMMAND:-ssh -o BatchMode=yes -o ConnectTimeout=15}" GIT_TERMINAL_PROMPT=0 \
		"$@" 2>"$errors" </dev/null
	status=$?
	[[ -z "$wait_file" ]] || rm -f -- "$wait_file"
	((status == 124)) && echo "timeout: stopped after the maximum time" >>"$errors"
	if ((status)); then
		log_line "     $label failed (exit $status)"
		grep -v '^[[:space:]]*$' "$errors" | tail -n 3 >"$JOB_ID.errors"
	fi
	rm -f "$errors"
	return "$status"
}

default_branch_of() {
	if [[ -n "${2:-}" ]]; then
		echo "$2"
	elif git -C "$1" rev-parse --verify --quiet refs/remotes/origin/develop >/dev/null; then
		echo develop
	else
		echo main
	fi
}

is_upstream_gone() {
	local track
	track="$(git -C "$1" for-each-ref --format='%(upstream:track)' "refs/heads/$2")"
	[[ "$track" == "[gone]" ]]
}

is_merged_into() {
	git -C "$1" merge-base --is-ancestor "refs/heads/$2" "refs/remotes/origin/$3"
}

is_branch_finished() {
	is_upstream_gone "$1" "$2" || is_merged_into "$1" "$2" "$3"
}

# The main branches of a repo are never finished work: the workspace default
# branch (declared in repos.txt or chosen by sync), main, master, develop and the
# default branch of the remote (origin/HEAD).
is_main_branch() {
	local branch="$2" default_branch="$3" remote_head
	[[ "$branch" == "$default_branch" || "$branch" == main || "$branch" == master || "$branch" == develop ]] && return 0
	remote_head="$(git -C "$1" symbolic-ref -q --short refs/remotes/origin/HEAD 2>/dev/null)" || return 1
	[[ "$branch" == "${remote_head#origin/}" ]]
}

# Why a finished branch is finished, for the messages.
finished_reason() {
	if is_merged_into "$1" "$2" "$3"; then
		echo "merged into $3"
	else
		echo "removed from the remote"
	fi
}

stale_branches_of() {
	local repo="$1" default_branch="$2" branch
	while read -r branch; do
		is_main_branch "$repo" "$branch" "$default_branch" && continue
		is_branch_finished "$repo" "$branch" "$default_branch" && echo "$branch"
	done < <(git -C "$repo" for-each-ref --format='%(refname:lstrip=2)' refs/heads/)
}

# A branch whose commits are all on the remote: merged into the main branch, or
# contained in a branch of origin. A branch removed on origin after a squash
# merge can still hold commits never pushed.
is_branch_pushed() {
	[[ -n "$(git -C "$1" for-each-ref --count=1 --contains "refs/heads/$2" refs/remotes/origin/)" ]]
}

# Lists the branches already merged or removed on origin, with the date and the
# subject of their last commit, and leaves them in JOB_STALE ("<branch> pushed"
# or "<branch> local" per line): deleting them is asked once at the end of the
# workspace (prune_stale_branches).
list_stale_branches() {
	local repo="$1" default_branch="$2" branch stale where note
	stale="$(stale_branches_of "$repo" "$default_branch")"
	[[ -n "$stale" ]] || return 0
	info "local branches merged into $default_branch or removed from the remote:"
	while read -r branch; do
		where=pushed note=" ${DIM}· $(finished_reason "$repo" "$branch" "$default_branch")${RESET}"
		if ! is_branch_pushed "$repo" "$branch"; then
			where=local note+=" ${YELLOW}· commits not on the remote${RESET}"
		fi
		JOB_STALE+="$branch $where"$'\n'
		say "    ${MAGENTA}•${RESET} ${REF}$branch${RESET} ${DIM}$(git -C "$repo" log -1 --format='%ad %s' --date=short "refs/heads/$branch")${RESET}$note"
	done <<<"$stale"
}

# Counts a problem whose only trace is the outcome of the repo.
repo_problem() {
	PROBLEM_COUNT=$((PROBLEM_COUNT + 1))
	BLOCK_ISSUES=$((BLOCK_ISSUES + 1))
	repo_status "$@"
	note problem "$2"
}

# A lock left by a git that stopped halfway (editors that run git in the
# background leave it): until it goes, every commit and checkout fails. Older than
# a minute and with no git running, nobody is using it.
check_git_lock() {
	local repo="$1" lock="$1/.git/index.lock"
	[[ -f "$lock" ]] || return 0
	if [[ -z "$(find "$lock" -mmin +1 2>/dev/null)" ]] || git_running_in "$repo"; then
		info "git is working right now ${DIM}($(path "$lock"))${RESET}"
		return 0
	fi
	case "$MODE" in
		dry) would "git lock left by an interrupted operation: would remove $(path "$lock")" ;;
		check)
			problem "git lock left by an interrupted operation: commit and checkout fail ${DIM}(eng sync removes it)${RESET}"
			fix_with 46 "${CMD}rm $(tilde "$lock")${RESET}"
			;;
		*)
			rm -f "$lock"
			ok "git lock left by an interrupted operation: removed ${DIM}($(path "$lock"))${RESET}"
			;;
	esac
}

# A git whose working folder is the repo (git -C moves there): read from /proc,
# so on systems without it only the age of the lock counts.
git_running_in() {
	local pid
	for pid in $(pgrep -x git 2>/dev/null); do
		[[ "$(readlink "/proc/$pid/cwd" 2>/dev/null)" == "$1"* ]] && return 0
	done
	return 1
}

short_head() {
	git -C "$1" rev-parse --short=7 HEAD 2>/dev/null
}

clone_repo() {
	local repo="$1" url="$2" branch="$3"

	if [[ "$MODE" == dry ]]; then
		repo_status dry "git clone ${url}"
		return
	fi

	if ! ssh_url_authenticated "$url"; then
		repo_problem err "clone skipped: SSH to $(ssh_host_of_url "$url") not authenticated"
		return
	fi

	if ! quiet_git "git clone" timeout "$CLONE_TIMEOUT_SECONDS" git clone --quiet "$url" "$repo"; then
		repo_problem err "git clone failed ${DIM}($url)${RESET}"
		rmdir "$repo" 2>/dev/null
		return
	fi

	local default_branch
	default_branch="$(default_branch_of "$repo" "$branch")"
	if ! git -C "$repo" checkout --quiet "$default_branch" 2>/dev/null; then
		repo_problem warn "cloned, but git checkout $default_branch failed"
		return
	fi
	repo_status ok "cloned · $default_branch @ $(short_head "$repo")"
}

# Read-only: where the repo stands, and the work that exists only here.
check_repo() {
	local repo="$1" current_branch unsaved item
	check_git_lock "$repo"
	current_branch="$(git -C "$repo" branch --show-current)"
	unsaved="$(repo_unsaved_work "$repo")"
	if [[ -z "$unsaved" ]]; then
		repo_status fine "${current_branch:-detached HEAD}"
		return
	fi
	while IFS= read -r item; do
		local_work "$item"
	done <<<"$unsaved"
	repo_status warn "${current_branch:-detached HEAD} · work only on this computer"
}

# A repo already cloned: fetch, then, once its personal files are linked, back
# on the main branch with a fast-forward.
update_repo() {
	local repo="$1" branch="$2"
	check_git_lock "$repo"

	if [[ "$MODE" == dry ]]; then
		would "git fetch origin to check for updates"
		align_repo "$repo" "$branch"
		return
	fi

	if ! ssh_url_authenticated "$(git -C "$repo" remote get-url origin 2>/dev/null)"; then
		repo_problem err "fetch skipped: SSH to origin not authenticated"
		return
	fi

	if ! quiet_git "git fetch" timeout "$FETCH_TIMEOUT_SECONDS" git -C "$repo" fetch --prune --quiet origin; then
		repo_problem err "git fetch failed: leaving it untouched"
		return
	fi

	# The network part is over: the slot goes to the next job while this one
	# waits, and the wait does not count in the time of the repo.
	touch "$JOB_ID.fetched"
	local waiting=$SECONDS
	wait_for_file "$JOB_ID.linked"
	JOB_WAITED=$((SECONDS - waiting))
	align_repo "$repo" "$branch"
}

align_repo() {
	local repo="$1" branch="$2"

	if [[ -n "$(git -C "$repo" status --porcelain 2>/dev/null)" ]]; then
		repo_status skip "files with uncommitted changes: update skipped"
		note local "files with uncommitted changes: update skipped"
		return
	fi

	local default_branch current_branch before
	if ! current_branch="$(git -C "$repo" symbolic-ref -q HEAD)"; then
		repo_status skip "detached HEAD @ $(short_head "$repo"): checkout left on the current commit"
		return
	fi
	current_branch="${current_branch#refs/heads/}"
	default_branch="$(default_branch_of "$repo" "$branch")"
	before="$(short_head "$repo")"

	if [[ "$current_branch" != "$default_branch" ]] &&
		! is_branch_finished "$repo" "$current_branch" "$default_branch"; then
		repo_status skip "branch ${REF}$current_branch${RESET} still in progress: update skipped"
		note local "branch ${REF}$current_branch${RESET} still in progress: update skipped"
		return
	fi

	if [[ "$MODE" == dry ]]; then
		list_stale_branches "$repo" "$default_branch"
		repo_status dry "checkout $default_branch + merge --ff-only origin/$default_branch"
		return
	fi

	activity "$BLOCK_TITLE › $REPO_NAME › git merge --ff-only"
	local reason=""
	if [[ -n "$current_branch" && "$current_branch" != "$default_branch" ]]; then
		reason=" ${DIM}· $current_branch $(finished_reason "$repo" "$current_branch" "$default_branch")${RESET}"
	fi
	if [[ "$current_branch" != "$default_branch" ]] &&
		! git -C "$repo" checkout --quiet "$default_branch" 2>/dev/null; then
		repo_problem err "git checkout $default_branch failed"
		return
	fi

	if ! git -C "$repo" merge --ff-only --quiet "refs/remotes/origin/$default_branch" 2>/dev/null; then
		repo_problem warn "local and remote $default_branch have different commits: cannot update automatically"
		return
	fi

	list_stale_branches "$repo" "$default_branch"
	if [[ "$current_branch $before" == "$default_branch $(short_head "$repo")" ]]; then
		repo_status fine "$default_branch, already up to date"
	elif [[ "$current_branch" == "$default_branch" ]]; then
		repo_status ok "$default_branch ${DIM}$before $ICON_ARROW $(short_head "$repo")${RESET}"
	else
		repo_status ok "${current_branch:-detached HEAD} $ICON_ARROW $default_branch @ $(short_head "$repo")$reason"
	fi
}

# Waits for a file written by the main process, as long as it is running.
wait_for_file() {
	until [[ -e "$1" ]]; do
		kill -0 "$$" 2>/dev/null || exit 1
		sleep 0.05
	done
}

link_repo_personal_files() {
	if agent_enabled claude; then ensure_repo_note "$1" "$2"; fi
	if agent_enabled copilot || { $EXPLICIT_AGENTS && agent_enabled codex; }; then
		link_shared_repo_context "$1" "$2"
	fi
	ensure_repo_files "$1" "$2"
	ensure_repo_excludes "$1" "$2"
	ensure_worktree_include "$1" "$2"
	check_codex_repo_instructions "$1" "$2"
	check_repo_env_vars "$1" "$2"
}

# The folders of the workspace that hold its notes: a repo cannot be cloned there.
RESERVED_REPO_FOLDERS=(.claude docs AGENTS.md mise.toml)

is_reserved_repo_folder() {
	local reserved
	for reserved in "${RESERVED_REPO_FOLDERS[@]}"; do
		[[ "$1" == "$reserved" ]] && return 0
	done
	return 1
}

# A folder name that says what the repo is: <owner>-<repo> from its URL, or just
# <repo> when it already starts with the owner (example/example-api).
suggested_repo_folder() {
	local path="${1%.git}" repo owner
	path="${path##*:}"
	path="${path#//*/}"
	repo="${path##*/}"
	owner="${path%/*}"
	owner="${owner##*/}"
	if [[ -z "$owner" || "$owner" == "$repo" || "$repo" == "$owner"* ]]; then
		echo "$repo"
	else
		echo "$owner-$repo"
	fi
}

reserved_repo_folder_problem() {
	local name="$1" url="$2"
	repo_begin "$name"
	repo_problem err "directory reserved for the workspace notes, repo untouched ${DIM}($url)${RESET}"
	fix_with 44 "in $(path "$WORKSPACE_NOTES_DIR/repos.txt") rename the repo directory: ${CMD}$(suggested_repo_folder "$url") $url${RESET}"
}

# ── repos in background jobs ──────────────────────────────────────────────────

# Clone, fetch and alignment run in background jobs, at most REPO_JOBS at a time,
# for the repos of every workspace and from the start of the run, while the
# workstation is checked. A job keeps the lines and the outcome of its repo in a
# file; the block of the workspace reads them in the order of repos.txt, so the
# output does not depend on which job ends first. Questions cannot come from a
# job. Links and the other local checks stay in the main process: the job of a
# repo already cloned waits for them before aligning it, otherwise the files
# linked into the repo would look like uncommitted changes.
REPO_JOBS=3
REPO_JOBS_DIR=""
REPO_JOBS_PID=""
REPO_JOBS_TOTAL=0
declare -A REPO_JOB_KIND=()
STALE_BRANCHES=() UNPUSHED_BRANCHES=()

repo_job_id() {
	echo "$REPO_JOBS_DIR/${#1}-$1-$2"
}

start_repo_jobs() {
	local specs=() workspace name url branch
	for workspace in "$@"; do
		load_workspace "$workspace"
		while read -r name url branch; do
			is_reserved_repo_folder "$name" && continue
			[[ -z "${REPO_JOB_KIND[$workspace/$name]:-}" ]] || continue
			if [[ -e "$WORKSPACE_DIR/$name/.git" ]]; then
				REPO_JOB_KIND["$workspace/$name"]=update
			else
				REPO_JOB_KIND["$workspace/$name"]=clone
			fi
			specs+=("$workspace"$'\x1f'"$name"$'\x1f'"$url"$'\x1f'"$branch"$'\x1f'"$WORKSPACE_DIR"$'\x1f'"${REPO_JOB_KIND[$workspace/$name]}")
		done < <(selected_repo_entries)
	done
	((${#specs[@]})) || return 0
	REPO_JOBS_DIR="$(mktemp -d)"
	REPO_JOBS_TOTAL=${#specs[@]}
	live_progress "$REPO_JOBS_DIR" "${#specs[@]}" repo
	run_repo_jobs "${specs[@]}" &
	REPO_JOBS_PID=$!
}

# At most REPO_JOBS jobs clone or fetch at the same time; a job that has fetched
# and waits for the links of its repo leaves its slot (the alignment is local).
run_repo_jobs() {
	local spec fields launched=() id busy
	for spec in "$@"; do
		IFS=$'\x1f' read -r -a fields <<<"$spec"
		while :; do
			busy=0
			for id in "${launched[@]}"; do
				[[ -e "$id.fetched" || -e "$id.done" ]] || busy=$((busy + 1))
			done
			((busy < REPO_JOBS)) && break
			sleep 0.05
		done
		repo_job "${fields[@]}" &
		launched+=("$(repo_job_id "${fields[0]}" "${fields[1]}")")
	done
	wait
}

repo_job() {
	local workspace="$1" name="$2" url="$3" branch="$4" dir="$5" kind="$6" started=$SECONDS
	JOB_WAITED=0
	JOB_ID="$(repo_job_id "$workspace" "$name")"
	JOB_STALE=""
	echo "$BASHPID" >"$JOB_ID.pid"
	exec {LOG_FD}>"$JOB_ID.log"
	# shellcheck disable=SC2034 # the state of lib/ui.sh, as for a block of its own
	BLOCK_OPEN=true BLOCK_FLUSHED=false BLOCK_TITLE="$workspace" GROUP_TITLE="" BLOCK_LEVEL=0
	PROBLEM_COUNT=0 BLOCK_ISSUES=0 BLOCK_WARNINGS=0 BLOCK_FINE=0
	REPO_NAME="$name" REPO_STATUS=fine REPO_MESSAGE="" REPO_LINES=() REPO_LEVEL=0
	NOTES=() LAST_NOTE=-1
	if [[ "$kind" == clone ]]; then
		clone_repo "$dir/$name" "$url" "$branch"
	else
		update_repo "$dir/$name" "$branch"
	fi
	{
		printf '%s\0' "$REPO_STATUS" "$REPO_MESSAGE" "$REPO_LEVEL" "$((SECONDS - started - JOB_WAITED))" \
			"$PROBLEM_COUNT" "$BLOCK_ISSUES" "$BLOCK_WARNINGS" "$BLOCK_FINE" "$JOB_STALE" "${#REPO_LINES[@]}"
		if ((${#REPO_LINES[@]})); then printf '%s\0' "${REPO_LINES[@]}"; fi
		if ((${#NOTES[@]})); then printf '%s\0' "${NOTES[@]}"; fi
	} >"$JOB_ID.result" && touch "$JOB_ID.done"
}

# Ctrl+C does not reach the jobs (a command started with & in a script ignores
# it): on exit the jobs still running are stopped, with the git they started.
stop_repo_jobs() {
	[[ -n "$REPO_JOBS_DIR" ]] || return 0
	local pid_file running=false
	for pid_file in "$REPO_JOBS_DIR"/*.pid; do
		[[ -e "$pid_file" && ! -e "${pid_file%.pid}.done" ]] || continue
		running=true
		pkill -TERM -P "$(<"$pid_file")" 2>/dev/null
		kill "$(<"$pid_file")" 2>/dev/null
	done
	# The dispatcher is stopped only while it still has jobs to start.
	$running || [[ "$(find "$REPO_JOBS_DIR" -name '*.done' | wc -l)" -lt "$REPO_JOBS_TOTAL" ]] &&
		kill "$REPO_JOBS_PID" 2>/dev/null
	rm -rf "$REPO_JOBS_DIR"
	REPO_JOBS_PID="" REPO_JOBS_DIR=""
}

# Adds the outcome of the job to the repo open in the block.
collect_repo_job() {
	local name="$1" id branch where
	id="$(repo_job_id "$WORKSPACE_NAME" "$name")"
	activity "$BLOCK_TITLE › $name"
	until [[ -e "$id.done" ]]; do
		kill -0 "$REPO_JOBS_PID" 2>/dev/null || [[ -e "$id.done" ]] || break
		sleep 0.05
	done
	[[ -f "$id.log" && -n "$LOG_FD" ]] && cat "$id.log" >&"$LOG_FD"
	if [[ -f "$id.errors" ]]; then
		local diagnostic
		while IFS= read -r diagnostic; do
			screen_line "  ${DIM}$name │ $diagnostic${RESET}"
		done <"$id.errors"
	fi
	if [[ ! -f "$id.result" ]]; then
		repo_problem err "job stopped before the end"
		FAILED_REPOS+=("$WORKSPACE_NAME/$name")
		return
	fi

	local result=() line_count counts
	mapfile -d '' -t result <"$id.result"
	line_count="${result[9]:-}"
	counts="${result[*]:2:6} $line_count"
	if [[ ! -e "$id.done" || ! "${result[2]:-}" =~ ^[0-5]$ || ! "$counts" =~ ^(0|[1-9][0-9]*)(\ (0|[1-9][0-9]*)){6}$ ]] ||
		((${#result[@]} < 10 + line_count)); then
		repo_problem err "incomplete result"
		FAILED_REPOS+=("$WORKSPACE_NAME/$name")
		return
	fi
	local job_status="${result[0]}" job_level="${result[2]}" job_seconds="${result[3]}"
	REPO_STATUS="$job_status" REPO_MESSAGE="${result[1]}"
	REPO_LINES+=("${result[@]:10:line_count}")
	if ((${#result[@]} > 10 + line_count)); then
		NOTES+=("${result[@]:10+line_count}")
		# shellcheck disable=SC2034 # read by fix_with in lib/ui.sh
		LAST_NOTE=$(("${#NOTES[@]}" - 1))
	fi
	raise_level "$job_level"
	PROBLEM_COUNT=$((PROBLEM_COUNT + result[4]))
	BLOCK_ISSUES=$((BLOCK_ISSUES + result[5]))
	BLOCK_WARNINGS=$((BLOCK_WARNINGS + result[6]))
	BLOCK_FINE=$((BLOCK_FINE + result[7]))

	local elapsed
	elapsed_label elapsed "$job_seconds"
	((job_seconds > SLOW_REPO_SECONDS)) && SLOW_REPOS+=("$WORKSPACE_NAME/$name $elapsed")
	[[ "$job_status" == err ]] && FAILED_REPOS+=("$WORKSPACE_NAME/$name")
	while read -r branch where; do
		[[ -n "$branch" ]] || continue
		STALE_BRANCHES+=("$name $branch")
		[[ "$where" == local ]] && UNPUSHED_BRANCHES+=("$name $branch")
	done <<<"${result[8]}"
}

# The repos of the workspace with their jobs: first the links of the repos already
# cloned, one after the other, then the outcomes in the order of repos.txt.
process_repos() {
	if [[ "$MODE" == check ]]; then
		check_repos
		return
	fi
	local name url branch kind
	local -A parked_lines=() parked_levels=()
	STALE_BRANCHES=() UNPUSHED_BRANCHES=()
	while read -r name url branch <&3; do
		[[ "${REPO_JOB_KIND[$WORKSPACE_NAME/$name]:-}" == update ]] || continue
		repo_begin "$name"
		link_repo_personal_files "$WORKSPACE_DIR/$name" "$name"
		((${#REPO_LINES[@]})) && parked_lines[$name]="$(printf '%s\x1e' "${REPO_LINES[@]}")"
		parked_levels[$name]=$REPO_LEVEL
		REPO_NAME=""
		touch "$(repo_job_id "$WORKSPACE_NAME" "$name").linked"
	done 3< <(selected_repo_entries)

	while read -r name url branch <&3; do
		if is_reserved_repo_folder "$name"; then
			reserved_repo_folder_problem "$name" "$url"
			continue
		fi
		kind="${REPO_JOB_KIND[$WORKSPACE_NAME/$name]:-}"
		repo_begin "$name"
		if [[ -n "${parked_lines[$name]:-}" ]]; then
			mapfile -t -d $'\x1e' REPO_LINES <<<"${parked_lines[$name]}"
			unset 'REPO_LINES[-1]'
		fi
		REPO_LEVEL="${parked_levels[$name]:-0}"
		collect_repo_job "$name"
		if [[ "$kind" == clone && -e "$WORKSPACE_DIR/$name/.git" ]]; then
			link_repo_personal_files "$WORKSPACE_DIR/$name" "$name"
		fi
	done 3< <(selected_repo_entries)
	repo_end
	prune_stale_branches
}

# Read-only, without jobs: what eng would clone, and the work not saved or not sent.
check_repos() {
	local name url branch repo
	while read -r name url branch <&3; do
		if is_reserved_repo_folder "$name"; then
			reserved_repo_folder_problem "$name" "$url"
			continue
		fi
		repo="$WORKSPACE_DIR/$name"
		repo_begin "$name"
		if [[ ! -e "$repo/.git" ]]; then
			repo_problem err "not cloned ${DIM}· eng sync clones it${RESET}"
			continue
		fi
		link_repo_personal_files "$repo" "$name"
		check_repo "$repo"
	done 3< <(repo_entries)
	repo_end
}

# One question for the branches already merged of every repo of the workspace:
# all, none, or repo by repo. A branch whose commits are not on the remote (never
# pushed, or merged with a squash: engramma cannot tell) is left out of the
# question and only listed. --prune skips the question for the safe candidates.
prune_stale_branches() {
	((${#STALE_BRANCHES[@]})) && [[ "$MODE" == run ]] || return 0
	local entry name branch repos=() candidates=() chosen=() kept=""
	for entry in "${STALE_BRANCHES[@]}"; do
		if [[ " ${UNPUSHED_BRANCHES[*]/%/ |} " == *" $entry |"* ]]; then
			kept+="$entry"$'\n'
		else
			candidates+=("$entry")
			name="${entry%% *}"
			[[ " ${repos[*]} " == *" $name "* ]] || repos+=("$name")
		fi
	done
	close_repos
	section "branches merged or removed from the remote"
	report_unpushed_branches "$kept"
	((${#candidates[@]})) || return 0
	if $PRUNE; then
		chosen=("${candidates[@]}")
	elif ! $IS_INTERACTIVE || [[ "$(config_value prune)" == never ]]; then
		if ((${#candidates[@]} == 1)); then
			info "1 branch left: eng sync $WORKSPACE_NAME --prune deletes it"
		else
			info "${#candidates[@]} branches left: eng sync $WORKSPACE_NAME --prune deletes them"
		fi
		return 0
	else
		ask "Delete these local branches, their commits are on the remote: $(branches_by_repo "${candidates[@]}")? [y] yes · [n] no · [c] choose per repo"
		case "${ASK_ANSWER,,}" in
			y | yes) chosen=("${candidates[@]}") ;;
			c)
				for name in "${repos[@]}"; do
					local branches=()
					for entry in "${candidates[@]}"; do
						[[ "${entry%% *}" == "$name" ]] && branches+=("${entry#* }")
					done
				ask "$name: delete the local branches ${branches[*]}? [y/N]"
					[[ "${ASK_ANSWER,,}" == y || "${ASK_ANSWER,,}" == yes ]] || continue
					for branch in "${branches[@]}"; do
						chosen+=("$name $branch")
					done
				done
				;;
		esac
	fi
	if ((${#chosen[@]} == 0)); then
		info "local branches left"
		return 0
	fi
	for entry in "${chosen[@]}"; do
		name="${entry%% *}" branch="${entry#* }"
		if ! is_branch_pushed "$WORKSPACE_DIR/$name" "$branch"; then
			warn "$name: branch $branch left, its commits are not on the remote"
		elif git -C "$WORKSPACE_DIR/$name" branch -D "$branch" >/dev/null 2>&1; then
			ok "${TEXT}$name${RESET}: local branch ${REF}$branch${RESET} deleted"
		else
			warn "${TEXT}$name${RESET} git branch -D $branch failed ${DIM}(checked out in another worktree?)${RESET}"
		fi
	done
}

# "<repo> <branch>" entries as "alpha: one, two · beta: three", in their order.
branches_by_repo() {
	local entry name names=() text="" branches
	for entry in "$@"; do
		name="${entry%% *}"
		[[ " ${names[*]} " == *" $name "* ]] || names+=("$name")
	done
	for name in "${names[@]}"; do
		branches=""
		for entry in "$@"; do
			[[ "${entry%% *}" == "$name" ]] && branches+="${branches:+, }${entry#* }"
		done
		text+="${text:+ · }$name: $branches"
	done
	printf '%s' "$text"
}

# One line per branch whose commits are not on the remote, with the command that
# lists those commits.
report_unpushed_branches() {
	[[ -n "$1" ]] || return 0
	local name branch quoted
	while read -r name branch; do
		[[ -n "$name" ]] || continue
		printf -v quoted '%q' "$branch"
		info "${TEXT}$name${RESET} left ${REF}$branch${RESET}: commits not on the remote ${DIM}·${RESET} ${CMD}git -C $(shell_path "$WORKSPACE_DIR/$name") log --oneline $quoted --not --remotes=origin${RESET} ${DIM}lists the commits of $branch that are on no branch of origin${RESET}"
	done <<<"$1"
}
