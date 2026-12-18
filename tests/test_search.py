"""Unit tests for cross-workspace archive search and safe context reading."""

import importlib.util
from pathlib import Path
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("search", ROOT / "lib/search.py")
SEARCH = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(SEARCH)


class SearchTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.archive = Path(self.tmp.name)
        files = {
            "global/AGENTS.md": "Always verify staging releases.\n",
            "workspaces/lib/AGENTS.md": "Shared library used by client workspace.\n",
            "workspaces/lib/docs/architecture.md": "Release cadence: weekly.\n",
            "workspaces/client/AGENTS.md": "Depends on lib for authentication.\n",
            "workspaces/client/repo-notes/api.md": "Client API release checklist.\n",
            "workspaces/client/memory/api/MEMORY.md": "Release blocker resolved on Tuesday.\n",
            "workspaces/client/repos.txt": "api git@example.org:team/api.git\n",
        }
        for rel, content in files.items():
            path = self.archive / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content, encoding="utf-8")

    def test_searches_across_all_workspaces_and_scopes(self):
        report = SEARCH.search_archive(self.archive, "release")
        self.assertEqual(report["format"], "engramma.search")
        self.assertEqual(report["version"], 1)
        self.assertFalse(report["truncated"])
        paths = {item["path"] for item in report["matches"]}
        self.assertEqual(paths, {
            "global/AGENTS.md",
            "workspaces/lib/docs/architecture.md",
            "workspaces/client/repo-notes/api.md",
            "workspaces/client/memory/api/MEMORY.md",
        })

    def test_filters_by_workspace_and_scope(self):
        only_client = SEARCH.search_archive(self.archive, "release", workspace="client")
        self.assertTrue(all(item["workspace"] == "client" for item in only_client["matches"]))
        self.assertEqual(len(only_client["matches"]), 2)

        only_memory = SEARCH.search_archive(self.archive, "release", scope="memory")
        self.assertEqual([item["path"] for item in only_memory["matches"]], [
            "workspaces/client/memory/api/MEMORY.md",
        ])

    def test_enforces_limit_and_skips_external_symlinks(self):
        outside = Path(self.tmp.name).parent / "engramma-outside-test.txt"
        outside.write_text("release secret outside archive\n", encoding="utf-8")
        self.addCleanup(lambda: outside.unlink(missing_ok=True))
        (self.archive / "workspaces/lib/docs/escape.md").symlink_to(outside)

        report = SEARCH.search_archive(self.archive, "release", limit=2)
        self.assertTrue(report["truncated"])
        self.assertEqual(len(report["matches"]), 2)
        self.assertTrue(all("escape.md" not in item["path"] for item in report["matches"]))

    def test_reads_allowed_context_files_and_rejects_traversal(self):
        self.assertIn("Client API release checklist.",
                      SEARCH.read_context_file(self.archive, "workspaces/client/repo-notes/api.md"))
        self.assertIn("Always verify staging releases.",
                      SEARCH.read_context_file(self.archive, "global/AGENTS.md"))

        for bad in (
            "../etc/passwd",
            "/etc/passwd",
            "workspaces/client/docs/../repo-notes/api.md",
            "workspaces/client/repos.txt",
            "global/claude/settings.json",
        ):
            with self.subTest(bad=bad):
                with self.assertRaises(ValueError):
                    SEARCH.read_context_file(self.archive, bad)

    def test_links_inside_the_archive_cannot_expose_excluded_files(self):
        settings = self.archive / "global/claude/settings.json"
        settings.parent.mkdir(parents=True)
        settings.write_text('{"release": "hidden"}', encoding="utf-8")
        leak = self.archive / "workspaces/leak"
        leak.mkdir()
        (leak / "AGENTS.md").symlink_to(settings)
        (leak / "docs").symlink_to(settings.parent)

        report = SEARCH.search_archive(self.archive, "hidden")
        self.assertEqual(report["matches"], [])
        for path in ("workspaces/leak/AGENTS.md", "workspaces/leak/docs/settings.json"):
            with self.subTest(path=path):
                with self.assertRaises((ValueError, FileNotFoundError)):
                    SEARCH.read_context_file(self.archive, path)

    def test_read_truncates_large_files(self):
        big = self.archive / "workspaces/lib/docs/big.md"
        big.write_text("x" * 1000, encoding="utf-8")
        content = SEARCH.read_context_file(self.archive, "workspaces/lib/docs/big.md", max_bytes=300)
        self.assertIn("[truncated at 300 bytes]", content)


if __name__ == "__main__":
    unittest.main()
