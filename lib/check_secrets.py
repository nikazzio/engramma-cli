#!/usr/bin/env python3
"""Scan the index prepared by Git for the selected archive commit."""

import os
import re
import subprocess
import sys


# End of a token whose alphabet includes "-": a word boundary misses a final
# hyphen followed by a quote, a space or the end of the line.
TOKEN_END = rb"(?![A-Za-z0-9_-])"

SIGNATURES = (
    # Private keys (PEM, OpenSSH, PGP)
    re.compile(rb"-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY(?: BLOCK)?-----"),
    # GitHub tokens
    re.compile(rb"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,})\b"),
    # GitLab tokens
    re.compile(rb"\bgl(?:pat|oas|dt|rt|cbt)-[A-Za-z0-9_-]{20,}" + TOKEN_END),
    # AWS access key IDs (long-term and temporary STS)
    re.compile(rb"\b(?:AKIA|ASIA)[A-Z0-9]{16}\b"),
    # Google / GCP API keys
    re.compile(rb"\bAIza[0-9A-Za-z_-]{35}" + TOKEN_END),
    # OpenAI and Anthropic API keys
    re.compile(rb"\bsk-(?:proj-|ant-(?:api\d+-)?|svcacct-)?[A-Za-z0-9_-]{30,}" + TOKEN_END),
    # Stripe live secret and restricted keys
    re.compile(rb"\b(?:sk|rk)_live_[0-9A-Za-z]{24,}\b"),
    # Slack tokens
    re.compile(rb"\bxox[baprs]-[A-Za-z0-9-]{15,}" + TOKEN_END),
    # Database and broker URLs with embedded credentials, also without a user name
    # (redis://:password@host). A literal "$" is part of the password; ${VAR},
    # $VAR and common placeholder words are not.
    re.compile(
        rb"\b(?:postgres(?:ql)?|mysql|mariadb|mongodb(?:\+srv)?|rediss?|amqps?)://"
        rb"[^/\s:@]*:(?!\$\{|\$[A-Za-z_][A-Za-z0-9_]*@|[<{\[])"
        rb"(?!(?:password|changeme|secret|example|your[_-]|placeholder)\b)"
        rb"(?:[^\s@/<>${}\[\]]|\$(?!\{)){8,}@[^\s/]+"
    ),
    # JWT tokens (header.payload.signature)
    re.compile(rb"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}" + TOKEN_END),
    # HTTP Authorization Bearer headers with non-placeholder tokens
    re.compile(rb"(?i)\bAuthorization\s*:\s*Bearer\s+(?![<${\[])[A-Za-z0-9._~+/=-]{20,}"),
)


def contains_secret(line):
    return any(pattern.search(line) for pattern in SIGNATURES)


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
                if not found and contains_secret(line):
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
