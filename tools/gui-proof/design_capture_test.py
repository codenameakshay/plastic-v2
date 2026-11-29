"""Test the capture index and the two-surface invisible mini run."""

import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import zlib

import design_capture as capture


class GuardTests(unittest.TestCase):
    def setUp(self):
        self.sample = {"frontmost_pid": 17, "desktop_level": -100,
                       "visible": [], "windows": [{"pid": 30, "window": 42, "layer": -101}]}

    def check(self, activations=()):
        capture.check_guard(self.sample, 17, set(activations), 30, 42)

    def test_accepts_only_the_expected_hidden_window(self):
        self.check([17])
        self.sample["windows"][0]["window"] = 43
        with self.assertRaisesRegex(RuntimeError, "not at the invisible proof level"):
            self.check()

    def test_rejects_proof_window_at_desktop_level(self):
        self.sample["visible"].append({"pid": 31, "window": 44, "layer": -100})
        with self.assertRaisesRegex(RuntimeError, "at or above"):
            self.check()

    def test_rejects_a_focus_change_even_if_the_original_app_returns(self):
        with self.assertRaisesRegex(RuntimeError, "frontmost app changed"):
            self.check([25, 17])
        self.sample["frontmost_pid"] = 28
        with self.assertRaisesRegex(RuntimeError, "frontmost app changed"):
            self.check()


def assert_mini_files(test, out):
    expected = {
        "dashboard-empty-library-1x.png": ("Dashboard", "Empty library", 1),
        "dashboard-empty-library-2x.png": ("Dashboard", "Empty library", 2),
        "editor-main-window-1x.png": ("Editor", "Main window", 1),
        "editor-main-window-2x.png": ("Editor", "Main window", 2),
    }
    test.assertEqual({p.name for p in out.iterdir()}, set(expected) | {"index.md", "capture.json"})
    receipt = json.loads((out / "capture.json").read_text())
    test.assertTrue(receipt["complete"])
    test.assertEqual(receipt["mode"], "mini")
    test.assertEqual(len(receipt["captures"]), 4)
    test.assertEqual({r["file"]: (r["surface"], r["state"], r["scale"]) for r in receipt["captures"]}, expected)
    rows = [row for row in (out / "index.md").read_text().splitlines() if ".png" in row]
    test.assertEqual(len(rows), 4)
    for file, (surface, state, scale) in expected.items():
        width, height = capture.png_size(out / file)
        test.assertIn(f"| {surface} | {state} | {scale}x | [{file}]({file}) | {width} × {height} |", rows)
    for record in receipt["captures"]:
        test.assertEqual(tuple(record["pixels"]), capture.png_size(out / record["file"]))
    for stem in ("dashboard-empty-library", "editor-main-window"):
        one = capture.png_size(out / f"{stem}-1x.png")
        two = capture.png_size(out / f"{stem}-2x.png")
        test.assertEqual(tuple(2 * size for size in one), two)
    return receipt


def solid_png(width, height, shade):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress((b"\0" + bytes([shade]) * width) * height)) + chunk(b"IEND", b""))


class HeadlessMiniRun(unittest.TestCase):
    def test_index_and_file_set(self):
        scratch = capture.proof.ROOT / ".local/design-9"
        scratch.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="mini-output-test-", dir=scratch) as path:
            path = Path(path)
            out = capture.prepare_output(path / "out", path.resolve())
            atlas = capture.Capture(out, path, "drive", "guard", 17)
            atlas.pid = 30
            shade = 0

            def run_tool(tool, action, *args, **kwargs):
                nonlocal shade
                if (tool, action) == ("drive", "bounds"):
                    return "0 0 3 2 42\n"
                if (tool, action) == ("drive", "shot-independent"):
                    shade += 1
                    args[1].write_bytes(solid_png(6, 4, shade))
                    return "42\n"
                if (tool, action) == ("/usr/bin/sips", "-z"):
                    args[-1].write_bytes(solid_png(int(args[1]), int(args[0]), shade))
                    return ""
                raise AssertionError((tool, action))

            with (patch.object(capture.proof, "ROOT", path), patch.object(capture.proof, "run", run_tool),
                  patch.object(capture.proof, "require_free_space"), patch.object(atlas, "sample"),
                  patch.object(atlas, "design"), patch.object(atlas, "targets"), patch.object(atlas, "wait")):
                capture.dashboard_and_editor(atlas, mini=True)
            atlas.write_result("headless-test", mini=True, complete=True)
            assert_mini_files(self, out)


@unittest.skipUnless(os.environ.get("PLASTIC_DESIGN_TEST_GUI") == "1",
                     "opt in to the invisible two-surface run")
class MiniRun(unittest.TestCase):
    def test_index_file_set_and_invisibility(self):
        root = capture.review_root()
        root.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="mini-test-", dir=root) as path:
            out = Path(path)
            subprocess.run([sys.executable, "-B", capture.__file__, out, "--mini"], check=True, timeout=3600)
            receipt = assert_mini_files(self, out)
            self.assertNotEqual(hashlib.sha256((out / "dashboard-empty-library-2x.png").read_bytes()).digest(),
                                hashlib.sha256((out / "editor-main-window-2x.png").read_bytes()).digest())
            checks = receipt["checks"]
            self.assertEqual(len({check["frontmost_pid"] for check in checks}), 1)
            self.assertTrue(all(not check["visible"] for check in checks))
            self.assertEqual([check["phase"] for check in checks if "/" in check["phase"]],
                             ["before Dashboard / Empty library", "after Dashboard / Empty library",
                              "before Editor / Main window", "after Editor / Main window"])
            for check in checks:
                capture.check_guard(check, checks[0]["frontmost_pid"], set(check["activations"]))


if __name__ == "__main__":
    unittest.main()
