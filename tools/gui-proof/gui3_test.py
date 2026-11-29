import copy
import json
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import gui2_project_copy
import gui3_steps
import run as proof


class Gui3SafetyTests(unittest.TestCase):
    def test_saved_code_matte_requires_only_the_expected_bound_cutout(self):
        with tempfile.TemporaryDirectory() as root:
            project = Path(root)
            media = project / "mattes" / "mask.mkv"
            media.parent.mkdir()
            media.write_bytes(b"test cutout")
            source = {"id": "clip", "media": "source", "end": 100}
            before = {"project": {"media": {"source": {}}, "tracks": [{"id": "video", "items": [source]}]}}
            after = copy.deepcopy(before)
            after["project"]["media"]["mask"] = {"path": "mattes/mask.mkv"}
            after["project"]["tracks"].insert(0, {"id": "cutout", "muted": True, "items": [{
                "media": "source", "look": {"matte": {"media": "mask"},
                 "matte_binding": {"clip": "clip", "from": 0, "to": 100}},
            }]})
            manifest = project / "project.json"
            manifest.write_text(json.dumps(before))
            with self.assertRaisesRegex(AssertionError, "expected one saved cutout track"):
                gui3_steps.saved_code_matte(project, before, source)
            manifest.write_text(json.dumps(after))
            self.assertEqual(gui3_steps.saved_code_matte(project, before, source), media.resolve())
            after["project"]["tracks"][1]["items"][0]["end"] += 1
            manifest.write_text(json.dumps(after))
            with self.assertRaisesRegex(AssertionError, "changed more than the bound cutout"):
                gui3_steps.saved_code_matte(project, before, source)

    def test_caption_samples_discard_a_stale_frame_after_the_seek_acknowledgement(self):
        def wait(painted):
            self.assertIsNone(painted())
            return painted()

        ui = SimpleNamespace(geometry=lambda: {"picture": [0, 0, 1, 1]}, wait=wait)
        red = SimpleNamespace(rgb=lambda *_: (234, 58, 36))
        blue = SimpleNamespace(rgb=lambda *_: (3, 15, 245))
        with patch.object(gui3_steps.r5, "ready"), patch.object(
            gui3_steps.r5, "capture", side_effect=[red, blue]
        ) as capture:
            pixels = gui3_steps.r5.samples(ui, "after-seek", background_channel=2)
        self.assertEqual(capture.call_count, 2)
        self.assertEqual(set(pixels), {(3, 15, 245)})

    def test_failed_assertion_reports_the_proof_line(self):
        def check():
            assert False

        _, ok, detail = proof.observe_step("example", None, check, 0)
        self.assertFalse(ok)
        self.assertRegex(detail, r"AssertionError at gui3_test\.py:\d+: assert False")

    def test_every_gui3_step_fences_the_host_before_compiling_or_launching(self):
        for step in gui3_steps.NAMES | {gui2_project_copy.STEP, "project-create-open", "app-focus-request"}:
            with (
                self.subTest(step=step),
                tempfile.TemporaryDirectory() as root,
                patch.object(proof, "OUT", Path(root)),
                patch.object(proof, "ROOT", Path(root)),
                patch.object(proof, "ONLY", step),
                patch.object(proof, "require_free_space"),
                patch.object(proof, "compile_driver") as compile_driver,
                patch.object(proof, "run_proof") as launch,
                patch.dict(proof.os.environ, {"PLASTIC_GUI_INVISIBLE": "0"}),
                patch.object(proof, "run", return_value='    "HIDIdleTime" = 599999999999\n'),
            ):
                self.assertIn(step, proof.CAPTURE_ONLY_STEPS)
                with self.assertRaisesRegex(RuntimeError, "needs 600 seconds"):
                    proof.prepare_and_run(None, None)
                compile_driver.assert_not_called()
                launch.assert_not_called()

    def test_copy_open_library_is_not_the_directory_with_the_inputs(self):
        with tempfile.TemporaryDirectory() as root, patch.object(proof, "ONLY", gui2_project_copy.STEP):
            output = Path(root)
            with proof.isolated_library(output):
                library = Path(proof.os.environ["PLASTIC_LIBRARY"])
                self.assertEqual(library, output / "library")
                self.assertTrue(library.is_dir())
