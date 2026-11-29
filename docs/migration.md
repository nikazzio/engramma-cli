# Migrate an older installation

Install the updated program separately from your private Git archive. The archive and project checkouts can stay in place. Rehearse the switch on sample data before changing a workstation.

## Before the switch

1. Record the archive and old installation paths, the five command and completion links, project branches, local changes, stashes, worktrees, linked memories, agent preferences, and active integrations.
2. Copy the entire archive to a private location, including Git metadata and ignored or untracked files. Back up the workstation settings and any project work you need to recover. Open the copies to verify them.
3. Suspend the session-start hook. From the new checkout, run `bin/sync.sh --data-dir /path/to/archive setup -n` and `bin/sync.sh --data-dir /path/to/archive sync demo -n`. Replace `demo` with a pilot workspace. Resolve path, memory, and remote conflicts before proceeding.
4. Compare the existing settings and integrations with the new setup. Keep a copy of the previous configuration and decide which settings to carry forward.

## Switch the command links

Set `program` to the absolute path of the new installation. Set `link_log` to a new path in a private directory. Run this block in Bash. The initial recording expects five existing links. Keep the same log across an interruption.

<!-- links-procedure-start -->
```bash
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
destinations=(
  "$HOME/.local/bin/eng"
  "$HOME/.local/bin/engramma"
  "$data_dir/bash-completion/completions/eng"
  "$data_dir/bash-completion/completions/engramma"
  "$data_dir/zsh/site-functions/_eng"
)
new_targets=(
  "$program/bin/sync.sh"
  "$program/bin/sync.sh"
  "$program/completions/eng.bash"
  "$program/completions/eng.bash"
  "$program/completions/_eng"
)

record_links() (
  umask 077
  local i
  for i in "${!destinations[@]}"; do
    [[ -L "${destinations[i]}" && -f "${new_targets[i]}" ]] || return 1
  done
  mkdir -- "$link_log" || return 1
  for i in "${!destinations[@]}"; do
    readlink -- "${destinations[i]}" >"$link_log/$i" || return 1
  done
  touch -- "$link_log/complete"
)

switch_links() (
  local direction="$1" i old current target staging=""
  [[ "$direction" == new || "$direction" == old ]] || return 1
  [[ -f "$link_log/complete" ]] || return 1
  trap 'if [[ -n "$staging" ]]; then rm -f -- "$staging/link"; rmdir -- "$staging"; fi' EXIT
  for i in "${!destinations[@]}"; do
    old="$(cat -- "$link_log/$i")" || return 1
    current="$(readlink -- "${destinations[i]}")" || return 1
    if [[ "$current" != "$old" && "$current" != "${new_targets[i]}" ]]; then
      printf 'Link changed: %s\n' "${destinations[i]}" >&2
      return 1
    fi
    target="$old"
    [[ "$direction" != new ]] || target="${new_targets[i]}"
    [[ "$current" != "$target" ]] || continue
    staging="$(mktemp -d -- "${destinations[i]}.engramma-XXXXXXXX")" || return 1
    ln -sT -- "$target" "$staging/link" &&
      mv -T -- "$staging/link" "${destinations[i]}" &&
      rmdir -- "$staging" || return 1
    staging=""
  done
)
```
<!-- links-procedure-end -->

Run `record_links` once. When it succeeds, run `switch_links new` and verify all five targets with `readlink`. If interrupted, repeat `switch_links new` with the same log. A link edited by another process stops the switch.

Run `setup /path/to/archive` through the new CLI and confirm the agent choices. Compare `eng --version` and `eng --print-data-dir` with the expected version and archive. Run `eng check demo` and `eng sync demo -n`. Review what can be pushed, then sync the pilot without `--prune`. Compare the checkout, stash, and memory with the original inventory. Before re-enabling the session hook, verify which executable it calls.

## Roll back

Suspend the hook again. Copy and verify notes, memories, and settings written since the switch. Run `switch_links old` with the same log. Restore the previous workstation preferences and retain the newer changes separately. Verify both commands, the completions, and the hook before re-enabling it. Keep the existing archive and checkouts in place throughout the rollback.
