"""Local MCP stdio adapter for the installed Engramma CLI (Python 3.10+)."""

import json
from pathlib import Path
import re
import shutil
import subprocess
import sys


# Keep one resolved installation even if the user's command symlink changes.
eng_path = shutil.which("eng")
ENG = Path(eng_path).resolve() if eng_path else None

PROTOCOLS = ("2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05")
WORKSPACE = {"type": "string", "description": "Workspace name from list_workspaces."}
REPO = {"type": "string", "description": "Declared repository directory within that workspace."}
TEXT = {"type": "string", "description": "Literal text to append to the personal note."}
QUERY = {"type": "string", "description": "Case-insensitive search text."}
SCOPE = {"type": "string", "enum": ["all", "instructions", "notes", "memory"],
         "description": "Subset of context files to search (default: all)."}
CONTEXT_PATH = {"type": "string", "description": "Relative archive path returned by search_context."}
CONTEXT_SCOPES = ("all", "instructions", "notes", "memory")
WORKSPACE_RE = re.compile(r"^[a-z0-9][a-z0-9._-]*$")
MAX_READ_BYTES = 16384


def tool(name, description, properties, required=(), *, writes=False, network=False):
    return {
        "name": name, "description": description,
        "inputSchema": {"type": "object", "properties": properties,
                        "required": list(required), "additionalProperties": False},
        "annotations": {"readOnlyHint": not writes, "openWorldHint": network,
                        "destructiveHint": False, "idempotentHint": name != "add_note"},
    }


TOOLS = {entry["name"]: entry for entry in (
    tool("list_workspaces", "List configured workspaces, project directories and repositories.", {}),
    tool("archive_status", "Count archive files to save and commits to push across all workspaces, from local state.", {}),
    tool("check_workspace", "Check workspace health and look for new commits on the archive and repository remotes. Fetches Git references only and reports suggested fixes.",
         {"workspace": WORKSPACE}, ["workspace"], network=True),
    tool("preview_changes", "List pending workspace files and incoming/outgoing archive changes using cached Git references.",
         {"workspace": WORKSPACE}, ["workspace"]),
    tool("search_context", "Search instructions, notes and memory across workspaces in the local archive.",
         {"query": QUERY, "workspace": WORKSPACE, "scope": SCOPE}, ["query"]),
    tool("read_context", "Read a single workspace instructions, note or memory file by its relative archive path.",
         {"path": CONTEXT_PATH}, ["path"]),
    tool("add_note", "Append a personal note locally. Creates no commit and does not push.",
         {"workspace": WORKSPACE, "repository": REPO, "text": TEXT}, ["workspace", "text"], writes=True),
    tool("save_workspace", "Commit pending workspace context and push the archive branch, including earlier commits. Use only on an explicit request to send or retry.",
         {"workspace": WORKSPACE}, ["workspace"], writes=True, network=True),
)}


class ProtocolError(ValueError):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code


def _is_allowed_context_path(rel_posix):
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


def _read_context(path_arg):
    if path_arg.startswith("/") or any(p in ("", ".", "..") for p in Path(path_arg).parts):
        raise ProtocolError(-32602, "Expected a safe relative archive path")
    rel_posix = Path(*Path(path_arg).parts).as_posix()
    if not _is_allowed_context_path(rel_posix):
        raise ProtocolError(-32602, "Path is not a readable context file")
    if ENG is None:
        return {"isError": True, "content": [{"type": "text", "text": "eng is missing from PATH. Install the CLI and restart the plugin."}]}
    try:
        loc = subprocess.run([ENG, "--print-data-dir"], stdin=subprocess.DEVNULL,
                             capture_output=True, encoding="utf-8", errors="replace")
    except OSError as error:
        return {"isError": True, "content": [{"type": "text", "text": f"Cannot start eng: {error}"}]}
    if loc.returncode != 0 or not loc.stdout.strip():
        return {"isError": True, "content": [{"type": "text", "text": loc.stderr.strip() or "Cannot locate Engramma archive."}]}
    root = Path(loc.stdout.strip()).resolve()
    target = root / rel_posix
    if target.is_symlink():
        return {"isError": True, "content": [{"type": "text", "text": "Symlinks cannot be read through read_context."}]}
    try:
        resolved = target.resolve(strict=True)
        relative = resolved.relative_to(root).as_posix()
    except (OSError, ValueError):
        return {"isError": True, "content": [{"type": "text", "text": f"Context file not found: {rel_posix}"}]}
    # A linked directory can lead elsewhere in the archive: the real file must
    # be an allowed context file too.
    if not _is_allowed_context_path(relative):
        return {"isError": True, "content": [{"type": "text", "text": "Path is not a readable context file."}]}
    if not resolved.is_file():
        return {"isError": True, "content": [{"type": "text", "text": f"Context file not found: {rel_posix}"}]}
    try:
        with resolved.open("rb") as handle:
            raw = handle.read(max(MAX_READ_BYTES + 1, 4096))
    except OSError as error:
        return {"isError": True, "content": [{"type": "text", "text": f"Cannot read {rel_posix}: {error.strerror or error}"}]}
    if b"\x00" in raw[:4096]:
        return {"isError": True, "content": [{"type": "text", "text": "Binary files cannot be read."}]}
    text = raw[:MAX_READ_BYTES].decode("utf-8", errors="replace")
    if len(raw) > MAX_READ_BYTES:
        text += f"\n\n[truncated at {MAX_READ_BYTES} bytes]"
    return {"isError": False, "content": [{"type": "text", "text": text}]}


def command(name, args):
    if not isinstance(name, str) or name not in TOOLS:
        raise ProtocolError(-32602, "Unknown tool")
    schema = TOOLS[name]["inputSchema"]
    if (not isinstance(args, dict) or args.keys() - schema["properties"].keys()
            or not args.keys() >= set(schema["required"])
            or any(not isinstance(v, str) or not v.strip() or "\0" in v for v in args.values())):
        raise ProtocolError(-32602, "Invalid tool arguments")
    if name == "list_workspaces":
        return ["list", "--json"]
    if name == "archive_status":
        return ["status", "--short"]
    if name == "search_context":
        argv = ["search", "--json"]
        if "workspace" in args:
            ws = args["workspace"]
            if not WORKSPACE_RE.fullmatch(ws) or ws in ("global", "all"):
                raise ProtocolError(-32602, "Expected a named workspace")
            argv += ["--workspace", ws]
        if "scope" in args:
            if args["scope"] not in CONTEXT_SCOPES:
                raise ProtocolError(-32602, "Expected scope all, instructions, notes or memory")
            argv += ["--scope", args["scope"]]
        return argv + ["--", args["query"]]
    ws = args["workspace"]
    if not WORKSPACE_RE.fullmatch(ws) or ws in ("global", "all"):
        raise ProtocolError(-32602, "Expected a named workspace")
    if name == "add_note":
        repo = args.get("repository")
        if repo and (repo.startswith("-") or repo in (".", "..") or "/" in repo):
            raise ProtocolError(-32602, "Expected a declared repository directory")
        return ["note", ws, "--", *([repo] if repo else []), args["text"]]
    if name == "check_workspace":
        return ["check", ws, "--json"]
    if name == "preview_changes":
        return ["diff", ws]
    return ["save", ws, "--require-push"]


def call(params):
    name = params.get("name")
    args = params.get("arguments", {})
    if name == "read_context":
        if not isinstance(args, dict) or set(args.keys()) != {"path"} or not isinstance(args["path"], str) or not args["path"].strip() or "\0" in args["path"]:
            raise ProtocolError(-32602, "Invalid tool arguments")
        return _read_context(args["path"])
    argv = command(name, args)
    try:
        if ENG is None:
            raise FileNotFoundError("eng is missing from PATH. Install the CLI and restart the plugin.")
        if not TOOLS[name]["annotations"]["readOnlyHint"]:
            help_result = subprocess.run([ENG, "help", "save"], stdin=subprocess.DEVNULL,
                                         capture_output=True, encoding="utf-8", errors="replace")
            if help_result.returncode or "[--require-push]" not in help_result.stdout.split("\n", 1)[0]:
                return {"isError": True, "content": [{"type": "text", "text":
                    "Incompatible Engramma CLI. Update eng to a version with save --require-push and restart the plugin. No write attempted."}]}
        result = subprocess.run([ENG, "--plain", "--non-interactive", *argv],
                                stdin=subprocess.DEVNULL, capture_output=True,
                                encoding="utf-8", errors="replace")
    except OSError as error:
        return {"isError": True, "content": [{"type": "text", "text": f"Cannot start eng: {error}"}]}
    text = result.stdout.strip()
    failed = result.returncode != 0
    if name == "archive_status" and not failed:
        text = (f"{text}: ● files to save, ↑ commits to push." if text
                else "Everything in the archive is saved and sent.")
    if name == "list_workspaces" and not failed:
        # Selecting a note destination needs directory names, not remote URLs.
        try:
            listing = json.loads(text)
            for workspace in listing["workspaces"]:
                for repo in workspace["repos"]:
                    repo.pop("url", None)
            text = json.dumps(listing, ensure_ascii=False, indent=2)
        except (ValueError, TypeError, AttributeError, KeyError):
            return {"isError": True, "content": [{"type": "text", "text": "Unexpected eng list --json output. Check the installed CLI version."}]}
    # A completed check can find problems and return status 1 with a valid report.
    if name == "check_workspace" and result.returncode == 1 and text:
        try:
            failed = json.loads(text).get("format") != "engramma.check"
        except (ValueError, AttributeError):
            pass
    if result.stderr.strip() and (failed or name != "check_workspace"):
        text = (text + "\n" + result.stderr.strip()).strip()
    return {"isError": failed, "content": [{"type": "text", "text": text or f"eng exited with status {result.returncode}"}]}


def response(request):
    if not isinstance(request, dict) or request.get("jsonrpc") != "2.0" or not isinstance(request.get("method"), str):
        raise ProtocolError(-32600, "Invalid request")
    if "id" not in request:
        return None
    method = request["method"]
    params = request.get("params", {})
    if not isinstance(params, dict):
        raise ProtocolError(-32602, "Expected object parameters")
    if method == "initialize":
        version = params.get("protocolVersion")
        result = {"protocolVersion": version if version in PROTOCOLS else PROTOCOLS[0],
                  "capabilities": {"tools": {}}, "serverInfo": {"name": "engramma", "version": "0.1.0"}}
    elif method == "ping":
        result = {}
    elif method == "tools/list":
        result = {"tools": list(TOOLS.values())}
    elif method == "tools/call":
        result = call(params)
    else:
        raise ProtocolError(-32601, "Method not found")
    return {"jsonrpc": "2.0", "id": request["id"], "result": result}


def main():
    for line in sys.stdin.buffer:
        request = None
        try:
            request = json.loads(line)
            reply = response(request)
        except (ValueError, UnicodeError) as error:
            reply = {"jsonrpc": "2.0", "id": request.get("id") if isinstance(request, dict) else None,
                     "error": {"code": getattr(error, "code", -32700), "message": str(error)}}
        if reply is not None:
            print(json.dumps(reply), flush=True)


if __name__ == "__main__":
    main()
