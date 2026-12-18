"""Context budget and instruction linter for `eng check`.

Inspects a workspace's memory files, combined agent instruction sizes, local
@import / docs/ references, and AGENTS.md / CLAUDE.md coexistence.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
from pathlib import Path

MEMORY_MAX_LINES = 200
MEMORY_MAX_BYTES = 25 * 1024
DEFAULT_BUDGET_BYTES = 32 * 1024

AT_IMPORT_RE = re.compile(r"^@([^\s`\'\"<>()]+)$")
MD_LINK_RE = re.compile(r"\[[^\]]+\]\(([^)#?\s]+)\)")
INLINE_DOCS_RE = re.compile(r"`((?:\./)?docs/[^`\s]+)`")
TEMPLATE_CHARS = set("$*{}<>")
FILE_EXTENSIONS = (".md", ".txt", ".json", ".yaml", ".yml", ".toml", ".sh", ".py")


def format_size(num_bytes: int) -> str:
    if num_bytes < 1024:
        return f"{num_bytes} bytes"
    if num_bytes % 1024 == 0:
        return f"{num_bytes // 1024} KB"
    return f"{num_bytes / 1024:.1f} KB"


def _safe_read_bytes(path: Path) -> bytes | None:
    try:
        if not path.is_file():
            return None
        return path.read_bytes()
    except OSError:
        return None


def _file_size_dedup(paths: list[Path], seen: set[Path]) -> int:
    total = 0
    for candidate in paths:
        if not candidate.is_file():
            continue
        try:
            real = candidate.resolve(strict=True)
        except OSError:
            continue
        if real in seen:
            continue
        seen.add(real)
        try:
            total += real.stat().st_size
        except OSError:
            continue
    return total


def _with_imports(paths: list[Path], agent: str) -> list[Path]:
    """Add the files that @path lines import, as the agent loads them too.

    Claude Code follows relative, ~/ and absolute imports up to four hops;
    Copilot CLI only relative ones. Codex does not resolve imports.
    """
    if agent == "codex":
        return list(paths)
    result: list[Path] = []
    queue = [(path, 0) for path in paths]
    while queue:
        path, depth = queue.pop(0)
        result.append(path)
        if depth >= 4:
            continue
        raw = _safe_read_bytes(path)
        if raw is None:
            continue
        for _, line in _iter_non_code_lines(raw.decode("utf-8", errors="replace")):
            match = AT_IMPORT_RE.match(line.strip())
            if not match or not _looks_like_import_path(match.group(1)):
                continue
            target = match.group(1)
            if target.startswith("~/") or os.path.isabs(target):
                if agent != "claude":
                    continue
                imported = Path(os.path.expanduser(target))
            else:
                imported = path.parent / target
            if imported.is_file():
                queue.append((imported, depth + 1))
    return result


def _iter_non_code_lines(text: str):
    in_fence = False
    fence_marker = ""
    for lineno, line in enumerate(text.splitlines(), start=1):
        stripped = line.lstrip()
        if stripped.startswith("```") or stripped.startswith("~~~"):
            marker = stripped[:3]
            if not in_fence:
                in_fence = True
                fence_marker = marker
            elif stripped.startswith(fence_marker):
                in_fence = False
                fence_marker = ""
            continue
        if not in_fence:
            yield lineno, line


def _looks_like_import_path(target: str) -> bool:
    if any(ch in TEMPLATE_CHARS for ch in target):
        return False
    if target.startswith(("./", "../", "~/")):
        return True
    if "/" in target:
        return True
    return target.lower().endswith(FILE_EXTENSIONS)


def _imports_agents_md(path: Path) -> bool:
    raw = _safe_read_bytes(path)
    if raw is None:
        return False
    text = raw.decode("utf-8", errors="replace")
    for _, line in _iter_non_code_lines(text):
        match = AT_IMPORT_RE.match(line.strip())
        if match and match.group(1) in ("AGENTS.md", "./AGENTS.md"):
            return True
    return False


def _target_exists(target: str, base_dirs: list[Path], home_dir: Path) -> bool:
    cleaned = target.split("#", 1)[0].split("?", 1)[0]
    if not cleaned:
        return True
    if cleaned.startswith("~/"):
        return (home_dir / cleaned[2:]).exists()
    if os.path.isabs(cleaned):
        return Path(cleaned).exists()
    for base in base_dirs:
        if (base / cleaned).exists():
            return True
    return False


def check_memory_budgets(
    workspace_notes_dir: Path,
    requested_repo: str | None = None,
) -> list[dict]:
    findings: list[dict] = []
    memory_root = workspace_notes_dir / "memory"
    if not memory_root.is_dir():
        return findings

    if requested_repo:
        scopes = [requested_repo]
    else:
        scopes = sorted(
            entry.name for entry in memory_root.iterdir()
            if entry.is_dir() and not entry.is_symlink()
        )

    for scope in scopes:
        memory_file = memory_root / scope / "MEMORY.md"
        if memory_file.is_symlink() or not memory_file.is_file():
            continue
        raw = _safe_read_bytes(memory_file)
        if raw is None:
            continue
        size = len(raw)
        lines = len(raw.decode("utf-8", errors="replace").splitlines())
        if lines <= MEMORY_MAX_LINES and size <= MEMORY_MAX_BYTES:
            continue
        rel = f"memory/{scope}/MEMORY.md"
        findings.append({
            "code": "memory_budget",
            "message": (
                f"{rel}: {lines} lines ({format_size(size)}), "
                f"over Claude Code's startup limit ({MEMORY_MAX_LINES} lines / 25 KB)"
            ),
            "suggestion": (
                f"move details into topic files under memory/{scope}/ "
                f"and keep MEMORY.md under {MEMORY_MAX_LINES} lines and 25 KB"
            ),
        })
    return findings


def _global_instruction_paths(
    global_dir: Path,
    agent: str,
    codex_home: Path | None = None,
) -> list[Path]:
    if agent == "claude":
        for candidate in (global_dir / "claude" / "CLAUDE.md", global_dir / "AGENTS.md"):
            if candidate.is_file():
                return [candidate]
        return []
    if agent == "codex":
        candidates = []
        if codex_home is not None:
            candidates.append(codex_home / "AGENTS.md")
        candidates.extend((global_dir / "AGENTS.md", global_dir / "claude" / "CLAUDE.md"))
        for candidate in candidates:
            if candidate.is_file():
                return [candidate]
        return []
    for candidate in (global_dir / "AGENTS.md", global_dir / "claude" / "CLAUDE.md"):
        if candidate.is_file():
            return [candidate]
    return []


def _workspace_instruction_paths(workspace_notes_dir: Path, workspace_dir: Path) -> list[Path]:
    candidates = [
        workspace_notes_dir / "AGENTS.md",
        workspace_notes_dir / ".claude" / "CLAUDE.md",
        workspace_dir / "AGENTS.md",
        workspace_dir / "CLAUDE.md",
    ]
    return [path for path in candidates if path.is_file()]


def _repo_instruction_paths(repo_dir: Path, agent: str) -> list[Path]:
    if agent == "codex":
        for name in ("AGENTS.override.md", "AGENTS.md", "CLAUDE.md"):
            candidate = repo_dir / name
            if candidate.is_file():
                return [candidate]
        return []
    if agent == "copilot":
        candidates = [
            repo_dir / ".github" / "copilot-instructions.md",
            repo_dir / "AGENTS.md",
            repo_dir / "CLAUDE.md",
        ]
        return [path for path in candidates if path.is_file()]
    candidates = [
        repo_dir / "CLAUDE.md",
        repo_dir / "CLAUDE.local.md",
        repo_dir / "AGENTS.md",
    ]
    return [path for path in candidates if path.is_file()]


def check_instruction_budgets(
    global_dir: Path,
    workspace_notes_dir: Path,
    workspace_dir: Path,
    repos: list[tuple[str, Path]],
    agents: list[str],
    budgets: dict[str, int],
    codex_home: Path | None = None,
) -> list[dict]:
    findings: list[dict] = []
    for agent in agents:
        limit = budgets.get(agent, DEFAULT_BUDGET_BYTES)
        if limit <= 0:
            continue
        base_seen: set[Path] = set()
        global_bytes = _file_size_dedup(
            _with_imports(_global_instruction_paths(global_dir, agent, codex_home=codex_home), agent),
            base_seen,
        )
        workspace_bytes = _file_size_dedup(
            _with_imports(_workspace_instruction_paths(workspace_notes_dir, workspace_dir), agent),
            base_seen,
        )
        hint = (
            "move detailed guides into docs/ or raise project_doc_max_bytes in ~/.codex/config.toml"
            if agent == "codex"
            else "move detailed guides into docs/ and keep root instructions concise, or adjust context_budget_bytes in eng config"
        )
        if global_bytes + workspace_bytes > limit:
            total = global_bytes + workspace_bytes
            findings.append({
                "code": "instruction_budget",
                "message": (
                    f"combined {agent} instructions: {format_size(total)} "
                    f"(global {format_size(global_bytes)} + workspace {format_size(workspace_bytes)}), "
                    f"over {format_size(limit)}"
                ),
                "suggestion": hint,
            })
            continue
        for repo_name, repo_dir in repos:
            repo_seen = set(base_seen)
            repo_bytes = _file_size_dedup(_with_imports(_repo_instruction_paths(repo_dir, agent), agent), repo_seen)
            total = global_bytes + workspace_bytes + repo_bytes
            if total > limit:
                findings.append({
                    "code": "instruction_budget",
                    "message": (
                        f"combined {agent} instructions for {repo_name}: {format_size(total)} "
                        f"(global {format_size(global_bytes)} + workspace {format_size(workspace_bytes)} + repo {format_size(repo_bytes)}), "
                        f"over {format_size(limit)}"
                    ),
                    "suggestion": hint,
                })
    return findings


def check_broken_references(
    workspace_notes_dir: Path,
    workspace_dir: Path,
    repos: list[tuple[str, Path]],
    home_dir: Path | None = None,
) -> list[dict]:
    home = home_dir or Path.home()
    findings: list[dict] = []
    seen_files: set[Path] = set()

    targets: list[tuple[str, Path, list[Path]]] = []
    for rel, path in (
        ("workspace AGENTS.md", workspace_notes_dir / "AGENTS.md"),
        ("workspace .claude/CLAUDE.md", workspace_notes_dir / ".claude" / "CLAUDE.md"),
    ):
        targets.append((rel, path, [path.parent, workspace_notes_dir, workspace_dir]))

    for repo_name, repo_dir in repos:
        for filename in ("AGENTS.md", "CLAUDE.md", "CLAUDE.local.md"):
            path = repo_dir / filename
            targets.append((f"{repo_name}/{filename}", path, [repo_dir, workspace_dir]))

    for label, path, base_dirs in targets:
        if not path.is_file():
            continue
        try:
            real = path.resolve(strict=True)
        except OSError:
            continue
        if real in seen_files:
            continue
        seen_files.add(real)
        raw = _safe_read_bytes(real)
        if raw is None:
            continue
        text = raw.decode("utf-8", errors="replace")
        reported: set[tuple[int, str]] = set()
        for lineno, line in _iter_non_code_lines(text):
            stripped = line.strip()
            candidates: list[str] = []
            at_match = AT_IMPORT_RE.match(stripped)
            if at_match and _looks_like_import_path(at_match.group(1)):
                candidates.append(at_match.group(1))
            for link_match in MD_LINK_RE.finditer(line):
                ref = link_match.group(1)
                if ref.startswith(("docs/", "./docs/")) and not any(ch in TEMPLATE_CHARS for ch in ref):
                    candidates.append(ref)
            for inline_match in INLINE_DOCS_RE.finditer(line):
                ref = inline_match.group(1)
                if (
                    not ref.endswith("/")
                    and not any(ch in TEMPLATE_CHARS for ch in ref)
                    and ref.lower().endswith(FILE_EXTENSIONS)
                ):
                    candidates.append(ref)
            for ref in candidates:
                key = (lineno, ref)
                if key in reported:
                    continue
                if not _target_exists(ref, base_dirs, home):
                    reported.add(key)
                    findings.append({
                        "code": "broken_reference",
                        "message": f"{label}:{lineno}: broken reference '{ref}'",
                        "suggestion": f"create '{ref}' or update the reference in {label}",
                    })
    return findings


def check_precedence_conflicts(
    repos: list[tuple[str, Path]],
    agents: list[str],
) -> list[dict]:
    findings: list[dict] = []
    claude_enabled = "claude" in agents
    for repo_name, repo_dir in repos:
        agents_md = repo_dir / "AGENTS.md"
        claude_md = repo_dir / "CLAUDE.md"
        claude_local = repo_dir / "CLAUDE.local.md"
        if not agents_md.is_file():
            continue
        try:
            agents_real = agents_md.resolve(strict=True)
        except OSError:
            continue
        if claude_md.is_file():
            try:
                same_file = claude_md.resolve(strict=True) == agents_real
            except OSError:
                same_file = False
            if not same_file and not _imports_agents_md(claude_md):
                findings.append({
                    "code": "precedence_conflict",
                    "message": f"{repo_name}: both AGENTS.md and CLAUDE.md exist (agents may load different rules)",
                    "suggestion": "consolidate shared rules in AGENTS.md and reference @AGENTS.md from CLAUDE.md, or keep only one",
                })
        if claude_enabled and claude_local.is_file():
            try:
                same_file = claude_local.resolve(strict=True) == agents_real
            except OSError:
                same_file = False
            if not same_file and not _imports_agents_md(claude_local):
                findings.append({
                    "code": "precedence_conflict",
                    "message": f"{repo_name}: AGENTS.md and CLAUDE.local.md coexist (precedence depends on agent loading order)",
                    "suggestion": "add @AGENTS.md to CLAUDE.local.md: otherwise Claude Code does not read AGENTS.md",
                })
    return findings


def lint_workspace(
    global_dir: Path,
    workspace_notes_dir: Path,
    workspace_dir: Path,
    repos: list[tuple[str, Path]],
    agents: list[str],
    budgets: dict[str, int],
    requested_repo: str | None = None,
    codex_home: Path | None = None,
    home_dir: Path | None = None,
) -> list[dict]:
    findings: list[dict] = []
    if "claude" in agents:
        findings.extend(check_memory_budgets(workspace_notes_dir, requested_repo=requested_repo))
    findings.extend(
        check_instruction_budgets(
            global_dir,
            workspace_notes_dir,
            workspace_dir,
            repos,
            agents,
            budgets,
            codex_home=codex_home,
        )
    )
    findings.extend(
        check_broken_references(
            workspace_notes_dir,
            workspace_dir,
            repos,
            home_dir=home_dir,
        )
    )
    findings.extend(check_precedence_conflicts(repos, agents))
    return findings


def _parse_repo_specs(specs: list[str]) -> list[tuple[str, Path]]:
    repos: list[tuple[str, Path]] = []
    for spec in specs:
        if "=" not in spec:
            continue
        name, raw_path = spec.split("=", 1)
        path = Path(raw_path)
        if name and path.is_dir():
            repos.append((name, path))
    return repos


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Lint workspace context health.")
    parser.add_argument("--global-dir", required=True)
    parser.add_argument("--workspace-notes-dir", required=True)
    parser.add_argument("--workspace-dir", required=True)
    parser.add_argument("--agents", default="")
    parser.add_argument("--budget-bytes", type=int, default=DEFAULT_BUDGET_BYTES)
    parser.add_argument("--codex-max-bytes", type=int, default=0)
    parser.add_argument("--codex-home", default="")
    parser.add_argument("--requested-repo", default="")
    parser.add_argument("--repo", action="append", default=[])
    parser.add_argument("--json", action="store_true", dest="json_output")
    args = parser.parse_args(argv)

    agents = [a for a in args.agents.split(",") if a]
    budgets = {
        "claude": args.budget_bytes,
        "copilot": args.budget_bytes,
        "codex": args.codex_max_bytes if args.codex_max_bytes > 0 else DEFAULT_BUDGET_BYTES,
    }
    findings = lint_workspace(
        global_dir=Path(args.global_dir),
        workspace_notes_dir=Path(args.workspace_notes_dir),
        workspace_dir=Path(args.workspace_dir),
        repos=_parse_repo_specs(args.repo),
        agents=agents,
        budgets=budgets,
        requested_repo=args.requested_repo or None,
        codex_home=Path(args.codex_home) if args.codex_home else None,
    )
    if args.json_output:
        json.dump(findings, sys.stdout, ensure_ascii=False, indent=2)
        sys.stdout.write("\n")
    else:
        for item in findings:
            msg = item["message"].replace("\n", " ").replace("\x1f", " ")
            hint = item["suggestion"].replace("\n", " ").replace("\x1f", " ")
            sys.stdout.write(f"{msg}\x1f{hint}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
