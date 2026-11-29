import json
import os
import tempfile
import unittest
from contextlib import nullcontext
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

import gui3_steps
import run as proof


class WhisperModelTests(unittest.TestCase):
    def setUp(self):
        self.scratch = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.account = self.scratch / "account"
        self.home = self.scratch / "proof-home"
        self.relative_model = Path("Library/Application Support/plastic/models/ggml-large-v3-turbo-q5_0.bin")
        self.model = self.account / self.relative_model
        self.enterContext(patch.dict(os.environ, {"HOME": str(self.home)}))
        os.environ.pop("PLASTIC_GUI3_WHISPER_MODEL", None)
        os.environ.pop("PLASTIC_GUI_SOURCE_HOME", None)
        self.enterContext(patch("pwd.getpwuid", return_value=SimpleNamespace(pw_dir=str(self.account))))

    def test_stages_the_account_model_under_the_proof_home(self):
        self.model.parent.mkdir(parents=True)
        self.model.write_bytes(b"installed model")
        gui3_steps.stage_whisper_model(proof)
        self.assertEqual((self.home / self.relative_model).resolve(strict=True), self.model.resolve())

    def test_override_wins_over_the_account_model(self):
        self.model.parent.mkdir(parents=True)
        self.model.write_bytes(b"installed model")
        override = self.scratch / "custom.bin"
        override.write_bytes(b"custom model")
        os.environ["PLASTIC_GUI3_WHISPER_MODEL"] = str(override)
        gui3_steps.stage_whisper_model(proof)
        self.assertEqual((self.home / self.relative_model).resolve(strict=True), override.resolve())

    def test_missing_model_reports_the_install_path_and_override(self):
        with self.assertRaisesRegex(RuntimeError, r"No readable Plastic Whisper model.*PLASTIC_GUI3_WHISPER_MODEL"):
            gui3_steps.stage_whisper_model(proof)
        self.assertFalse(self.home.exists())

    def test_uses_the_callers_home_and_does_not_stage_twice(self):
        caller = self.scratch / "caller-home"
        model = caller / self.relative_model
        model.parent.mkdir(parents=True)
        model.write_bytes(b"caller model")
        os.environ["HOME"] = str(caller)
        with patch.object(proof, "ONLY", gui3_steps.TRANSCRIBE), proof.isolated_workflow_home(self.scratch):
            for _ in range(2):
                gui3_steps.stage_whisper_model(proof)
                self.assertEqual((Path.home() / self.relative_model).read_bytes(), b"caller model")
        self.assertEqual(Path.home(), caller)

    def test_missing_override_does_not_fall_back_to_installed_model(self):
        self.model.parent.mkdir(parents=True)
        self.model.write_bytes(b"installed model")
        os.environ["PLASTIC_GUI3_WHISPER_MODEL"] = str(self.scratch / "missing.bin")
        with self.assertRaisesRegex(RuntimeError, r"No readable Plastic Whisper model.*missing\.bin"):
            gui3_steps.stage_whisper_model(proof)
        self.assertFalse((self.home / self.relative_model).exists())

    def test_tilde_override_uses_the_launchers_original_home(self):
        model = self.account / "custom.bin"
        model.parent.mkdir()
        model.write_bytes(b"custom model")
        os.environ["PLASTIC_GUI_SOURCE_HOME"] = str(self.account)
        os.environ["PLASTIC_GUI3_WHISPER_MODEL"] = "~/custom.bin"
        with patch.object(proof, "ONLY", gui3_steps.TRANSCRIBE), proof.isolated_workflow_home(self.scratch):
            gui3_steps.stage_whisper_model(proof)
            self.assertEqual((Path.home() / self.relative_model).read_bytes(), b"custom model")


class HeadlessBrowserTests(unittest.TestCase):
    def probe(self, apps):
        resolver = (proof.ROOT / "tools/code-render/capture.mjs").as_uri()
        return json.loads(proof.run("node", "--input-type=module", "-e", """
const { browserSelection } = await import(process.argv[1]);
console.log(JSON.stringify(browserSelection(process.env, [process.argv[2]])));
""", resolver, apps, timeout=10))

    def test_missing_shell_never_falls_back_to_installed_chrome(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root)
            apps = path / "Applications"
            chrome = apps / "Google Chrome.app/Contents/MacOS/Google Chrome"
            chrome.parent.mkdir(parents=True)
            chrome.touch(mode=0o700)
            with (patch.dict(os.environ, HOME=root, PLASTIC_CHROME="", PLAYWRIGHT_BROWSERS_PATH=str(path / "browsers")),
                  patch.object(gui3_steps, "login_home", return_value=path)):
                self.assertEqual(self.probe(apps)["path"], str(chrome))
                with proof.headless_browser(path):
                    selected = self.probe(apps)
                    self.assertEqual(selected["source"], "override")
                    self.assertFalse(selected["present"])
                self.assertEqual(self.probe(apps)["path"], str(chrome))
                with patch.dict(os.environ, PLASTIC_CHROME=str(chrome)):
                    with self.assertRaisesRegex(RuntimeError, "Chromium headless shell"):
                        with proof.headless_browser(path):
                            self.fail("accepted system Chrome as the browser")

    def test_discovers_and_pins_the_managed_shell(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root)
            with (patch.dict(os.environ, HOME=root, PLASTIC_CHROME="", PLAYWRIGHT_BROWSERS_PATH=str(path / "browsers")),
                  patch.object(gui3_steps, "login_home", return_value=path)):
                shell = Path(self.probe(path / "empty-apps")["path"])
                shell.parent.mkdir(parents=True)
                shell.touch(mode=0o700)
                with proof.headless_browser(path):
                    selected = self.probe(path / "empty-apps")
                    self.assertEqual((selected["path"], selected["present"]), (str(shell), True))


class InvisibleHomeTests(unittest.TestCase):
    def test_socket_proof_uses_a_private_home_and_restores_the_caller(self):
        with tempfile.TemporaryDirectory() as root:
            scratch = Path(root)
            account = scratch / "account"
            with (patch.dict(os.environ, HOME=str(account), PLASTIC_GUI_INVISIBLE="1"),
                  patch.object(proof, "ONLY", "file-export-displayed-frame")):
                os.environ.pop("PLASTIC_GUI_SOURCE_HOME", None)
                with proof.isolated_workflow_home(scratch):
                    self.assertEqual(Path.home(), scratch / "home")
                    self.assertTrue(Path.home().is_dir())
                    self.assertEqual(os.environ["PLASTIC_GUI_SOURCE_HOME"], str(account))
                self.assertEqual(Path.home(), account)
                self.assertNotIn("PLASTIC_GUI_SOURCE_HOME", os.environ)


class ProjectEvidenceTests(unittest.TestCase):
    def test_report_uses_the_created_window_capture(self):
        with tempfile.TemporaryDirectory() as root:
            out = Path(root)
            created = out / "cli-created-window.png"
            created.write_bytes(b"capture")
            with (patch.object(proof, "OUT", out), patch.object(proof, "DRIVE", out / "drive", create=True),
                  patch.object(proof, "steps", []),
                  patch.object(proof, "stable_desktop", return_value=nullcontext({}))):
                proof.step("project-create-open", None, lambda: (True, {}), delay=0, screenshot=created)
            report = json.loads((out / "report.json").read_text())
            self.assertEqual(report["steps"][0]["screenshot"], str(created))

    def test_failed_or_missing_capture_cannot_get_screenshot_credit(self):
        with tempfile.TemporaryDirectory() as root:
            out = Path(root)
            created = out / "cli-created-window.png"
            created.write_bytes(b"stale")
            with (patch.object(proof, "OUT", out), patch.object(proof, "DRIVE", out / "drive", create=True),
                  patch.object(proof, "ONLY", None), patch.object(proof, "steps", []),
                  patch.object(proof, "stable_desktop", return_value=nullcontext({}))):
                proof.step("project-create-open", None, lambda: (False, {}), delay=0, screenshot=created)
                proof.step("project-create-open", None, lambda: (True, {}), delay=0, screenshot=out / "missing.png")
            report = json.loads((out / "report.json").read_text())
            self.assertEqual([(s["ok"], s["screenshot"]) for s in report["steps"]], [(False, None)] * 2)

    def test_only_publishes_the_capture_for_the_requested_pid_and_window(self):
        from critical_gui_steps import PROJECT_CREATE_SCREENSHOT, capture_created_project

        for captured in (41, 42):
            with self.subTest(captured=captured), tempfile.TemporaryDirectory() as root:
                out = Path(root)

                def driver(_drive, command, pid, *args, timeout):
                    self.assertEqual(pid, 17)
                    if command == "window-id":
                        return "41\n"
                    self.assertEqual(command, "shot-independent")
                    pending, window_id = args
                    self.assertEqual(window_id, 41)
                    pending.write_bytes(b"window capture")
                    return str(captured)

                harness = SimpleNamespace(OUT=out, DRIVE="drive", run=driver,
                                          stable_desktop=lambda *_: nullcontext({}))
                opened = {"pid": 17, "geometry": {"viewport": [100, 100], "picture": [0, 0, 80, 80]}}
                image = Mock(pixels=list(range(12)))
                image.rgb.return_value = (0, 0, 0)
                with patch("ui_steps.CapturedWindow", return_value=image):
                    evidence = out / PROJECT_CREATE_SCREENSHOT
                    if captured == 41:
                        self.assertEqual(capture_created_project(harness, opened), 41)
                        self.assertEqual(evidence.read_bytes(), b"window capture")
                    else:
                        with self.assertRaises(AssertionError):
                            capture_created_project(harness, opened)
                        self.assertFalse(evidence.exists())
