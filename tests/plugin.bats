#!/usr/bin/env bats

load helpers

setup() {
	setup_sandbox
	mkdir -p "$HOME/.local/bin"
	ln -s "$SYNC" "$HOME/.local/bin/eng"
	SERVER="$BATS_TEST_DIRNAME/../plugins/engramma/server/engramma.py"
	git -C "$ENGRAMMA_DIR" init -q
	git -C "$ENGRAMMA_DIR" add .
	git -C "$ENGRAMMA_DIR" commit -qm initial
	git clone -q --bare "$ENGRAMMA_DIR" "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" remote add origin "$TEST_ROOT/archive.git"
	git -C "$ENGRAMMA_DIR" push -qu origin HEAD
}

teardown() {
	teardown_sandbox
}

@test "MCP discovers projects, checks them, appends literal text locally and pushes on explicit save" {
	python3 - "$SERVER" "$NOTES" "$TEST_ROOT/archive.git" <<'PY'
import json
from pathlib import Path
import subprocess
import sys

server, notes, remote = sys.argv[1:]
note = Path(notes) / "repo-notes/alpha.md"
message = "--version\nKeep quotes ' and literal $HOME."
with subprocess.Popen([sys.executable, server], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as process:
    def send(method, params, notification=False):
        request = {"jsonrpc": "2.0", "method": method, "params": params}
        if not notification:
            request["id"] = 1
        process.stdin.write(json.dumps(request) + "\n")
        process.stdin.flush()
        if not notification:
            return json.loads(process.stdout.readline())

    def call(name, **args):
        result = send("tools/call", {"name": name, "arguments": args})["result"]
        assert not result["isError"], result
        return result["content"][0]["text"]

    assert send("initialize", {"protocolVersion": "2025-06-18"})["result"]["protocolVersion"] == "2025-06-18"
    send("notifications/initialized", {}, notification=True)
    names = {tool["name"] for tool in send("tools/list", {})["result"]["tools"]}
    assert names == {"list_workspaces", "preview_changes", "check_workspace", "add_note", "save_workspace"}
    workspace = json.loads(call("list_workspaces"))["workspaces"][0]
    assert workspace["name"] == "demo"
    assert all("url" not in repo for repo in workspace["repos"])
    assert json.loads(call("check_workspace", workspace="demo"))["format"] == "engramma.check"
    assert send("tools/call", {"name": "save_workspace", "arguments": {"workspace": "global"}})["error"]["code"] == -32602
    call("add_note", workspace="demo", repository="alpha", text=message)
    assert note.read_text().endswith(message + "\n")
    assert "alpha.md" in call("preview_changes", workspace="demo")
    read_remote = ["git", "--git-dir", remote, "show", "HEAD:workspaces/demo/repo-notes/alpha.md"]
    assert message not in subprocess.check_output(read_remote, text=True)
    hook = Path(remote) / "hooks/pre-receive"
    hook.write_text("#!/bin/sh\nexit 1\n")
    hook.chmod(0o755)
    rejected = send("tools/call", {"name": "save_workspace", "arguments": {"workspace": "demo"}})["result"]
    assert rejected["isError"] and "push failed" in rejected["content"][0]["text"]
    assert message not in subprocess.check_output(read_remote, text=True)
    hook.unlink()
    call("save_workspace", workspace="demo")
    assert message in subprocess.check_output(read_remote, text=True)
    process.stdin.close()
PY
}
