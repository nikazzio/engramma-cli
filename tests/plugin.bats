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
    assert names == {"list_workspaces", "archive_status", "preview_changes", "check_workspace", "search_context", "read_context", "add_note", "save_workspace"}
    assert call("archive_status") == "Everything in the archive is saved and sent."
    workspace = json.loads(call("list_workspaces"))["workspaces"][0]
    assert workspace["name"] == "demo"
    assert all("url" not in repo for repo in workspace["repos"])
    assert json.loads(call("check_workspace", workspace="demo"))["format"] == "engramma.check"
    assert send("tools/call", {"name": "save_workspace", "arguments": {"workspace": "global"}})["error"]["code"] == -32602
    call("add_note", workspace="demo", repository="alpha", text=message)
    assert note.read_text().endswith(message + "\n")
    found = json.loads(call("search_context", query="literal $HOME", scope="notes"))
    assert found["format"] == "engramma.search" and found["matches"][0]["path"] == "workspaces/demo/repo-notes/alpha.md"
    assert message in call("read_context", path="workspaces/demo/repo-notes/alpha.md")
    assert send("tools/call", {"name": "read_context", "arguments": {"path": "../etc/passwd"}})["error"]["code"] == -32602
    assert "alpha.md" in call("preview_changes", workspace="demo")
    assert call("archive_status").startswith("engramma ●1:")
    archive = Path(notes).parents[1]
    subprocess.run(["git", "-C", archive, "commit", "-qam", "Local only"], check=True)
    assert call("archive_status").startswith("engramma ↑1:")
    subprocess.run(["git", "-C", archive, "reset", "-q", "--soft", "HEAD~1"], check=True)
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
    # Even a clean, already-pushed workspace must report a missing upstream.
    archive = Path(notes).parents[1]
    subprocess.run(["git", "-C", archive, "branch", "--unset-upstream"], check=True)
    for dirty in (False, True):
        if dirty:
            call("add_note", workspace="demo", repository="alpha", text="Local follow-up.")
        local = send("tools/call", {"name": "save_workspace", "arguments": {"workspace": "demo"}})["result"]
        assert local["isError"] and "Nothing sent" in local["content"][0]["text"], local
    assert "Local follow-up." in subprocess.check_output(["git", "-C", archive, "show", "HEAD:workspaces/demo/repo-notes/alpha.md"], text=True)
    assert "Local follow-up." not in subprocess.check_output(read_remote, text=True)
    (archive / "global").mkdir(exist_ok=True)
    (archive / "global/AGENTS.md").write_text("Shared team instructions")
    assert call("read_context", path="global/AGENTS.md") == "Shared team instructions"
    big = Path(notes) / "docs/large.md"
    big.write_text("x" * 17000)
    assert call("read_context", path="workspaces/demo/docs/large.md") == "x" * 16384 + "\n\n[truncated at 16384 bytes]"
    for path in ("/etc/passwd", "workspaces/demo/docs/../repos.txt", "workspaces/demo/repos.txt", "global/claude/settings.json"):
        assert send("tools/call", {"name": "read_context", "arguments": {"path": path}})["error"]["code"] == -32602
    # A linked directory inside the archive cannot expose files outside the allowlist.
    (archive / "global/claude").mkdir(parents=True, exist_ok=True)
    (archive / "global/claude/settings.json").write_text('{"token": "hidden"}')
    (Path(notes) / "docs").mkdir(exist_ok=True)
    (Path(notes) / "docs/leak").symlink_to(archive / "global/claude")
    leaked = send("tools/call", {"name": "read_context", "arguments": {"path": "workspaces/demo/docs/leak/settings.json"}})["result"]
    assert leaked["isError"] and "hidden" not in leaked["content"][0]["text"], leaked
    process.stdin.close()
PY
}

@test "MCP rejects writes with an incompatible CLI before dispatch" {
	local before
	before="$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)"
	rm "$HOME/.local/bin/eng"
	cat >"$HOME/.local/bin/eng" <<'STUB'
#!/bin/sh
if [ "$1 $2" = "help save" ]; then
	printf '%s\n' 'Usage: eng save <workspace | global> [<message>]'
	exit 0
fi
echo dispatched >>"$HOME/called"
exec "$SYNC" "$@"
STUB
	chmod +x "$HOME/.local/bin/eng"
	echo pending >>"$NOTES/docs/guide.md"
	run python3 "$SERVER" <<'REQUESTS'
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"save_workspace","arguments":{"workspace":"demo"}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"add_note","arguments":{"workspace":"demo","text":"Never written"}}}
REQUESTS
	[ "$status" -eq 0 ]
	python3 -c 'import json,sys; replies=[json.loads(line)["result"] for line in sys.stdin]; assert len(replies)==2 and all(r["isError"] and "Incompatible" in r["content"][0]["text"] for r in replies)' <<<"$output"
	[ ! -e "$HOME/called" ]
	[ "$(git -C "$ENGRAMMA_DIR" rev-parse HEAD)" = "$before" ]
}
