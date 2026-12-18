import contextlib
import io
import json
import os
import runpy
import pathlib
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

MERGE = pathlib.Path(__file__).resolve().parent.parent / "lib" / "json_merge.py"


class MergeFiles(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.root = pathlib.Path(self.directory.name)

    def tearDown(self):
        self.directory.cleanup()

    def files(self, engramma, computer, base):
        paths = []
        for name, value in (("engramma", engramma), ("computer", computer), ("base", base)):
            path = self.root / f"{name}.json"
            path.write_text(json.dumps(value), encoding="utf-8")
            paths.append(path)
        return paths

    def merge(self, paths, mode, *choices):
        arguments = [sys.executable, "-I", str(MERGE), *map(str, paths), mode]
        for choice in choices:
            arguments += ["--choose", choice]
        return subprocess.run(arguments, capture_output=True, text=True, check=True).stdout

    @staticmethod
    def read(path):
        return json.loads(path.read_text(encoding="utf-8"))


class JsonMergeTest(MergeFiles):
    def test_choice_follows_the_key_not_the_position(self):
        # The user answered about "y" only; meanwhile "x" became a conflict too.
        paths = self.files({"x": 1, "y": 1}, {"x": 2, "y": 2}, {"x": 0, "y": 0})
        self.merge(paths, "run", "y=computer")
        engramma, computer, _ = map(self.read, paths)
        self.assertEqual(engramma, {"x": 1, "y": 2})
        self.assertEqual(computer, {"x": 2, "y": 2})

    def test_emptied_computer_file_does_not_empty_engramma(self):
        paths = self.files({"a": 1, "b": 2}, {}, {"a": 1, "b": 2})
        output = self.merge(paths, "run")
        engramma, computer, _ = map(self.read, paths)
        self.assertEqual(engramma, {"a": 1, "b": 2})
        self.assertEqual(computer, {"a": 1, "b": 2})
        self.assertIn("applied", output)

    def test_single_key_removed_on_computer_is_adopted(self):
        paths = self.files({"a": 1, "b": 2}, {"a": 1}, {"a": 1, "b": 2})
        self.merge(paths, "run")
        self.assertEqual(self.read(paths[0]), {"a": 1})

    def test_partial_publication_keeps_the_old_base_and_retries(self):
        paths = self.files({"archived": 1, "local": 0}, {"archived": 0, "local": 2}, {"archived": 0, "local": 0})
        original_replace = os.replace
        entry = runpy.run_path(str(MERGE))["main"]

        def fail_second_write(source, destination):
            if pathlib.Path(destination) == paths[1]:
                raise PermissionError(destination)
            original_replace(source, destination)

        output = io.StringIO()
        with patch("os.replace", side_effect=fail_second_write), contextlib.redirect_stdout(output):
            self.assertEqual(entry([*map(str, paths), "run"]), 1)

        self.assertIn("already updated: archive", output.getvalue())
        engramma, computer, base = map(self.read, paths)
        self.assertEqual(engramma, {"archived": 1, "local": 2})
        self.assertEqual(computer, {"archived": 0, "local": 2})
        self.assertEqual(base, {"archived": 0, "local": 0})
        self.assertEqual(list(self.root.glob(".engramma-merge.*")), [])

        self.merge(paths, "run")
        for path in paths:
            self.assertEqual(self.read(path), {"archived": 1, "local": 2})


class ExcludedHooksTest(MergeFiles):
    """Hooks of an integration that is off on this computer (--exclude-hooks)."""

    @staticmethod
    def hook(command):
        return {"type": "command", "command": command}

    def archive(self):
        return {
            "theme": "dark",
            "hooks": {
                "SessionStart": [
                    {"hooks": [self.hook("notify.sh")]},
                    {"matcher": "startup", "hooks": [self.hook("bash ~/.claude/hooks/other-agent-state.sh")]},
                ],
                "PreToolUse": [
                    {"matcher": "*", "hooks": [self.hook("~/.other/agent-hooks/hook.sh"), self.hook("guard.sh")]},
                ],
                "Stop": [{"hooks": [self.hook("~/.other/agent-hooks/hook.sh")]}],
            },
        }

    def visible(self):
        return {
            "theme": "dark",
            "hooks": {
                "SessionStart": [{"hooks": [self.hook("notify.sh")]}],
                "PreToolUse": [{"matcher": "*", "hooks": [self.hook("guard.sh")]}],
            },
        }

    def merge_excluding(self, paths):
        arguments = [sys.executable, "-I", str(MERGE), *map(str, paths), "run"]
        arguments += ["--exclude-hooks", "other-agent-state", "--exclude-hooks", "/.other/agent-hooks/"]
        return subprocess.run(arguments, capture_output=True, text=True, check=True).stdout

    def test_new_computer_gets_only_the_visible_hooks(self):
        paths = self.files(self.archive(), {}, {})
        paths[1].unlink()
        paths[2].unlink()
        self.merge_excluding(paths)
        engramma, computer, base = map(self.read, paths)
        self.assertEqual(engramma, self.archive())
        self.assertEqual(computer, self.visible())
        self.assertEqual(base, self.visible())

    def test_unchanged_visible_part_leaves_engramma_untouched(self):
        paths = self.files(self.archive(), self.visible(), self.visible())
        before = paths[0].read_bytes()
        output = self.merge_excluding(paths)
        self.assertEqual(output, "")
        self.assertEqual(paths[0].read_bytes(), before)

    def test_change_of_excluded_hooks_in_engramma_is_not_applied(self):
        archive = self.archive()
        archive["hooks"]["Stop"][0]["hooks"].append(self.hook("~/.other/agent-hooks/second.sh"))
        paths = self.files(archive, self.visible(), self.visible())
        self.assertEqual(self.merge_excluding(paths), "")
        self.assertEqual(self.read(paths[0]), archive)
        self.assertEqual(self.read(paths[1]), self.visible())

    def test_computer_change_keeps_the_excluded_hooks_in_engramma(self):
        computer = self.visible()
        computer["hooks"]["PreToolUse"][0]["hooks"].append(self.hook("lint.sh"))
        computer["theme"] = "auto"
        paths = self.files(self.archive(), computer, self.visible())
        self.merge_excluding(paths)
        expected = self.archive()
        expected["theme"] = "auto"
        expected["hooks"]["PreToolUse"][0]["hooks"] = [
            self.hook("~/.other/agent-hooks/hook.sh"), self.hook("guard.sh"), self.hook("lint.sh"),
        ]
        self.assertEqual(self.read(paths[0]), expected)
        self.assertEqual(self.read(paths[1]), computer)

    def test_removed_visible_hook_keeps_the_excluded_group_in_place(self):
        computer = self.visible()
        del computer["hooks"]["SessionStart"]
        paths = self.files(self.archive(), computer, self.visible())
        self.merge_excluding(paths)
        expected = self.archive()
        del expected["hooks"]["SessionStart"][0]
        self.assertEqual(self.read(paths[0]), expected)

    def test_excluded_hooks_already_on_the_computer_are_removed_there_only(self):
        paths = self.files(self.archive(), self.archive(), self.archive())
        output = self.merge_excluding(paths)
        self.assertIn("applied\thooks", output)
        self.assertEqual(self.read(paths[0]), self.archive())
        self.assertEqual(self.read(paths[1]), self.visible())

    def test_without_exclusions_hooks_merge_as_before(self):
        paths = self.files(self.archive(), self.visible(), self.archive())
        self.merge(paths, "run")
        self.assertEqual(self.read(paths[0]), self.visible())


class SessionStartHookTest(MergeFiles):
    """The session-start hook belongs to each computer and never travels."""

    HOOK = {"type": "command", "command": "[ ! -x ~/.local/bin/engramma ] || ~/.local/bin/engramma session-start"}

    def with_hook(self, settings, *, group=None):
        settings = json.loads(json.dumps(settings))
        settings.setdefault("hooks", {}).setdefault("SessionStart", []).append(group or {"hooks": [self.HOOK]})
        return settings

    def test_hook_added_on_the_computer_stays_out_of_engramma(self):
        shared = {"theme": "dark"}
        paths = self.files(shared, self.with_hook(shared), shared)
        self.assertEqual(self.merge(paths, "run"), "")
        self.assertEqual(self.read(paths[0]), shared)
        self.assertEqual(self.read(paths[1]), self.with_hook(shared))
        self.assertEqual(self.read(paths[2]), shared)

    def test_hook_in_engramma_does_not_reach_a_new_computer(self):
        archive = self.with_hook({"theme": "dark"})
        paths = self.files(archive, {}, {})
        paths[1].unlink()
        paths[2].unlink()
        self.merge(paths, "run")
        self.assertEqual(self.read(paths[0]), archive)
        self.assertEqual(self.read(paths[1]), {"theme": "dark"})

    def test_hook_removed_on_the_computer_stays_in_engramma(self):
        archive = self.with_hook({"theme": "dark"})
        paths = self.files(archive, {"theme": "dark"}, archive)
        self.assertEqual(self.merge(paths, "run"), "")
        self.assertEqual(self.read(paths[0]), archive)
        self.assertEqual(self.read(paths[1]), {"theme": "dark"})

    def test_shared_changes_keep_the_hook_of_each_side(self):
        guard = {"type": "command", "command": "guard.sh"}
        archive = self.with_hook({"theme": "dark"})
        computer = self.with_hook({"theme": "dark"}, group={"hooks": [guard, self.HOOK]})
        base = {"theme": "dark", "hooks": {"SessionStart": [{"hooks": [guard]}]}}
        paths = self.files(archive, computer, base)
        self.merge(paths, "run")
        engramma, merged = self.read(paths[0]), self.read(paths[1])
        # guard.sh was removed in engramma: the computer loses it and keeps its own hook.
        self.assertEqual(merged, self.with_hook({"theme": "dark"}))
        self.assertEqual(engramma, archive)

    def test_a_reset_file_with_only_the_hook_is_restored_from_engramma(self):
        shared = {"theme": "dark", "model": "opus"}
        paths = self.files(shared, self.with_hook({}), shared)
        self.merge(paths, "run")
        # Nothing shared was left on the computer: the archive fills it back.
        self.assertEqual(self.read(paths[0]), shared)
        self.assertEqual(self.read(paths[1]), self.with_hook(shared))

    def test_no_empty_hooks_section_is_left_behind(self):
        guard = {"hooks": [{"type": "command", "command": "guard.sh"}]}
        base = {"theme": "dark", "hooks": {"Stop": [guard]}}
        paths = self.files(base, {"theme": "dark"}, base)
        self.merge(paths, "run")
        self.assertEqual(self.read(paths[0]), {"theme": "dark"})
        self.assertEqual(self.read(paths[1]), {"theme": "dark"})


if __name__ == "__main__":
    unittest.main()


class SessionHookLock(unittest.TestCase):
    def test_the_hook_change_takes_the_lock_of_the_settings_merge(self):
        hook = runpy.run_path(str(MERGE.parent / "session_hook.py"))
        merge = runpy.run_path(str(MERGE))
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            settings, archive = root / "settings.json", root / "archive"
            base = merge["settings_base"](archive, root / "source.json", settings, root / "state")
            with patch.dict(os.environ, {"ENGRAMMA_MERGE_STATE": str(root / "state")}):
                with hook["merge_lock"](str(settings)):
                    self.assertTrue((base.parent / "lock").exists())
