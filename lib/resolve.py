"""Review a conflicting pair of regular files, preserving the displaced copy."""

import difflib
import os
from pathlib import Path
import shutil
import sys
import tempfile


# Colors of the active theme, passed by eng; empty without colors.
STYLE = {key: os.environ.get(f"ENGRAMMA_STYLE_{key.upper()}", "")
         for key in ("added", "removed", "muted", "command", "error", "reset")}
ERROR_ICON = os.environ.get("ENGRAMMA_ICON_ERR", "x")


def styled(kind, text):
    return f"{STYLE[kind]}{text}{STYLE['reset']}" if STYLE[kind] else text


def diff_style(line):
    if line.startswith(("+++", "---", "@@")):
        return "muted"
    return {"+": "added", "-": "removed"}.get(line[:1])


def display(line):
    return "".join(c if c.isprintable() or c in "\t\n" else ascii(c)[1:-1] for c in line)


def review(archive, computer, backup_root):
    files = (archive, computer)
    contents = [path.read_bytes() for path in files]
    for line in difflib.unified_diff(
        *(data.decode("utf-8", "backslashreplace").splitlines(keepends=True) for data in contents),
        fromfile=str(archive), tofile=str(computer),
    ):
        text = display(line).rstrip("\n")
        kind = diff_style(line)
        print(styled(kind, text) if kind else text)
    answer = input(f"{styled('command', 'Keep [a]rchive, [c]omputer or [Enter] skip?')} ").strip().lower()
    if answer not in ("a", "c"):
        return 1
    chosen = 0 if answer == "a" else 1
    target = files[1 - chosen]
    backup_root.mkdir(parents=True, exist_ok=True)
    backup = Path(tempfile.mkdtemp(prefix="resolved-", dir=backup_root))
    for name, content in zip(("archive", "computer"), contents):
        (backup / name).write_bytes(content)
    print(styled("muted", f"   Original copies saved in {backup}"))
    if any(path.is_symlink() or path.read_bytes() != data for path, data in zip(files, contents)):
        raise ValueError("Files changed during review. Run resolve again.")
    # Renaming the original into the private backup preserves its inode for
    # editors that still have it open. A cross-device rename fails untouched.
    previous = backup / "displaced"
    with tempfile.TemporaryDirectory(prefix=".engramma-resolve-", dir=target.parent) as staging:
        replacement = Path(staging) / "replacement"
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
    return 0


if __name__ == "__main__":
    try:
        sys.exit(review(*(Path(arg) for arg in sys.argv[1:])))
    except (EOFError, OSError, ValueError) as error:
        print(f" {styled('error', ERROR_ICON)} Resolution stopped: {error}", file=sys.stderr)
        sys.exit(1)
