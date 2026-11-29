import importlib.util
import pathlib
import tempfile
import unittest
from unittest.mock import patch


SCRIPT = pathlib.Path(__file__).with_name("run.py")
SPEC = importlib.util.spec_from_file_location("delivery_proof_run", SCRIPT)
run = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(run)


class DeliveryProofTests(unittest.TestCase):
    def report(self, *, fps=30, beeps=20, skew=0.0):
        return {
            "frames": 20 * fps,
            "duration": 20.0,
            "flashes": 20,
            "beeps": beeps,
            "skew_ms": {"start": [skew] * 6, "middle": [skew] * 6, "end": [skew] * 8},
            "max_abs_skew_ms": abs(skew),
        }

    def test_rejects_output_root_that_contains_input_project(self):
        with self.assertRaisesRegex(ValueError, "overlaps protected input"):
            run.validate_output_path("/tmp", ("/tmp/project.plastic",))

    def test_rejects_output_nested_inside_input_project(self):
        with tempfile.TemporaryDirectory() as root:
            project = pathlib.Path(root) / "project.plastic"
            nested = project / "proof"
            with self.assertRaisesRegex(ValueError, "overlaps protected input"):
                run.validate_output_path(nested, (project,))

    def test_nonempty_output_is_preserved_and_rejected(self):
        with tempfile.TemporaryDirectory() as root:
            out = pathlib.Path(root) / "proof"
            out.mkdir()
            sentinel = out / "keep.txt"
            sentinel.write_text("user data")
            with self.assertRaisesRegex(ValueError, "must be empty"):
                run.prepare_output_dir(out)
            self.assertEqual(sentinel.read_text(), "user data")

    def test_accepts_dedicated_output_sibling(self):
        self.assertEqual(
            run.validate_output_path("/tmp/proof-out", ("/tmp/project.plastic",)),
            pathlib.Path("/tmp/proof-out").resolve(),
        )

    def test_sync_requires_exact_beep_count(self):
        self.assertTrue(run.sync_pass(self.report(), 30))
        self.assertFalse(run.sync_pass(self.report(beeps=21), 30))
        self.assertFalse(run.sync_pass(self.report(beeps=19), 30))

    def test_sync_uses_the_selected_frame_rate_budget(self):
        frame_ms = 1000 / 60
        self.assertTrue(run.sync_pass(self.report(fps=60, skew=frame_ms), 60))
        self.assertFalse(run.sync_pass(self.report(fps=60, skew=frame_ms + 1e-5), 60))

    def test_sync_report_keeps_unrounded_frame_boundary_measurement(self):
        with patch.object(run, "flashes", return_value=([0.0], 60)), patch.object(
            run, "beeps", return_value=[1 / 60]
        ), patch.object(run, "sh", return_value='{"format":{"duration":"1"}}'):
            report = run.sync_report("fixture.mp4")
        self.assertAlmostEqual(report["max_abs_skew_ms"], 1000 / 60, places=12)
        self.assertTrue(run.sync_pass(report, 60, seconds=1))

    def test_graphics_window_shrinks_for_short_projects(self):
        project = {"tracks": [{"items": [{"type": "code", "start": 0, "end": 12 * 705600000}]}]}
        self.assertEqual(run.graphics_window(project), (0.0, 12.0, [(0.0, 12.0)]))

    def test_graphics_window_can_start_at_the_project_end(self):
        project = {"tracks": [{"items": [{"type": "code", "start": 60 * 705600000, "end": 65 * 705600000}]}]}
        best, duration, spans = run.graphics_window(project)
        self.assertEqual((best, duration), (5.0, 60.0))
        self.assertEqual(spans, [(60.0, 65.0)])

    def test_graphics_window_checks_event_boundaries_not_ten_second_grid(self):
        project = {"tracks": [{"items": [
            {"type": "video", "start": 0, "end": 80 * 705600000},
            {"type": "code", "start": 5 * 705600000, "end": 65 * 705600000},
        ]}]}
        best, duration, spans = run.graphics_window(project)
        self.assertEqual((best, duration), (5.0, 60.0))
        self.assertEqual(spans, [(5.0, 65.0)])


if __name__ == "__main__":
    unittest.main()
