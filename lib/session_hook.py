"""The session-start hook of Claude Code on this computer.

Engramma owns the hooks whose command runs "engramma session-start" or
"eng session-start", wherever they are in the settings. It adds, replaces or
removes only those and leaves every other setting and hook as it is.

Usage: session_hook.py status <settings>
       session_hook.py install <settings> <command>
       session_hook.py remove <settings>

status prints one word: missing (no settings file), invalid (not readable or
hooks not in the documented shape), absent, installed (exactly one hook, under
SessionStart for every start, with the given command if any) or different (a hook with another command, or more
than one); for a symbolic link it reads the file it points to. install and
remove print changed or unchanged and refuse a symbolic link, which points to a
file shared with other computers; on failure they print the reason on stderr
and exit with 1.
"""

import contextlib
import fcntl
import hashlib
import json
import os
import re
import sys
import tempfile
import time
from pathlib import Path

# Same pattern as SESSION_START_HOOK in json_merge.py.
SESSION_START_HOOK = re.compile(r"\b(?:engramma|eng) session-start\b")


class SettingsError(Exception):
    pass


def is_session_hook(hook):
    command = hook.get("command") if isinstance(hook, dict) else None
    return isinstance(command, str) and SESSION_START_HOOK.search(command) is not None


def load(path, follow_link=False):
    if os.path.islink(path) and not follow_link:
        raise SettingsError(
            f"{path} is a symbolic link to a shared file: the hook can be set only in a settings file of this"
            " computer (merge in global/links.txt)"
        )
    if not os.path.exists(path):
        return {}
    try:
        with open(path, encoding="utf-8") as handle:
            settings = json.load(handle)
    except (OSError, ValueError) as error:
        raise SettingsError(f"{path} is not readable as JSON ({error})") from error
    if not isinstance(settings, dict):
        raise SettingsError(f"{path} does not contain a JSON object")
    events = settings.get("hooks", {})
    if not isinstance(events, dict) or not all(
        isinstance(groups, list)
        and all(isinstance(group, dict) and isinstance(group.get("hooks"), list) for group in groups)
        for groups in events.values()
    ):
        raise SettingsError(f"{path}: hooks are not in the shape documented by Claude Code")
    return settings


def is_unrestricted(group):
    """A SessionStart group that runs at every start: no matcher, or one that matches all."""
    return group.get("matcher") in (None, "", "*")


def startup_commands(settings):
    """The engramma commands that Claude Code runs at the start of every session."""
    return [
        hook["command"]
        for group in settings.get("hooks", {}).get("SessionStart", [])
        if is_unrestricted(group)
        for hook in group["hooks"]
        if is_session_hook(hook) and hook.get("type", "command") == "command"
    ]


@contextlib.contextmanager
def merge_lock(path):
    """The lock of the settings merge for this file (lib/json_merge.py): a change
    of the hook and a merge never write the file at the same time."""
    state = os.environ.get("ENGRAMMA_MERGE_STATE")
    if not state:
        yield
        return
    destination = Path(path)
    local_file = destination.parent.resolve() / destination.name
    directory = Path(state) / "merge" / hashlib.sha256(os.fsencode(local_file)).hexdigest()
    directory.mkdir(parents=True, exist_ok=True)
    with (directory / "lock").open("a") as lock:
        deadline = time.monotonic() + 10
        while True:
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except BlockingIOError:
                if time.monotonic() > deadline:
                    raise OSError(0, "the settings merge is running") from None
                time.sleep(0.1)
        yield


def session_commands(settings):
    return [
        hook["command"]
        for groups in settings.get("hooks", {}).values()
        for group in groups
        for hook in group["hooks"]
        if is_session_hook(hook)
    ]


def without_session_hooks(settings):
    """The settings without the session-start hooks: groups and events left empty disappear."""
    if "hooks" not in settings:
        return settings
    events = {}
    for event, groups in settings["hooks"].items():
        kept = []
        for group in groups:
            hooks = [hook for hook in group["hooks"] if not is_session_hook(hook)]
            if hooks or not any(is_session_hook(hook) for hook in group["hooks"]):
                kept.append({**group, "hooks": hooks})
        if kept or not groups:
            events[event] = kept
    result = dict(settings)
    if events or not settings["hooks"]:
        result["hooks"] = events
    else:
        del result["hooks"]
    return result


def with_session_hook(settings, command):
    # A new object: the settings read from the file stay as they are, for the comparison.
    result = dict(without_session_hooks(settings))
    events = dict(result.get("hooks", {}))
    events["SessionStart"] = [*events.get("SessionStart", []), {"hooks": [{"type": "command", "command": command}]}]
    result["hooks"] = events
    return result


def write(path, settings):
    directory = os.path.dirname(path) or "."
    os.makedirs(directory, exist_ok=True)
    handle, temporary = tempfile.mkstemp(dir=directory, prefix=".engramma-hook.")
    try:
        with os.fdopen(handle, "w", encoding="utf-8") as output:
            output.write(json.dumps(settings, ensure_ascii=False, indent=2) + "\n")
        if os.path.exists(path):
            os.chmod(temporary, os.stat(path).st_mode & 0o777)
        os.replace(temporary, path)
    except OSError:
        if os.path.exists(temporary):
            os.unlink(temporary)
        raise


def status(path, command=None):
    if not os.path.exists(path):
        return "missing"
    try:
        settings = load(path, follow_link=True)
    except SettingsError:
        return "invalid"
    commands = session_commands(settings)
    if not commands:
        return "absent"
    # Installed only where Claude Code runs it: under SessionStart, at every start.
    if commands == startup_commands(settings) and len(commands) == 1 and command in (None, commands[0]):
        return "installed"
    return "different"


def main(arguments):
    action, path, *rest = arguments
    if action == "status":
        print(status(path, rest[0] if rest else None))
        return 0
    try:
        if action not in ("install", "remove"):
            raise SettingsError(f"unknown action: {action}")
        with merge_lock(path):
            settings = load(path)
            if action == "install":
                updated = with_session_hook(settings, rest[0])
                if session_commands(settings) == [rest[0]] and startup_commands(settings) == [rest[0]]:
                    updated = settings
            else:
                updated = without_session_hooks(settings)
            if updated == settings:
                print("unchanged")
                return 0
            write(path, updated)
    except SettingsError as error:
        print(error, file=sys.stderr)
        return 1
    except OSError as error:
        print(f"cannot write {path} ({error.strerror})", file=sys.stderr)
        return 1
    print("changed")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
