# shellcheck shell=bash
# Completion of eng and engramma for bash: commands, workspaces, options.
# Linked by eng into ~/.local/share/bash-completion/completions, which
# bash-completion loads by itself.

_eng() {
	local current="${COMP_WORDS[COMP_CWORD]}" previous="${COMP_WORDS[COMP_CWORD - 1]}"
	local command dir workspaces words offset=1
	COMPREPLY=()
	local archive_args=()
	command="$(command -v "${COMP_WORDS[0]}")" || return 0
	if [[ "${COMP_WORDS[1]:-}" == --data-dir && $COMP_CWORD -gt 2 ]]; then
		archive_args=(--data-dir "${COMP_WORDS[2]}")
		offset=3
	fi
	dir="$("$command" "${archive_args[@]}" --print-data-dir 2>/dev/null)" || dir=""
	workspaces=""
	if [[ -n "$dir" ]]; then
		workspaces="$(cd "$dir/workspaces" 2>/dev/null && for entry in */; do [[ -d "$entry" ]] && printf '%s ' "${entry%/}"; done)"
	fi
	case "$previous" in
		--repo)
			local workspace="${COMP_WORDS[offset + 1]}"
			if [[ -n "$dir" && "$workspace" =~ ^[a-z0-9][a-z0-9._-]*$ && -f "$dir/workspaces/$workspace/repos.txt" ]]; then
				mapfile -t COMPREPLY < <(compgen -W "$(awk 'NF && $1 !~ /^#/ { print $1 }' "$dir/workspaces/$workspace/repos.txt")" -- "$current")
			fi
			return 0
			;;
		--path | --data-dir)
			mapfile -t COMPREPLY < <(compgen -d -- "$current")
			return 0
			;;
		--agents)
			local prefix="" agent
			[[ "$current" != *,* ]] || prefix="${current%,*},"
			local choices=(claude codex copilot)
			[[ -n "$prefix" ]] || choices+=(none)
			for agent in "${choices[@]}"; do
				[[ ",$prefix" == *",$agent,"* ]] && continue
				[[ "$prefix$agent" == "$current"* ]] && COMPREPLY+=("$prefix$agent")
			done
			return 0
			;;
		--claude-memory)
			mapfile -t COMPREPLY < <(compgen -W 'on off' -- "$current")
			return 0
			;;
		--session-start)
			mapfile -t COMPREPLY < <(compgen -W 'manual off check update' -- "$current")
			return 0
			;;
		--integrations)
			mapfile -t COMPREPLY < <(compgen -W "all none $(awk 'NF && $1 !~ /^#/ { print $1 }' "$dir/global/integrations.txt" 2>/dev/null)" -- "$current")
			return 0
			;;
		-j | --jobs) return 0 ;;
		--color)
			mapfile -t COMPREPLY < <(compgen -W 'auto always never' -- "$current")
			return 0
			;;
		--workspace)
			mapfile -t COMPREPLY < <(compgen -W "$workspaces" -- "$current")
			return 0
			;;
		--scope)
			mapfile -t COMPREPLY < <(compgen -W 'all instructions notes memory' -- "$current")
			return 0
			;;
		--run)
			mapfile -t COMPREPLY < <(compgen -W "$("$command" log browse --ids 2>/dev/null | cut -f1)" -- "$current")
			return 0
			;;
		--limit) return 0 ;;
	esac
	if [[ "$current" == -* ]]; then
		words="--version --plain --color --non-interactive -h --help"
		if ((COMP_CWORD == offset)); then
			words+=" -v --verbose --local --browse --json"
			((offset == 1)) && words+=" --data-dir"
		else
			case "${COMP_WORDS[offset]}" in
				save)
					words+=" -n --dry-run --json --no-push --require-push --push-only"
					[[ "${COMP_WORDS[offset + 1]}" == --push-only ]] && words+=" --run"
					;;
				log)
					if [[ "${COMP_WORDS[offset + 1]}" == browse ]]; then
						words+=" --ids"
					else
						words+=" -v --verbose"
					fi
					;;
				sync) words+=" -v --verbose -n --dry-run -y --yes --local --browse --json --select --path --repo -j --jobs --prune" ;;
				setup) words+=" -v --verbose -y --yes -n --dry-run --agents --claude-memory --session-start --integrations" ;;
				detach)
					words+=" -v --verbose -y --yes -n --dry-run"
					[[ "${COMP_WORDS[offset + 1]}" == all ]] && words+=" --uninstall"
					;;
				init) words+=" -n --dry-run" ;;
				check) words+=" -v --verbose --local --browse --select --repo --json" ;;
				global) words+=" -v --verbose --local --browse --json" ;;
				list) words+=" --json" ;;
				diff) words+=" --patch --json" ;;
				receive | repair) words+=" -n --dry-run --json" ;;
				tools | update) words+=" -n --dry-run" ;;
				conflicts) words+=" --keep" ;;
				search) words+=" --workspace --scope --limit --json" ;;
				status) words+=" --json --browse --short -v --verbose" ;;
				config) words+=" --all" ;;
			esac
		fi
	elif ((COMP_CWORD == offset)); then
		words="app check sync setup init detach list tools integrations agents save note changes search diff receive repair conflicts update new add log config status help global $workspaces"
	elif [[ "${COMP_WORDS[offset]}" == app ]]; then
		((COMP_CWORD == offset + 1)) && words="sync check log settings context search note help"
	elif [[ "${COMP_WORDS[offset]}" == log ]]; then
		((COMP_CWORD == offset + 1)) && words="browse $("$command" log browse --ids 2>/dev/null | cut -f1)"
	elif [[ "${COMP_WORDS[offset]}" == detach ]]; then
		words="all global $workspaces"
	elif [[ "${COMP_WORDS[offset]}" == tools ]]; then
		words="global $workspaces"
		((COMP_CWORD == offset + 1)) && words="install $words"
	elif [[ "${COMP_WORDS[offset]}" =~ ^(save|sync|check|diff|conflicts)$ ]]; then
		words="global $workspaces"
	elif [[ "${COMP_WORDS[offset]}" =~ ^(init|setup)$ ]]; then
		mapfile -t COMPREPLY < <(compgen -d -- "$current")
		return 0
	elif [[ "${COMP_WORDS[offset]}" == config ]]; then
		case "$((COMP_CWORD - offset)):${COMP_WORDS[offset + 1]}" in
			1:*) words="path get set unset edit --all" ;;
			2:get | 2:set | 2:unset) words="$("$command" --config-candidates 2>/dev/null)" ;;
			3:set) words="$("$command" --config-candidates "${COMP_WORDS[offset + 2]}" 2>/dev/null)" ;;
			*) return 0 ;;
		esac
	elif [[ "${COMP_WORDS[offset]}" =~ ^(new|log|status|integrations|agents|help)$ ]] || { [[ "${COMP_WORDS[offset]}" == add ]] && ((COMP_CWORD > offset + 1)); }; then
		return 0
	else
		words="$workspaces"
	fi
	mapfile -t COMPREPLY < <(compgen -W "$words" -- "$current")
}

complete -F _eng eng engramma
