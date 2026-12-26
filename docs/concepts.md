# Concepts

| Term | Meaning |
|---|---|
| **Program** | The `eng` command, also available as `engramma`. |
| **Archive** | Your private Git repository with `engramma.toml`, `workspaces/`, `shared/`, and `skills/`. |
| **Workspace** | A group of repositories and their shared project context. Its archive entry lives in `workspaces/<name>/`. Each computer can place the workspace in a different directory. |
| **Repository** | A team Git checkout listed in the `workspace.toml` of a workspace. |
| **Shared files** | Workstation settings, general agent instructions, skills, and tools that follow you on every computer. Use `shared` as a target for `check`, `sync`, and `save`. |
| **Link** | A symbolic link from the workstation to the archive. Editing a linked file edits the archive copy. |
| **Merged settings file** | A local JSON copy that Engramma merges with the archive in both directions by key. Useful for programs that rewrite settings files. |
| **Memory key** | Engramma’s directory key for Claude memory, derived from the project path with non-alphanumeric characters replaced by hyphens. |
| **Integration** | A tool declared under `[integrations]` in `engramma.toml`, such as boost or repomix. |

## From archive to workstation

```mermaid
flowchart LR
    subgraph Archive["Private Git archive"]
        G["shared/"]
        S["skills/"]
        W["workspaces/STUDIO/"]
    end
    G --> H["Workstation settings"]
    S --> K["Agent skills"]
    W --> F["Workspace instructions and notes"]
    W --> R["Personal repository files"]
    W --> M["Claude Code memory"]
```

See the [archive format](archive-format.md) for paths and [Agents](agents.md) for what reads them.

## A workspace sync

1. Receive the archive with a fast-forward update and validate project destinations.
2. Clone or fetch selected repositories in parallel, three at a time by default.
3. Link workspace and project context. Align clean checkouts that can be updated safely.
4. Commit workspace context in the private archive and attempt to push its branch.

`eng sync` covers the shared files and every workspace on this computer. `eng sync shared` covers the shared files alone. Files already linked to the archive can reflect newly received changes as soon as the archive is updated.

## What Engramma protects

- `eng` and `eng check --local` read local data only. `eng check` and the sync plan also fetch Git references. None of them changes branches or files.
- Remotes and overlapping destinations are checked before project jobs start. Overlapping destinations stop the sync. A checkout that points to another remote is skipped and reported. A detached checkout stays on its commit. A branch with local work is preserved.
- When a local copy differs from the archive, Engramma reports the conflict. Memory adoption verifies a backup before replacing the directory with a link.
- Engramma excludes personal project files through Git’s local excludes and protects files already tracked by the team.
