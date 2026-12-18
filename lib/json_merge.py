"""Three-way merge of a JSON settings file between engramma and this computer.

engramma keeps the shared copy, the computer keeps the file the program reads
and rewrites (Claude Code replaces it at every change), and a base copy records
what the two had in common after the last merge. For every value:

- same on both sides: nothing to do;
- changed only on the computer: copied into engramma ("adopted");
- changed only in engramma: copied onto the computer ("applied");
- changed on both sides in different ways: a conflict, left as it is until
  chosen with --choose <path>=computer|engramma.

Objects are merged key by key; anything else (arrays included) is one value.
Without a base every key present on one side only is taken, as if added there.
A computer file emptied to {} is merged without a base: it never empties engramma.

permissions.additionalDirectories belongs to the computer: it holds paths of its
disk (the archive folder is one of them), so it is never merged. engramma keeps
its own value, the computer keeps its own.

With --exclude-hooks <text>, the Claude Code hooks whose command contains the
text belong to an integration that is off on this computer: they are left out
of the merge, kept as they are in engramma and never copied onto the computer.

The hook that runs "engramma session-start" (or "eng session-start") belongs to
each computer, which turns it on or off with the session_start setting: it is
left out of the merge, each side keeps its own and it never travels between
engramma and the computer.

Usage: json_merge.py <engramma> <computer> <base> <run|dry> [--choose path=side]...
       [--exclude-hooks text]...
Prints one tab-separated line per change: kind, path, detail. Kinds: applied,
adopted, conflict, invalid. In run mode it writes the files that changed.
"""

from contextlib import ExitStack
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import sys
import tempfile

MISSING = object()


def load(path):
    if not os.path.exists(path):
        return MISSING
    with open(path, encoding="utf-8") as handle:
        return json.load(handle)


def describe(value):
    if value is MISSING:
        return "missing"
    text = json.dumps(value, ensure_ascii=True)
    return text if len(text) <= 80 else text[:77] + "..."


def child(value, key):
    return value.get(key, MISSING) if isinstance(value, dict) else MISSING


def ordered_keys(first, second):
    keys = list(first) if isinstance(first, dict) else []
    return keys + [key for key in second if key not in keys] if isinstance(second, dict) else keys


class Merge:
    def __init__(self, choices, show_values=False):
        self.choices = choices
        self.show_values = show_values
        self.events = []

    def walk(self, engramma, computer, base, path):
        """Returns (engramma, computer, base) after the merge of one value."""
        if engramma == computer:
            return engramma, computer, engramma
        if isinstance(engramma, dict) and isinstance(computer, dict) and (base is MISSING or isinstance(base, dict)):
            results = {}
            for key in ordered_keys(computer, engramma):
                results[key] = self.walk(child(engramma, key), child(computer, key), child(base, key), path + [key])
            return tuple(self.collect(results, side, order) for side, order in ((0, engramma), (1, computer), (2, base)))
        name = ".".join(path)
        if engramma == base:
            self.events.append(("adopted", name, ""))
            return computer, computer, computer
        if computer == base:
            self.events.append(("applied", name, ""))
            return engramma, engramma, engramma
        choice = self.choices.get(name)
        if choice == "computer":
            self.events.append(("adopted", name, ""))
            return computer, computer, computer
        if choice == "engramma":
            self.events.append(("applied", name, ""))
            return engramma, engramma, engramma
        detail = f"engramma {describe(engramma)} | computer {describe(computer)}" if self.show_values else ""
        self.events.append(("conflict", name, detail))
        return engramma, computer, base

    @staticmethod
    def collect(results, side, order):
        merged = {}
        for key in ordered_keys(order, results):
            value = results[key][side]
            if value is not MISSING:
                merged[key] = value
        return merged


def stage(path, value, cleanup):
    directory = os.path.dirname(path) or "."
    os.makedirs(directory, exist_ok=True)
    handle, temporary = tempfile.mkstemp(dir=directory, prefix=".engramma-merge.")
    cleanup.callback(remove_temporary, temporary)
    with os.fdopen(handle, "wb") as output:
        if not isinstance(value, bytes):
            value = (json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
        output.write(value)
    if os.path.exists(path):
        os.chmod(temporary, os.stat(path).st_mode & 0o777)
    return temporary


def remove_temporary(path):
    try:
        os.unlink(path)
    except FileNotFoundError:
        pass


def publish(changes):
    published = []
    with ExitStack() as cleanup:
        try:
            prepared = [
                (label, path, stage(path, value, cleanup))
                for label, path, value in changes
            ]
            for label, path, temporary in prepared:
                os.replace(temporary, path)
                published.append(label)
        except (OSError, UnicodeError):
            detail = ", ".join(published)
            detail = f"already updated: {detail}" if detail else "original copies kept"
            print(f"failed\t\t{detail}")
            return False
    return True


# Settings that hold paths of this computer's disk: never merged, each side keeps its own.
LOCAL_SETTINGS = (("permissions", "additionalDirectories"),)


def without_local_settings(settings):
    """The settings without the values of LOCAL_SETTINGS; a parent left empty disappears."""
    if not isinstance(settings, dict):
        return settings
    result = dict(settings)
    for parent, key in LOCAL_SETTINGS:
        section = result.get(parent)
        if isinstance(section, dict) and key in section:
            section = {name: value for name, value in section.items() if name != key}
            if section:
                result[parent] = section
            else:
                del result[parent]
    return result


def with_local_settings(merged, original):
    """The merged settings with the LOCAL_SETTINGS values of the original side."""
    if not isinstance(merged, dict) or not isinstance(original, dict):
        return merged
    result = dict(merged)
    for parent, key in LOCAL_SETTINGS:
        section = original.get(parent)
        if isinstance(section, dict) and key in section:
            target = result.get(parent)
            target = dict(target) if isinstance(target, dict) else {}
            # The value goes back to its place among the keys of the original.
            ordered = {}
            for name in [*section, *target]:
                if name == key:
                    ordered[key] = section[key]
                elif name in target and name not in ordered:
                    ordered[name] = target[name]
            result[parent] = ordered
    return result


def parse_choices(arguments):
    choices = {}
    for index, argument in enumerate(arguments):
        if argument == "--choose" and index + 1 < len(arguments):
            path, _, side = arguments[index + 1].rpartition("=")
            choices[path] = side
    return choices


def parse_excluded_hooks(arguments):
    return [
        arguments[index + 1]
        for index, argument in enumerate(arguments)
        if argument == "--exclude-hooks" and index + 1 < len(arguments) and arguments[index + 1]
    ]


# The command of the session-start hook that each computer installs for itself.
SESSION_START_HOOK = re.compile(r"\b(?:engramma|eng) session-start\b")


def excluded_hook_matcher(texts):
    """Whether a hook command belongs to an integration off on this computer."""
    return (lambda command: any(text in command for text in texts)) if texts else None


def is_local_hook_command(command):
    return SESSION_START_HOOK.search(command) is not None


def either_matcher(*matchers):
    active = [matcher for matcher in matchers if matcher is not None]
    return (lambda command: any(matcher(command) for matcher in active)) if active else None


def is_hidden_hook(hook, matches):
    command = hook.get("command") if isinstance(hook, dict) else None
    return isinstance(command, str) and matches(command)


def hook_groups(settings):
    """The hook events of a settings object, or None when they are not in the documented shape."""
    if not isinstance(settings, dict) or not isinstance(settings.get("hooks"), dict):
        return None
    events = settings["hooks"]
    for groups in events.values():
        if not isinstance(groups, list) or not all(
            isinstance(group, dict) and isinstance(group.get("hooks"), list) for group in groups
        ):
            return None
    return events


def without_hidden_hooks(settings, matches):
    """The settings without the hooks that match: groups and events left empty disappear."""
    events = hook_groups(settings) if matches else None
    if events is None:
        return settings
    visible = {}
    for event, groups in events.items():
        kept = []
        for group in groups:
            hooks = [hook for hook in group["hooks"] if not is_hidden_hook(hook, matches)]
            if hooks:
                kept.append({**group, "hooks": hooks})
        if kept:
            visible[event] = kept
    result = dict(settings)
    if visible:
        result["hooks"] = visible
    else:
        del result["hooks"]
    return result


def matching_group(groups, original, visible):
    """The merged group an original one became: same keys besides its hooks, and
    the same visible hooks or, failing that, the most of them in common."""
    if not visible:
        return None
    keys = {key: value for key, value in original.items() if key != "hooks"}
    candidates = [group for group in groups if {key: value for key, value in group.items() if key != "hooks"} == keys]
    exact = next((group for group in candidates if group["hooks"] == visible), None)
    if exact is not None:
        return exact
    shared = [(sum(hook in group["hooks"] for hook in visible), group) for group in candidates]
    best = max(shared, key=lambda item: item[0], default=(0, None))
    return best[1] if best[0] else None


def with_hidden_hooks(merged, original, matches):
    """Puts the hidden hooks of the original settings back into the merged ones.

    When the visible part did not change the original is returned as it is, so a
    side that does not see some hooks never rewrites them. Otherwise every
    hidden hook goes back into the group it came from, found by its visible
    hooks and other keys, or into a group of its own at its original position.
    """
    events = hook_groups(original) if matches else None
    if events is None or merged is MISSING:
        return merged
    if merged == without_hidden_hooks(original, matches):
        return original
    if not isinstance(merged, dict):
        return merged
    merged_events = merged.get("hooks", {})
    if not isinstance(merged_events, dict):
        return merged
    result_events = {event: [dict(group) for group in groups] for event, groups in merged_events.items()}
    restored = False
    for event, groups in events.items():
        for position, group in enumerate(groups):
            hidden = [(index, hook) for index, hook in enumerate(group["hooks"]) if is_hidden_hook(hook, matches)]
            if not hidden:
                continue
            restored = True
            visible = [hook for hook in group["hooks"] if not is_hidden_hook(hook, matches)]
            target_groups = result_events.setdefault(event, [])
            target = matching_group(target_groups, group, visible)
            if target is None:
                target_groups.insert(min(position, len(target_groups)), {**group, "hooks": [hook for _, hook in hidden]})
                continue
            hooks = list(target["hooks"])
            for index, hook in hidden:
                hooks.insert(min(index, len(hooks)), hook)
            target["hooks"] = hooks
    if not restored:
        return merged
    result = dict(merged)
    result["hooks"] = result_events
    return result


def settings_base(archive, source, destination, state):
    # Resolve the parent only, to keep the same identity when converting the
    # old destination symlink into a regular file.
    destination = Path(destination)
    local_file = destination.parent.resolve() / destination.name
    local_key = hashlib.sha256(os.fsencode(local_file)).hexdigest()
    source_path = Path(source).resolve()
    source_key = hashlib.sha256(os.fsencode(Path(archive).resolve()) + b"\0" + os.fsencode(source_path)).hexdigest()
    return Path(state) / "merge" / local_key / f"{source_key}.json"


def main(arguments):
    engramma_path, computer_path, legacy_base, mode, *options = arguments
    if options[:1] != ["--state"]:
        return merge_settings(engramma_path, computer_path, legacy_base, mode, options)

    _, state, archive, *options = options
    try:
        base = settings_base(archive, engramma_path, computer_path, state)
        with ExitStack() as cleanup:
            if mode != "dry":
                base.parent.mkdir(parents=True, exist_ok=True)
                lock = cleanup.enter_context((base.parent / "lock").open("a"))
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return merge_settings(engramma_path, computer_path, base, mode, options, legacy_base)
    except (OSError, RuntimeError):
        print("failed\t\tcannot access the merge state")
        return 1


def merge_settings(engramma_path, computer_path, base_path, mode, options, legacy_base=None):
    try:
        engramma, computer, base = load(engramma_path), load(computer_path), load(base_path)
    except ValueError:
        print("invalid\t\tfile not readable as JSON")
        return 0
    except OSError:
        print("failed\t\tcannot read the copies")
        return 1
    if engramma is MISSING:
        print(f"invalid\t\t{engramma_path} does not exist")
        return 0
    if legacy_base is not None and base is MISSING:
        if any(path != base_path for path in base_path.parent.glob("*.json")):
            print("blocked\t\tsettings already managed from another source; choose a separate destination")
            return 0
        if os.path.lexists(legacy_base) and mode != "convert" and computer is not MISSING and computer != engramma:
            print("blocked\t\tprevious base without a verifiable source; compare and align the two copies")
            return 0

    original_computer, original_base = computer, base
    excluded = excluded_hook_matcher(parse_excluded_hooks(options))
    # Hidden from the merge: the hooks of integrations off here and the session-start hook.
    hidden = either_matcher(excluded, is_local_hook_command)
    if mode == "convert":
        if not os.path.islink(computer_path) or os.path.realpath(computer_path) != os.path.realpath(engramma_path):
            print("failed\t\tthe link has changed")
            return 1
        try:
            with open(engramma_path, "rb") as source:
                original_bytes = source.read()
        except OSError:
            print("failed\t\tcannot read the archive copy")
            return 1
        visible = without_local_settings(without_hidden_hooks(engramma, excluded))
        return 0 if publish([
            ("base", base_path, visible),
            ("computer", computer_path, original_bytes if visible == engramma else visible),
        ]) else 1
    if computer is MISSING:
        computer, base = engramma, engramma
    elif without_local_settings(without_hidden_hooks(computer, hidden)) == {}:
        # Nothing shared left here (a reset file, perhaps with only the hook of
        # this computer): the archive restores it instead of losing its settings.
        base = MISSING

    merge = Merge(parse_choices(options), mode == "dry" and "--show-values" in options)
    visible_computer = without_hidden_hooks(computer, excluded)
    new_engramma, new_computer, new_base = merge.walk(
        without_local_settings(without_hidden_hooks(engramma, hidden)),
        without_local_settings(without_hidden_hooks(visible_computer, hidden)),
        without_local_settings(without_hidden_hooks(base, hidden)),
        [],
    )
    new_engramma = with_local_settings(with_hidden_hooks(new_engramma, engramma, hidden), engramma)
    local_computer = original_computer if original_computer is not MISSING else {}
    # The session-start hook of this computer stays as it is, never the one of engramma.
    new_computer = with_hidden_hooks(new_computer, visible_computer if original_computer is not MISSING else {}, is_local_hook_command)
    new_computer = with_local_settings(new_computer, local_computer)
    if visible_computer != computer and original_computer is not MISSING:
        # Hooks of an integration that is off here leave this computer, not engramma.
        merge.events.append(("applied", "hooks", "hooks of integrations off on this computer removed"))
    if mode == "run":
        changes = [
            (label, path, after)
            for label, path, before, after in (
                ("archive", engramma_path, engramma, new_engramma),
                ("computer", computer_path, original_computer, new_computer),
                ("base", base_path, original_base, new_base),
            )
            if after is not MISSING and before != after
        ]
        if not publish(changes):
            return 1
    for event in merge.events:
        print("\t".join(event))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
