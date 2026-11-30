"""Review a conflicting pair of regular files, preserving the displaced copy."""

import difflib
import os
from pathlib import Path
import shutil
import sys
import tempfile


def display(line):
    return "".join(c if c.isprintable() or c in "\t\n" else ascii(c)[1:-1] for c in line)


def review(archive, computer, backup_root):
    files = (archive, computer)
    contents = [path.read_bytes() for path in files]
    for line in difflib.unified_diff(
        *(data.decode("utf-8", "backslashreplace").splitlines(keepends=True) for data in contents),
        fromfile=str(archive), tofile=str(computer),
    ):
        print(display(line), end="" if line.endswith("\n") else "\n")
    answer = input("Keep [a]rchive, [c]omputer or [Enter] skip? ").strip().lower()
    if answer not in ("a", "c"):
        return 1
    chosen = 0 if answer == "a" else 1
    target = files[1 - chosen]
    backup_root.mkdir(parents=True, exist_ok=True)
    backup = Path(tempfile.mkdtemp(prefix="resolved-", dir=backup_root))
    for name, content in zip(("archive", "computer"), contents):
        (backup / name).write_bytes(content)
    print(f"Original copies saved in {backup}")
    if any(path.is_symlink() or path.read_bytes() != data for path, data in zip(files, contents)):
        raise ValueError("Files changed during review. Run resolve again.")
    # Move the displaced inode aside before installing the choice. A concurrent
    # writer keeps its inode, even after the name changes. Never clobber a new file.
    recovery = Path(tempfile.mkdtemp(prefix=".engramma-resolve-", dir=target.parent))
    previous = recovery / "original"
    replacement = recovery / "replacement"
    replacement.write_bytes(contents[chosen])
    shutil.copymode(target, replacement)
    os.rename(target, previous)
    try:
        if previous.is_symlink() or previous.read_bytes() != contents[1 - chosen]:
            raise ValueError("The destination changed; review it again.")
        os.link(replacement, target)
    except BaseException:
        if not os.path.lexists(target):
            os.link(previous, target, follow_symlinks=False)
        raise
    finally:
        replacement.unlink(missing_ok=True)
        # Keep a concurrent writer's original available outside the synced tree.
        if previous.exists() and not previous.is_symlink() and previous.read_bytes() == contents[1 - chosen]:
            previous.unlink()
            recovery.rmdir()
        else:
            print(f"Original retained in {recovery}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(review(*(Path(arg) for arg in sys.argv[1:])))
    except (EOFError, OSError, ValueError) as error:
        print(f"Resolution stopped: {error}", file=sys.stderr)
        sys.exit(1)
