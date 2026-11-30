#!/usr/bin/env python3
"""Scan the index prepared by Git for the selected archive commit."""

import os
import re
import subprocess
import sys


SIGNATURE = re.compile(
    rb"-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----"
    rb"|\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,}"
    rb"|AKIA[A-Z0-9]{16}|sk-(?:proj-|ant-)?[A-Za-z0-9_-]{30,}"
    rb"|xox[baprs]-[A-Za-z0-9-]{15,})\b"
)


def main():
    hook = os.path.join(os.environ["ENGRAMMA_ORIGINAL_HOOKS"], "pre-commit")
    if hook and os.access(hook, os.X_OK):
        subprocess.run([hook], check=True)
    changes = subprocess.check_output([
        "git", "diff", "--cached", "--raw", "-z", "--no-abbrev", "--no-renames",
        "--diff-filter=AMT",
    ]).split(b"\0")
    blocked = False
    for header, filename in zip(changes[::2], changes[1::2]):
        _, mode, _, object_id, _ = header.split()
        if mode not in (b"100644", b"100755"):
            continue
        blob = object_id.decode("ascii")
        if os.environ.get("ENGRAMMA_ALLOW_SECRET_BLOB") == blob:
            continue
        with subprocess.Popen(["git", "cat-file", "blob", blob], stdout=subprocess.PIPE) as child:
            found = False
            for line in child.stdout:
                if SIGNATURE.search(line):
                    found = True
            if child.wait():
                raise OSError("Cannot read a staged archive file")
        if found:
            blocked = True
            print(f"Possible secret in {ascii(os.fsdecode(filename))}. Remove it before saving. "
                  f"For a verified false positive, retry with ENGRAMMA_ALLOW_SECRET_BLOB={blob}.",
                  file=sys.stderr)
    return int(blocked)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, subprocess.CalledProcessError) as error:
        print(f"Archive secret check failed: {error}", file=sys.stderr)
        sys.exit(1)
