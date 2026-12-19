#!/usr/bin/env python3
"""Search and read workspace context files inside a local Engramma archive."""

import argparse
import json
from pathlib import Path
import re
import sys

SCOPES = ("all", "instructions", "notes", "memory")
WORKSPACE_RE = re.compile(r"^[a-z0-9][a-z0-9._-]*$")
MAX_SNIPPET_CHARS = 240
MAX_READ_BYTES = 32768
DEFAULT_READ_BYTES = 16384


def _safe_resolved(root, path):
    """The real file behind path, only if it is itself an allowed context file:
    a link inside the archive cannot expose settings or other excluded files."""
    try:
        resolved = path.resolve(strict=True)
        relative = resolved.relative_to(root).as_posix()
    except (OSError, ValueError):
        return None
    if not is_allowed_context_path(relative):
        return None
    return resolved if resolved.is_file() else None


def _iter_tree(root, directory):
    if not directory.is_dir() or directory.is_symlink():
        return
    for item in sorted(directory.rglob("*")):
        if item.is_symlink() or not item.is_file():
            continue
        if _safe_resolved(root, item) is not None:
            yield item


def iter_context_files(archive_dir, workspace=None, scope="all"):
    """Yield (workspace_name, file_scope, path) tuples inside archive_dir."""
    root = Path(archive_dir).resolve()
    workspaces_dir = root / "workspaces"

    if workspace is None and scope in ("all", "instructions"):
        for rel in ("global/AGENTS.md", "global/claude/CLAUDE.md"):
            candidate = _safe_resolved(root, root / rel)
            if candidate is not None:
                yield ("global", "instructions", candidate)

    if not workspaces_dir.is_dir():
        return

    if workspace is not None:
        if not WORKSPACE_RE.fullmatch(workspace) or workspace in ("global", "all"):
            raise ValueError(f"Invalid workspace name: {workspace}")
        ws_dirs = [workspaces_dir / workspace]
        if not ws_dirs[0].is_dir():
            raise FileNotFoundError(f"Unknown workspace: {workspace}")
    else:
        ws_dirs = [
            entry for entry in sorted(workspaces_dir.iterdir())
            if entry.is_dir() and not entry.is_symlink() and WORKSPACE_RE.fullmatch(entry.name)
        ]

    for ws_dir in ws_dirs:
        ws = ws_dir.name
        if scope in ("all", "instructions"):
            for rel in ("AGENTS.md", ".claude/CLAUDE.md", "README.md"):
                candidate = _safe_resolved(root, ws_dir / rel)
                if candidate is not None:
                    yield (ws, "instructions", candidate)
        if scope in ("all", "notes"):
            for sub in ("docs", "repo-notes"):
                for item in _iter_tree(root, ws_dir / sub):
                    yield (ws, "notes", item)
        if scope in ("all", "memory"):
            for item in _iter_tree(root, ws_dir / "memory"):
                yield (ws, "memory", item)


def _format_snippet(line):
    snippet = line.strip()
    if len(snippet) > MAX_SNIPPET_CHARS:
        return snippet[:MAX_SNIPPET_CHARS - 1] + "…"
    return snippet


def search_archive(archive_dir, query, workspace=None, scope="all", limit=30):
    if not query or not query.strip():
        raise ValueError("Search query must not be empty")
    if scope not in SCOPES:
        raise ValueError(f"Invalid scope: {scope}")
    limit = max(1, min(int(limit), 100))
    root = Path(archive_dir).resolve()
    needle = query.casefold()
    matches = []
    truncated = False

    for ws, file_scope, path in iter_context_files(root, workspace=workspace, scope=scope):
        try:
            raw = path.read_bytes()
        except OSError:
            continue
        if b"\x00" in raw[:4096]:
            continue
        text = raw.decode("utf-8", errors="replace")
        rel_path = path.relative_to(root).as_posix()
        for line_no, line in enumerate(text.splitlines(), 1):
            if needle in line.casefold():
                if len(matches) >= limit:
                    truncated = True
                    return {"format": "engramma.search", "version": 1, "query": query,
                            "truncated": truncated, "matches": matches}
                matches.append({
                    "workspace": ws,
                    "scope": file_scope,
                    "path": rel_path,
                    "line": line_no,
                    "snippet": _format_snippet(line),
                })

    return {"format": "engramma.search", "version": 1, "query": query,
            "truncated": truncated, "matches": matches}


def is_allowed_context_path(rel_posix):
    if rel_posix in ("global/AGENTS.md", "global/claude/CLAUDE.md"):
        return True
    parts = Path(rel_posix).parts
    if len(parts) < 3 or parts[0] != "workspaces":
        return False
    ws = parts[1]
    if not WORKSPACE_RE.fullmatch(ws) or ws in ("global", "all"):
        return False
    rest = parts[2:]
    if rest in (("AGENTS.md",), ("README.md",), (".claude", "CLAUDE.md")):
        return True
    return rest[0] in ("docs", "repo-notes", "memory") and len(rest) >= 2


def read_context_file(archive_dir, relative_path, max_bytes=DEFAULT_READ_BYTES):
    if not relative_path or relative_path.startswith("/") or "\x00" in relative_path:
        raise ValueError("Expected a relative archive path")
    parts = Path(relative_path).parts
    if any(part in ("", ".", "..") for part in parts):
        raise ValueError("Path traversal is not allowed")
    rel_posix = Path(*parts).as_posix()
    if not is_allowed_context_path(rel_posix):
        raise ValueError(f"Path is not a readable context file: {relative_path}")

    root = Path(archive_dir).resolve()
    target = root / rel_posix
    if target.is_symlink():
        raise ValueError("Symlinks are not allowed")
    resolved = _safe_resolved(root, target)
    if resolved is None:
        raise FileNotFoundError(f"Context file not found: {rel_posix}")

    cap = max(256, min(int(max_bytes), MAX_READ_BYTES))
    with resolved.open("rb") as handle:
        raw = handle.read(max(cap + 1, 4096))
    if b"\x00" in raw[:4096]:
        raise ValueError("Binary files cannot be read")
    truncated = len(raw) > cap
    text = raw[:cap].decode("utf-8", errors="replace")
    if truncated:
        text += f"\n\n[truncated at {cap} bytes]"
    return text


def main(argv=None):
    parser = argparse.ArgumentParser(prog="search.py")
    sub = parser.add_subparsers(dest="action", required=True)

    p_search = sub.add_parser("search")
    p_search.add_argument("archive_dir")
    p_search.add_argument("query")
    p_search.add_argument("--workspace", default=None)
    p_search.add_argument("--scope", choices=SCOPES, default="all")
    p_search.add_argument("--limit", type=int, default=30)
    p_search.add_argument("--json", action="store_true", dest="as_json")

    p_read = sub.add_parser("read")
    p_read.add_argument("archive_dir")
    p_read.add_argument("path")
    p_read.add_argument("--max-bytes", type=int, default=DEFAULT_READ_BYTES)

    args = parser.parse_args(argv)
    try:
        if args.action == "search":
            report = search_archive(
                args.archive_dir, args.query,
                workspace=args.workspace, scope=args.scope, limit=args.limit,
            )
            if args.as_json:
                print(json.dumps(report, ensure_ascii=False))
                return 0
            if not report["matches"]:
                print("No matches found.")
                return 0
            for item in report["matches"]:
                print(f"{item['workspace']} [{item['scope']}] {item['path']}:{item['line']}  {item['snippet']}")
            if report["truncated"]:
                print(f"... truncated at {args.limit} matches (use --limit or --workspace to narrow)")
            return 0

        print(read_context_file(args.archive_dir, args.path, max_bytes=args.max_bytes), end="")
        return 0
    except (ValueError, FileNotFoundError, OSError) as error:
        print(str(error), file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
