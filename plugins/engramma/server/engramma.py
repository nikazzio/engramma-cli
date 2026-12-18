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
    tool("check_workspace", "Inspect local workspace health and report problems with suggested fixes.",
         {"workspace": WORKSPACE}, ["workspace"]),
    tool("preview_changes", "List pending workspace files and incoming/outgoing archive changes using cached Git references.",
         {"workspace": WORKSPACE}, ["workspace"]),
    tool("add_note", "Append a personal note locally. Creates no commit and does not push.",
         {"workspace": WORKSPACE, "repository": REPO, "text": TEXT}, ["workspace", "text"], writes=True),
    tool("save_workspace", "Commit pending workspace context and push the archive branch, including earlier commits. Use only on an explicit request to send or retry.",
         {"workspace": WORKSPACE}, ["workspace"], writes=True, network=True),
)}


class ProtocolError(ValueError):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code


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
    ws = args["workspace"]
    if not re.fullmatch(r"[a-z0-9][a-z0-9._-]*", ws) or ws in ("global", "all"):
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
    argv = command(name, params.get("arguments", {}))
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
