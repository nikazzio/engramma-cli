# Engramma plugin for Claude Code and Codex

Install the plugin separately in Claude Code, Codex, or both. Its local MCP server runs with `python3` and uses the same configured `eng` command as your terminal. From the Engramma program directory, run the commands for the client you want.

**Claude Code**

```bash
claude plugin marketplace add "$PWD/plugins"
claude plugin install engramma@engramma-tools
```

**Codex**

```bash
codex plugin marketplace add "$PWD/plugins"
codex plugin add engramma@engramma-tools
```

Start a new session in a project. Ask “What would Engramma send?” or “Add a personal project note: run the integration tests before release.” The second request stores a local note. Ask “Send this workspace to the archive remote” when ready to push the workspace. Installation adds no automatic session actions. When you wrap up a session, the agent can check for archive changes not yet sent and ask whether to send them. It saves only after you agree.

Remove it from one client with `claude plugin uninstall engramma@engramma-tools` or `codex plugin remove engramma@engramma-tools`. Your notes remain in the private archive.

## What you can ask

Both clients use the same local MCP server. MCP is the interface through which an agent calls the installed CLI. The server starts on demand over standard input and output. It uses the archive configured on that computer.

| Ask | MCP tool | Effect |
|---|---|---|
| “Which projects do I have here?” | `list_workspaces` | Lists workspace and repository directories locally. |
| “Is anything left to send?” | `archive_status` | Counts archive files to save and commits to push across all workspaces, locally. |
| “Is this workspace healthy?” | `check_workspace` | Checks links and checkouts, and looks for new commits on the archive and repository remotes. It updates Git references only. Engramma can write its usual check log. |
| “What would move if I synced?” | `preview_changes` | Shows files to save and branch changes using the last fetched references. |
| “Find notes mentioning release across workspaces.” | `search_context` | Searches instructions, notes, and memory across all workspaces locally. |
| “Read that note from the other workspace.” | `read_context` | Reads a single workspace instructions, note, or memory file by its relative archive path. |
| “Add a note to this repository.” | `add_note` | Appends locally. Repeating the request appends another note. |
| “Send this workspace to my other computer.” | `save_workspace` | Commits pending workspace changes and pushes when an upstream is configured. A push also sends older pending commits on the archive branch. On the other computer, run sync to receive them. |

The tool results enter the agent conversation. File paths, repository names and diagnostic messages may be visible to the agent. Existing Engramma credential checks apply when saving. Without an upstream branch, a save keeps the local commit and reports that nothing was sent. A rejected push can leave a local commit: ask to retry the send once the remote is available.

## Review the memories of a workspace

Ask “Review the memories of studio”. The `memory-review` skill reads every memory of the workspace and reports duplicates, contradictions and outdated entries, each with its files and a proposed correction. It changes only what you approve, and leaves the commit to you.

## If the tools are missing

Start a new client session after installation. After switching CLI installations, restart the plugin session. Check that `eng help save` lists `--require-push` in the environment launching the client. Run `eng list --json` there to verify which archive is selected. If multiple workspaces match a project, name the intended workspace in your request.

## Use the server with another MCP client

A client that supports local stdio MCP servers can start the same Python program directly. Point it to the installed Engramma program directory. The client must be able to find `eng` on its PATH. For clients that accept an `mcpServers` configuration, replace the example path below.

```json
{
  "mcpServers": {
    "engramma": {
      "command": "python3",
      "args": ["/absolute/path/to/engramma-cli/plugins/engramma/server/engramma.py"]
    }
  }
}
```

The server exposes the tools above immediately. Close the client or disable its server entry to stop it.
