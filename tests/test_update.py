import gzip
import hashlib
import importlib.util
import io
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location("update", Path(__file__).resolve().parents[1] / "lib/update.py")
update = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(update)


class Updates(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name) / "program"
        self.root.mkdir()
        self.current = "0.1.0-beta.1"
        self.next = "0.1.0-beta.2"
        self.bad_checksum = False
        versions = patch.object(update, "release_versions", return_value=[self.current, self.next])
        downloads = patch.object(update, "urlopen", side_effect=self.download)
        versions.start()
        downloads.start()
        self.addCleanup(versions.stop)
        self.addCleanup(downloads.stop)
        update.unpack(self.current, self.root)

    def download(self, url, timeout):
        version = url.split("/")[-2][1:]
        filename = f"engramma-{version}.tar.gz"
        data = io.BytesIO()
        with gzip.GzipFile(fileobj=data, mode="wb", mtime=0) as compressed:
            with tarfile.open(fileobj=compressed, mode="w") as archive:
                for name, content in (("VERSION", version), ("CHANGELOG.md", f"## {version} (test)\nRelease notes")):
                    encoded = content.encode()
                    member = tarfile.TarInfo(f"engramma-{version}/{name}")
                    member.size = len(encoded)
                    archive.addfile(member, io.BytesIO(encoded))
        payload = data.getvalue()
        if url.endswith("SHA256SUMS"):
            digest = "0" * 64 if self.bad_checksum else hashlib.sha256(payload).hexdigest()
            return io.BytesIO(f"{digest}  {filename}\n".encode())
        return io.BytesIO(payload)

    def test_package_switch_keeps_original(self):
        update.update(self.root)
        self.assertEqual((self.root / "VERSION").read_text(), self.next)
        backups = list(self.root.parent.glob("engramma-*/program/VERSION"))
        self.assertEqual([f.read_text() for f in backups], [self.current])

    def test_release_notes_drop_links_and_repeats(self):
        section = (
            "[0.1.0-beta.2](https://example.com/compare) (2026-12-18)\n\n### Features\n\n"
            "* add menus ([#41](https://example.com/41)) ([1f323ea](https://example.com/c))\n"
            "* fix stale list ([b273c82](https://example.com/c)), closes [#27](https://example.com/27)\n"
            "* add menus ([#41](https://example.com/41)) ([abcdef0](https://example.com/c))\n"
        )
        self.assertEqual(update.release_notes(section, 80), [
            "", "  0.1.0-beta.2 · 2026-12-18", "    Features",
            "      • add menus (#41)", "      • fix stale list (closes #27)",
        ])

    def test_modified_installation_survives(self):
        (self.root / "CHANGELOG.md").write_text("local edit")
        with self.assertRaisesRegex(ValueError, "local changes"):
            update.update(self.root)
        self.assertEqual((self.root / "CHANGELOG.md").read_text(), "local edit")

    def test_bad_checksum_leaves_old_program(self):
        self.bad_checksum = True
        with self.assertRaisesRegex(ValueError, "checksum mismatch"):
            update.update(self.root)
        self.assertEqual((self.root / "VERSION").read_text(), self.current)
