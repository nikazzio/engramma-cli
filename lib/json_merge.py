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

Usage: json_merge.py <engramma> <computer> <base> <run|dry> [--choose path=side]...
Prints one tab-separated line per change: kind, path, detail. Kinds: applied,
adopted, conflict, invalid. In run mode it writes the files that changed.
"""

from contextlib import ExitStack
import fcntl
import hashlib
import json
import os
from pathlib import Path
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
        return "assente"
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
            detail = f"già aggiornati: {detail}" if detail else "copie originali conservate"
            print(f"failed\t\t{detail}")
            return False
    return True


def parse_choices(arguments):
    choices = {}
    for index, argument in enumerate(arguments):
        if argument == "--choose" and index + 1 < len(arguments):
            path, _, side = arguments[index + 1].rpartition("=")
            choices[path] = side
    return choices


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
        print("failed\t\timpossibile accedere allo stato del merge")
        return 1


def merge_settings(engramma_path, computer_path, base_path, mode, options, legacy_base=None):
    try:
        engramma, computer, base = load(engramma_path), load(computer_path), load(base_path)
    except ValueError:
        print("invalid\t\tfile illeggibile come JSON")
        return 0
    except OSError:
        print("failed\t\timpossibile leggere le copie")
        return 1
    if engramma is MISSING:
        print(f"invalid\t\t{engramma_path} non esiste")
        return 0
    if legacy_base is not None and base is MISSING:
        if any(path != base_path for path in base_path.parent.glob("*.json")):
            print("blocked\t\timpostazioni già gestite da un’altra origine; scegli una destinazione separata")
            return 0
        if os.path.lexists(legacy_base) and mode != "convert" and computer is not MISSING and computer != engramma:
            print("blocked\t\tbase precedente senza origine verificabile; confronta e allinea le due copie")
            return 0

    original_computer, original_base = computer, base
    if mode == "convert":
        if not os.path.islink(computer_path) or os.path.realpath(computer_path) != os.path.realpath(engramma_path):
            print("failed\t\til collegamento è cambiato")
            return 1
        try:
            with open(engramma_path, "rb") as source:
                original_bytes = source.read()
        except OSError:
            print("failed\t\timpossibile leggere la copia dell’archivio")
            return 1
        return 0 if publish([
            ("base", base_path, engramma),
            ("postazione", computer_path, original_bytes),
        ]) else 1
    if computer is MISSING:
        computer, base = engramma, engramma
    elif computer == {}:
        base = MISSING

    merge = Merge(parse_choices(options), mode == "dry" and "--show-values" in options)
    new_engramma, new_computer, new_base = merge.walk(engramma, computer, base, [])
    if mode == "run":
        changes = [
            (label, path, after)
            for label, path, before, after in (
                ("archivio", engramma_path, engramma, new_engramma),
                ("postazione", computer_path, original_computer, new_computer),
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
