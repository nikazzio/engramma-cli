import importlib.util
import tempfile
import unittest
from pathlib import Path

MODULE_PATH = Path(__file__).resolve().parents[1] / "lib" / "context_lint.py"
SPEC = importlib.util.spec_from_file_location("context_lint", MODULE_PATH)
LINT = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(LINT)


class ContextLintTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.global_dir = self.root / "archive" / "global"
        self.ws_notes = self.root / "archive" / "workspaces" / "demo"
        self.ws_dir = self.root / "workspace" / "demo"
        self.repo_api = self.ws_dir / "api"
        for directory in (
            self.global_dir / "claude",
            self.ws_notes / ".claude",
            self.ws_notes / "docs",
            self.ws_notes / "memory" / "_workspace",
            self.ws_notes / "memory" / "api",
            self.repo_api / "docs",
        ):
            directory.mkdir(parents=True, exist_ok=True)

    def tearDown(self):
        self.tmp.cleanup()

    def test_instruction_budget_counts_imported_notes_for_claude_only(self):
        note = self.ws_notes / "repo-notes" / "api.md"
        note.parent.mkdir(parents=True)
        note.write_text("n" * 2000, encoding="utf-8")
        (self.repo_api / "AGENTS.md").write_text("# Team\n", encoding="utf-8")
        (self.repo_api / "CLAUDE.local.md").write_text(f"@AGENTS.md\n@{note}\n", encoding="utf-8")
        findings = LINT.check_instruction_budgets(
            self.global_dir, self.ws_notes, self.ws_dir, [("api", self.repo_api)],
            ["claude", "codex"], {"claude": 1500, "codex": 1500},
        )
        self.assertEqual([f["message"].split()[1] for f in findings], ["claude"])

    def test_flags_memory_md_over_200_lines_or_25kb(self):
        (self.ws_notes / "memory" / "_workspace" / "MEMORY.md").write_text(
            "\n".join(f"- entry {i}" for i in range(205)) + "\n",
            encoding="utf-8",
        )
        (self.ws_notes / "memory" / "api" / "MEMORY.md").write_text(
            "x" * (26 * 1024),
            encoding="utf-8",
        )

        findings = LINT.check_memory_budgets(self.ws_notes)
        self.assertEqual(len(findings), 2)
        self.assertIn("memory/_workspace/MEMORY.md", findings[0]["message"])
        self.assertIn("205 lines", findings[0]["message"])
        self.assertIn("memory/api/MEMORY.md", findings[1]["message"])
        self.assertIn("26 KB", findings[1]["message"])

        only_api = LINT.check_memory_budgets(self.ws_notes, requested_repo="api")
        self.assertEqual(len(only_api), 1)
        self.assertIn("memory/api/MEMORY.md", only_api[0]["message"])

    def test_flags_combined_instruction_budget_per_enabled_agent(self):
        (self.global_dir / "claude" / "CLAUDE.md").write_text("g" * 12000, encoding="utf-8")
        (self.ws_notes / "AGENTS.md").write_text("w" * 10000, encoding="utf-8")
        (self.repo_api / "AGENTS.md").write_text("r" * 15000, encoding="utf-8")

        findings = LINT.check_instruction_budgets(
            self.global_dir,
            self.ws_notes,
            self.ws_dir,
            [("api", self.repo_api)],
            agents=["claude", "codex"],
            budgets={"claude": 32768, "codex": 65536},
        )
        self.assertEqual(len(findings), 1)
        self.assertEqual(findings[0]["code"], "instruction_budget")
        self.assertIn("combined claude instructions for api", findings[0]["message"])

    def test_detects_broken_imports_and_docs_refs_outside_code_fences(self):
        (self.ws_notes / "docs" / "existing.md").write_text("ok\n", encoding="utf-8")
        (self.repo_api / "AGENTS.md").write_text(
            "\n".join([
                "@docs/missing-import.md",
                "@docs/existing.md",
                "See [guide](docs/missing-guide.md) and `docs/missing-inline.md`.",
                "Ping @maintainer for review.",
                "```markdown",
                "@docs/inside-fence.md",
                "`docs/also-inside-fence.md`",
                "```",
            ]) + "\n",
            encoding="utf-8",
        )
        (self.ws_dir / "docs").symlink_to(self.ws_notes / "docs")

        findings = LINT.check_broken_references(
            self.ws_notes,
            self.ws_dir,
            [("api", self.repo_api)],
            home_dir=self.root,
        )
        messages = [item["message"] for item in findings]
        self.assertEqual(len(messages), 3)
        self.assertTrue(any("docs/missing-import.md" in m for m in messages))
        self.assertTrue(any("docs/missing-guide.md" in m for m in messages))
        self.assertTrue(any("docs/missing-inline.md" in m for m in messages))
        self.assertFalse(any("existing.md" in m for m in messages))
        self.assertFalse(any("inside-fence" in m for m in messages))

    def test_flags_agents_md_and_claude_coexistence_unless_imported(self):
        (self.repo_api / "AGENTS.md").write_text("# Team rules\n", encoding="utf-8")
        (self.repo_api / "CLAUDE.md").write_text("# Different rules\n", encoding="utf-8")
        (self.repo_api / "CLAUDE.local.md").write_text("# Local notes\n", encoding="utf-8")

        findings = LINT.check_precedence_conflicts([("api", self.repo_api)], agents=["claude"])
        self.assertEqual(len(findings), 2)
        self.assertIn("both AGENTS.md and CLAUDE.md exist", findings[0]["message"])
        self.assertIn("AGENTS.md and CLAUDE.local.md coexist", findings[1]["message"])

        (self.repo_api / "CLAUDE.md").write_text("@AGENTS.md\n", encoding="utf-8")
        (self.repo_api / "CLAUDE.local.md").unlink()
        self.assertEqual(
            LINT.check_precedence_conflicts([("api", self.repo_api)], agents=["claude"]),
            [],
        )


if __name__ == "__main__":
    unittest.main()
