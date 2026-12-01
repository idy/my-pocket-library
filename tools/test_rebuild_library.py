import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parent


class RebuildLibraryTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.source = self.root / "source"
        self.output = self.root / "library"
        self.source.mkdir()

    def add(self, name, data=None):
        path = self.source / name
        path.parent.mkdir(parents=True, exist_ok=True)
        if data is None:
            data = "/Type /Pages /Count 4" if path.suffix.lower() == ".pdf" else name
        path.write_text(data, encoding="utf-8")

    def run_rebuild(self, *options, check=True):
        return subprocess.run(
            [sys.executable, TOOLS / "rebuild-library.py", self.source, self.output, *options],
            capture_output=True, text=True, check=check,
        )

    def verify_library(self):
        result = subprocess.run(
            [sys.executable, TOOLS / "check-library.py", self.output, "--strict"],
            env={**os.environ, "PATH": ""}, capture_output=True, text=True,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        report = json.loads((self.output / ".shelf-rebuild.json").read_text(encoding="utf-8"))
        for item in report["items"]:
            for name, origin in item["files"].items():
                self.assertEqual(
                    (self.output / item["path"] / name).read_bytes(),
                    (self.source / origin).read_bytes(),
                )
        return report

    def test_rebuilds_mixed_tree_without_losing_nested_items(self):
        for name in (
            "loose.mp3", "Clips/episode.mp4", "Clips/worksheet.pdf", "Clips/notes.pdf",
            "Clips/episode.mp3", "Clips/episode.srt", "Clips/Nested/other.mp4",
            "Pictures/1.jpg", "Pictures/02.jpg", "Pictures/10.png", "Pictures/p003 Sound.mp3",
            "Pictures/book.json",
        ):
            self.add(name, '{"title":"My pictures"}' if name.endswith(".json") else None)
        self.run_rebuild()
        report = self.verify_library()
        self.assertEqual(report["counts"], {"book": 3, "album": 2, "video": 2})
        self.assertIn("Clips/episode.srt", report["skipped"])
        self.assertEqual(
            json.loads((self.output / "Pictures/book.json").read_text(encoding="utf-8")),
            {"title": "My pictures"},
        )
        self.assertTrue((self.output / "Pictures/003.png").is_file())
        self.assertTrue((self.output / "Pictures/p003 Sound.mp3").is_file())

    def test_pairs_close_titles_and_months_without_guessing_page_numbers(self):
        for name in (
            "Series/Level A/PDF/Cat.pdf", "Series/Level A/001-CAT.mp3",
            "Series/Level A/PDF/Dog.pdf", "Series/Level B/001-Dog.mp3",
            "Series/Level A/PDF/Bee.pdf", "Series/Level A/002-Bee.mp3", "Series/Level A/003-Bee.mp3",
            "Monthly/Books/1月.pdf", "Monthly/Audio/Book 1 January/Disc/p001.mp3",
            "Monthly/Audio/Book 1 January/Disc/Track02.mp3",
        ):
            self.add(name)
        self.run_rebuild()
        report = self.verify_library()
        self.assertEqual(report["paired"], {
            "Series/Level A/PDF/Cat.pdf": ["Series/Level A/001-CAT.mp3"],
            "Monthly/Books/1月.pdf": [
                "Monthly/Audio/Book 1 January/Disc/Track02.mp3",
                "Monthly/Audio/Book 1 January/Disc/p001.mp3",
            ],
        })
        january = next(item for item in report["items"] if "Track p001.mp3" in item["files"])
        self.assertEqual(january["kind"], "book")

    def test_hints_reassign_files_and_dry_run_does_not_create_library(self):
        for name in ("PDF/My book.pdf", "Audio/One.mp3", "Audio/Two.mp3", "Archive/old.mp3"):
            self.add(name)
        self.add("hints.json", json.dumps({
            "ignore": ["Archive/*"],
            "items": [{
                "path": "Books/My book",
                "files": {"book.pdf": "PDF/My book.pdf", "p002.mp3": "Audio/Two.mp3"},
                "metadata": {"title": "My book", "auto_turn": True},
            }],
        }))
        hint = self.source / "hints.json"
        preview = self.root / "plan.json"
        self.run_rebuild("--hints", hint, "--dry-run", "--report", preview)
        self.assertTrue(preview.is_file())
        self.assertFalse(self.output.exists())
        self.run_rebuild("--hints", hint)
        report = self.verify_library()
        self.assertEqual(report, json.loads(preview.read_text(encoding="utf-8")))
        self.assertEqual(report["counts"], {"book": 1, "album": 1})
        self.assertEqual(report["skipped"], {"Archive/old.mp3": "ignored by hint"})
        self.assertTrue((self.output / "Books/My book/p002.mp3").exists())
        self.assertNotEqual(self.run_rebuild(check=False).returncode, 0)

    def test_rejects_hint_that_would_hide_a_subfolder(self):
        self.add("song.mp3")
        hint = self.root / "hint.json"
        hint.write_text(json.dumps({
            "items": [
                {"path": "Songs", "files": {"song.mp3": "song.mp3"}},
                {"path": "Songs/Child", "files": {"song.mp3": "song.mp3"}},
            ],
        }), encoding="utf-8")
        result = self.run_rebuild("--hints", hint, check=False)
        self.assertIn("conflicting hint destination", result.stderr)
        self.assertFalse(self.output.exists())
