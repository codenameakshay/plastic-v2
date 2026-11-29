"""Headless safety checks for the R5 runner entry points."""

import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import run as gui
import r5_gui_steps


class R5GuiSafetyTests(unittest.TestCase):
    def test_process_check_catches_detached_chrome_but_ignores_other_sessions(self):
        profile = " --user-data-dir=/scratch/plastic-chrome-10-"
        listing = (
            "10 10 S plastic-preview\n"
            "11 10 S node /repo/tools/code-render/render.mjs\n"
            "12 12 S chrome --user-data-dir=/scratch/plastic-chrome-10-0/profile\n"
            "13 13 S chrome --user-data-dir=/scratch/plastic-chrome-100-0/profile\n"
            "14 10 Z (exited)\n"
        )
        self.assertEqual(r5_gui_steps.owned_processes(listing, 10, profile), [10, 11, 12])

    def test_every_r5_step_rejects_busy_host_before_compiling_or_launching(self):
        for name in r5_gui_steps.NAMES:
            with (
                self.subTest(name=name),
                tempfile.TemporaryDirectory() as root,
                patch.object(gui, "ONLY", name),
                patch.object(gui, "OUT", Path(root)),
                patch.object(gui, "ROOT", Path(root)),
                patch.object(gui, "require_free_space"),
                patch.object(gui, "compile_driver") as compile_driver,
                patch.object(gui, "run_proof") as launch,
                patch.dict(gui.os.environ, {"PLASTIC_GUI_MIN_IDLE_SECONDS": "1", "PLASTIC_GUI_INVISIBLE": "0"}),
                patch.object(gui, "run", return_value='    "HIDIdleTime" = 599999999999\n'),
            ):
                self.assertEqual(name in gui.CAPTURE_ONLY_STEPS, name != gui.R5_EXPORT_OVERRIDE)
                with self.assertRaisesRegex(RuntimeError, "needs 600 seconds"):
                    gui.prepare_and_run(SimpleNamespace(), None)
                compile_driver.assert_not_called()
                launch.assert_not_called()

    def test_quiet_flag_stops_even_a_window_capture(self):
        with (
            tempfile.TemporaryDirectory() as root,
            patch.object(gui, "ROOT", Path(root)),
            patch.object(gui, "ONLY", "r5-app-context"),
            patch.object(gui, "desktop") as desktop,
        ):
            (Path(root) / ".local").mkdir()
            (Path(root) / ".local/quiet.flag").touch()
            with self.assertRaisesRegex(RuntimeError, "quiet mode"):
                with gui.stable_desktop(None, "capture"):
                    self.fail("capture was not fenced")
            desktop.assert_not_called()

    def test_bf18_steps_require_invisible_mode_and_at_least_60_gib(self):
        for name in gui.BF18_STEPS:
            with self.subTest(name=name):
                with patch.object(gui, "ONLY", name), patch.dict(gui.os.environ, {"PLASTIC_GUI_INVISIBLE": "0"}):
                    with self.assertRaisesRegex(RuntimeError, "requires PLASTIC_GUI_INVISIBLE=1"):
                        gui.require_invisible_bf18()

                with (
                    patch.object(gui, "ONLY", name),
                    patch.object(gui, "min_free_gib", return_value=30),
                    patch.object(gui.shutil, "disk_usage", return_value=SimpleNamespace(free=59 * 1024**3)),
                ):
                    with self.assertRaisesRegex(RuntimeError, "needs 60 GiB free"):
                        gui.require_free_space("/tmp")


if __name__ == "__main__":
    unittest.main()
