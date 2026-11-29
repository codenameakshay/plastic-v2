import io
import os
import pathlib
import signal
import tempfile
import json
import re
import shutil
import subprocess
import sys
import unittest
from contextlib import contextmanager, redirect_stderr, redirect_stdout
from importlib import import_module
from unittest.mock import Mock, call, patch


SCRIPT = pathlib.Path(__file__).with_name("run.py")
# Isolated mode omits the script directory. Load the harness's sibling modules
# from this checkout without relying on PYTHONPATH or the working directory.
sys.path.insert(0, str(SCRIPT.resolve().parent))
gui = import_module("run")


class ReferenceImageTests(unittest.TestCase):
    def test_now_reference_prefers_neutral_then_falls_back_to_legacy(self):
        with tempfile.TemporaryDirectory() as directory:
            references = pathlib.Path(directory)
            neutral = references / gui.NOW_REFERENCE
            legacy = references / gui.format_id("LEGACY_GUI_REFERENCE")

            self.assertEqual(gui.now_reference(references), neutral)
            legacy.write_bytes(b"legacy")
            self.assertEqual(gui.now_reference(references), legacy)
            neutral.write_bytes(b"neutral")
            self.assertEqual(gui.now_reference(references), neutral)


class LedgerCoverageTests(unittest.TestCase):
    def test_passing_partial_proofs_do_not_get_full_credit(self):
        ids = {
            "ui.export.presets",
            "ui.inspector.color.controls",
            "ui.inspector.effect.parameters",
            "ui.inspector.tabs",
            "ui.inspector.text.shadow",
            "ui.inspector.transition.controls",
            "ui.panel.layouts.fill-slots",
            "ui.panel.media.conversion",
            "ui.timeline.remove-silences",
        }
        verified = {
            "cli.project",
            "ui.audio.clean-voice",
            "ui.audio.remove-background-music",
            "ui.audio.separate-vocals",
            "ui.export.missing-media",
            "ui.export.status",
            "ui.inspector.audio.fades",
            "ui.inspector.clip.reverse",
            "ui.inspector.clip.visibility",
            "ui.panel.captions.open",
            "ui.panel.captions.seek",
            "ui.panel.media.delete",
            "ui.panel.media.download",
            "ui.panel.media.preview",
            "ui.panel.media.relink",
            "ui.panel.media.select",
            "ui.project.recovery",
            "ui.project.recovery.missing-media",
            "ui.menu.file.export-frame",
            "ui.panel.captions.behind-subject",
            "ui.panel.captions.style-copy",
            "ui.panel.captions.style-presets",
            "ui.panel.captions.transcribe",
            "ui.timeline.detach-audio",
            "ui.timeline.download-clip",
            "ui.timeline.keyframes.lanes",
            "ui.timeline.keyframes.navigate",
            "ui.timeline.mute",
            "ui.timeline.replace-clip",
            "ui.timeline.ripple-delete",
            "ui.timeline.tracks.choose",
            "ui.timeline.tracks.delete",
            "ui.timeline.transitions.at-playhead",
        }
        parity = gui.ROOT / "parity"
        obligations = {
            filename: [r for r in json.loads((parity / "obligations" / filename).read_text())
                       if r["id"] in ids | verified]
            for filename in ("cli.json", "editor-surface.json")
        }
        # The rule under test is the reporter's, not the live ledger's: start the partial-proof rows as
        # partial in this copy, so a later legitimate promotion of the real rows cannot void the check.
        for rows in obligations.values():
            for row in rows:
                if row["id"] in ids:
                    row["status"] = "partial"
        declared_status = {
            row["id"]: row["status"]
            for rows in obligations.values()
            for row in rows
        }
        self.assertEqual({r["id"] for rows in obligations.values() for r in rows}, ids | verified)
        with tempfile.TemporaryDirectory(prefix="plastic-ledger-coverage-") as directory:
            root = pathlib.Path(directory)
            (root / "parity/obligations").mkdir(parents=True)
            (root / "parity/tools").mkdir()
            shutil.copyfile(parity / "schema.json", root / "parity/schema.json")
            shutil.copyfile(parity / "tools/node-verifier.mjs", root / "parity/tools/node-verifier.mjs")
            # Give the reporter a passing receipt for every row without relying on a desktop session.
            # The real GUI proofs are run separately; this checks the credit the reporter gives them.
            (root / "receipt.test.mjs").write_text("import test from 'node:test';\ntest('receipt', () => {});\n")
            for filename, rows in obligations.items():
                for row in rows:
                    row["verifiers"] = [{"kind": "unit", "id": "node:receipt.test.mjs::receipt"}]
                (root / "parity/obligations" / filename).write_text(json.dumps(rows))
            result = subprocess.run([gui.BIN / "plastic", "parity", "--skip-kind", "gui", "--json", "--jobs", "1"],
                                    cwd=root, text=True, capture_output=True, timeout=30)
            self.assertEqual(result.returncode, 0, result.stderr)
            report = json.loads(result.stdout)
        self.assertEqual(report["verifiers"]["node:receipt.test.mjs::receipt"]["outcome"], "passed")
        by_id = {row["id"]: row["effective_status"] for row in report["items"]}
        for ident, status in sorted(declared_status.items()):
            with self.subTest(obligation=ident):
                self.assertEqual(by_id[ident], status)
        for ident in sorted(ids):
            with self.subTest(obligation=ident):
                self.assertIn(declared_status[ident], {"open", "partial"})
                self.assertNotEqual(by_id[ident], "verified")


class GuiProofCompletionTests(unittest.TestCase):
    def test_managed_fixture_cannot_damage_linked_media(self):
        with tempfile.TemporaryDirectory() as folder:
            out = pathlib.Path(folder)
            project = out / "p.plastic"
            media = project / "media" / "clip.mp4"
            media.parent.mkdir(parents=True)
            media.touch()
            linked = out / "original.mp4"
            linked.touch()
            (media.parent / "link.mp4").symlink_to(linked)
            ui = gui.ui_steps.UI(Mock(
                OUT=out, PROJECT_NAME=project.name, **{"project.return_value": {"media": {
                    "managed": {"path": "media/clip.mp4"},
                    "linked": {"path": "media/link.mp4"},
                }}}
            ), Mock())
            self.assertEqual(ui.managed_fixture("managed"), media.resolve())
            with self.assertRaisesRegex(AssertionError, "not a managed proof fixture"):
                ui.managed_fixture("linked")

    def test_project_windows_accept_path_aliases_but_reject_wrong_or_missing_windows(self):
        from critical_gui_steps import assert_project_windows

        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            original, created = root / "original.plastic", root / "created.plastic"
            original.mkdir()
            created.mkdir()
            alias = root / "alias.plastic"
            alias.symlink_to(created, target_is_directory=True)
            expected = [(10, original), (20, created)]
            first = {"pid": 10, "project": str(original)}
            second = {"pid": 20, "project": str(alias)}
            assert_project_windows({"windows": [second, first]}, expected)
            for windows in ([first], [first, first, second], [first, dict(second, project=str(original))]):
                with self.subTest(windows=windows), self.assertRaises(AssertionError):
                    assert_project_windows({"windows": windows}, expected)
            with self.subTest("two window paths alias the same project"), self.assertRaises(AssertionError):
                assert_project_windows({"windows": [dict(first, project=str(created)), second]},
                                       [(10, created), (20, alias)])
            bad_path = root / "missing" / ".." / alias.name
            with self.subTest("invalid path resolves lexically"), self.assertRaises(FileNotFoundError):
                assert_project_windows({"windows": [first, dict(second, project=str(bad_path))]}, expected)

    def test_export_codec_rejects_black_video_with_valid_settings(self):
        with tempfile.TemporaryDirectory(prefix="plastic-export-content-") as folder:
            out = pathlib.Path(folder)
            reference = out / "ui-fixture.mp4"
            subprocess.run([
                "ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                "testsrc2=size=320x180:duration=1", "-c:v", "libx264",
                "-threads", "1", reference,
            ], check=True)
            ui = Mock(**{"proof.OUT": out, "proof.PROJECT_NAME": "p.plastic",
                         "video.return_value": {"items": [{"id": "fixture"}]},
                         "project.return_value": {}, "app.return_value": {"dirty": False}})
            ui.proof.run.side_effect = lambda *args: subprocess.check_output(args, text=True)

            def export_black(_ui, dest):
                subprocess.run([
                    "ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                    "color=black:size=1280x720:rate=30:duration=1", "-c:v", "libx264",
                    "-threads", "1", dest,
                ], check=True)

            with self.assertRaisesRegex(AssertionError, "decoded export frame"):
                gui.ui_steps.inspector_steps.export_codec(
                    export_black, gui.ui_steps.TICKS, 0, "h264", ".mp4", "mp4", ui)

    def test_chat_jump_requires_scroll_movement_even_if_the_bottom_moves(self):
        for after in ((110, 110), (190, 190)):
            with self.subTest(after=after), tempfile.TemporaryDirectory() as folder:
                out = pathlib.Path(folder)
                sidecars = out / "p.plastic" / ".plastic"
                sidecars.mkdir(parents=True)
                receipt = sidecars / "chat-proof-args"
                ui = Mock(**{"proof.OUT": out, "proof.PROJECT_NAME": "p.plastic",
                             "targets.return_value": {"chat_assistant": (10, 10), "chat_send": (10, 20)}})
                ui.proof.chat_submit.side_effect = lambda *_: receipt.touch()
                ui.geometry.side_effect = [{"chat_scroll": pos} for pos in ((200, 200), (110, 200), after, after)]

                def wait(check):
                    if result := check():
                        return result
                    raise AssertionError("editor did not reach the expected state")

                ui.wait = wait
                if after[0] == 110:
                    with self.assertRaisesRegex(AssertionError, "Jump to latest did not scroll to the bottom"):
                        gui.ui_steps.chat_jump_latest(ui)
                else:
                    self.assertEqual(gui.ui_steps.chat_jump_latest(ui)["after_jump"], list(after))

    def test_prompt_example_requires_a_draft_before_return(self):
        with tempfile.TemporaryDirectory() as folder:
            out = pathlib.Path(folder)
            sidecars = out / "p.plastic" / ".plastic"
            sidecars.mkdir(parents=True)
            receipt = sidecars / "chat-proof-prompt"
            examples = ("Find long pauses in this cut", "Draft captions for the opening",
                        "Add a marker at the playhead")
            for auto_send in (False, True):
                with self.subTest(auto_send=auto_send):
                    ui = Mock(**{"proof.OUT": out, "proof.PROJECT_NAME": "p.plastic"})
                    draft = ""
                    prompt = ""

                    def click(target):
                        nonlocal draft, prompt
                        if target.startswith("chat_example_"):
                            prompt = examples[int(target[-1])]
                            draft = "" if auto_send else prompt

                    def key(_):
                        # A queued auto-send can publish its receipt after Return.
                        receipt.write_text(json.dumps({"message": {"content": [{"type": "text", "text": prompt}]}}))

                    def wait(check, seconds=0):
                        if not check():
                            raise AssertionError("editor did not reach the expected state")

                    def targets():
                        return {"chat_assistant", "chat_send"} if receipt.exists() else {"chat_example_0"}

                    ui.click, ui.key, ui.wait, ui.targets = click, key, wait, targets
                    ui.geometry.side_effect = lambda: {"chat_draft_len": len(draft)}
                    if auto_send:
                        with self.assertRaisesRegex(AssertionError, "did not leave the example in the draft"):
                            gui.ui_steps.chat_example_submits(ui)
                    else:
                        self.assertEqual(gui.ui_steps.chat_example_submits(ui), {"submitted": examples})

    def test_progress_proof_accepts_a_completed_encode_after_observing_progress(self):
        with tempfile.TemporaryDirectory() as folder:
            out = pathlib.Path(folder)
            dest = out / "export.mp4"
            progress = {"stage": "video", "progress": 0.1, "percent": 23, "elapsed": 0.2}

            def start(_):
                dest.write_bytes(b"fixture encode")
                return {"exporting": progress}

            def wait(condition, seconds=0):
                if not (state := condition()):
                    raise AssertionError("expected export state was not published")
                return state

            ui = Mock(**{"proof.OUT": out, "app.return_value": {"exporting": None,
                       "status": f"exported {dest}", "geometry": {"targets":
                       {"export_outcome": (0, 0), "export_reveal": (0, 0), "export_done": (0, 0)}}}})
            ui.wait = wait
            # The job has already finished by the time the driver observes the progress receipt.
            with patch.object(gui.ui_steps, "export_large", return_value=dest), patch.object(
                gui.ui_steps, "start_encoding", side_effect=start
            ):
                self.assertEqual(gui.ui_steps.export_progress(ui),
                                 {"encoding": progress, "published": "export.mp4"})
            self.assertEqual(dest.read_bytes(), b"fixture encode")

    def test_library_selection_requires_the_expected_asset_after_the_click(self):
        for observed in ("source", "other"):
            with self.subTest(observed=observed):
                proof, editor = Mock(), Mock()
                snapshots = [None]

                def app():
                    return {"browser_selection": snapshots.pop(0) if len(snapshots) > 1 else snapshots[0]}

                def click(target):
                    if target == "library_first":
                        snapshots.extend([None, observed])

                def wait(condition):
                    for _ in range(3):
                        if value := condition():
                            return value
                    raise AssertionError("matching media was not selected")

                proof.app, proof.wait_for, editor.click_target = app, wait, click
                ui = gui.ui_steps.UI(proof, editor)
                if observed == "source":
                    self.assertEqual(ui.select_library_media("source"), "source")
                else:
                    with self.assertRaisesRegex(AssertionError, "matching media was not selected"):
                        ui.select_library_media("source")

    def test_timeline_zoom_uses_the_geometry_from_the_action_not_the_first_redraw(self):
        def state(zoom, fit=False):
            return {"viewport": [1280, 900],
                    "timeline": {"zoom": zoom, "fit": fit, "scroll": 0, "label_width": 248}}

        class Editor:
            def __init__(self, publish_fit=True):
                self.current = state(40)
                self.pending = None
                self.publish_fit = publish_fit

            def geometry(self):
                current = self.current
                if self.pending is not None:
                    self.current, self.pending = self.pending, None
                return current

            def key(self, key):
                self.pending = state({"=": 60, "-": 40}[key])

            def click(self, target):
                if target == "timeline_zoom" or self.current["timeline"]["fit"]:
                    self.pending = state(101)
                elif self.publish_fit:
                    self.pending = state(102.4, True)

            def video(self):
                return {"items": [{"end": 10 * 705600000}]}

            def wait(self, condition):
                for _ in range(3):
                    if value := condition():
                        return value
                raise AssertionError("geometry did not change")

        self.assertEqual(gui.ui_steps.timeline_zoom(Editor()),
                         {"initial": 40, "zoomed": 60, "slider": 101, "fit": 102.4})
        with self.assertRaisesRegex(AssertionError, "geometry did not change"):
            gui.ui_steps.timeline_zoom(Editor(publish_fit=False))

    def test_optimized_python_cannot_report_a_passing_step(self):
        result = subprocess.run([sys.executable, "-OB", SCRIPT, "--only", "timeline-endpoints"],
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 2)
        self.assertIn("GUI proof requires Python assertions", result.stderr)
        self.assertNotIn("PASS ", result.stdout)

    def test_full_run_requires_its_isolated_steps(self):
        original = [{"step": "legacy", "ok": True}]
        for result, expected_exit in ((True, 0), (False, 1)):
            with self.subTest(isolated_ok=result), tempfile.TemporaryDirectory() as folder:
                out = pathlib.Path(folder)
                receipts = original[:]

                def isolated(proof, only):
                    self.assertIs(proof, gui)
                    self.assertIsNone(only)
                    proof.steps.append({"step": "preset", "ok": result})
                    return int(not result)

                with patch.multiple(gui, OUT=out, steps=receipts, LEGACY_STEPS=1, EXPECTED_STEPS=1), patch.dict(
                    sys.modules, {gui.__name__: gui}
                ), patch.object(gui.ui_steps, "run_isolated", side_effect=isolated), patch.object(
                    gui, "session_video"
                ), patch("builtins.print"):
                    self.assertEqual(gui.finish_full_proof("{}"), expected_exit)
                report = json.loads((out / "report.json").read_text())
                self.assertEqual((report["of"], report["passed"], report["isolated_of"],
                                  report["isolated_passed"]), (2, 1 + result, 1, int(result)))

    def test_isolated_run_ignores_existing_receipts_and_requires_its_own(self):
        for observed, expected_exit in (("preset", 0), ("other", 1)):
            with self.subTest(observed=observed):
                proof = Mock(PROJECT_NAME="previous.plastic", steps=[{"step": "old", "ok": False}])

                def run_cases(proof, names, only):
                    proof.PROJECT_NAME = "preset.plastic"
                    proof.steps.append({"step": observed, "ok": True})

                with patch.object(gui.ui_steps, "run_cases", side_effect=run_cases):
                    self.assertEqual(gui.ui_steps.run_isolated(proof, "preset"), expected_exit)
                self.assertEqual(proof.PROJECT_NAME, "previous.plastic")


class AppControlFrameTests(unittest.TestCase):
    def test_reopen_rejects_a_stale_picture_behind_the_saved_title(self):
        app_steps = gui.ui_steps.app_steps
        project = pathlib.Path("/proof/p.plastic")
        saved = {"canvas": {"fps": 24}, "tracks": [{"items": [{"type": "text"}]}]}
        context = {"running": True, "pid": 11, "project": str(project), "dirty": False,
                   "frame": 120, "shown_frame": 120, "geometry": {"picture": (0, 0, 100, 100)}}

        @contextmanager
        def reopen_with_cli(*, at):
            self.assertEqual(at, 5)
            yield 11

        def reopen(background):
            ui = Mock()
            ui.ed.proc.pid = 10
            ui.ed.proc.wait.return_value = 0
            ui.proof.OUT, ui.proof.PROJECT_NAME = project.parent, project.name
            ui.proof.reopen_with_cli = reopen_with_cli
            ui.project.side_effect = [{}, saved, saved]
            ui.capture.return_value.rgb.side_effect = lambda x, y: (
                (255, 255, 255) if 40 <= x < 60 and 43 <= y < 57 else background
            )
            with patch.object(app_steps, "cli", side_effect=[{"running": False}, context]), patch.object(
                app_steps, "displayed", return_value=context
            ):
                return app_steps.reopen(ui)

        self.assertEqual(reopen((3, 15, 245))["shown_frame"], 120)
        with self.assertRaisesRegex(AssertionError, "reopened picture.*blue"):
            reopen((234, 58, 36))


class GuiProofSafetyTests(unittest.TestCase):
    def test_project_open_lease_kills_a_preview_after_runner_disappears_during_stop(self):
        preview = ("import os, signal, time;"
                   "signal.signal(signal.SIGTERM, signal.SIG_IGN);"
                   "print(os.getpid(), flush=True); time.sleep(15)")
        detached = ("import json, subprocess;"
                    f"child = subprocess.Popen([{sys.executable!r}, '-c', {preview!r}],"
                    " stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL);"
                    "print(json.dumps({'started_pid': int(child.stdout.readline())}))")
        with tempfile.TemporaryFile(mode="w+") as output:
            proc = subprocess.Popen(
                [sys.executable, "-B", str(SCRIPT.with_name("app_steps.py")), sys.executable, "-c", detached],
                stdin=subprocess.PIPE, stdout=output, start_new_session=True,
            )

            def read_reply():
                output.seek(0)
                return json.loads(output.read())

            try:
                reply = gui.wait_for(read_reply, seconds=5)
                self.assertEqual(reply["code"], 0, reply)
                pid = json.loads(reply["stdout"])["started_pid"]
                self.assertEqual(os.getpgid(pid), proc.pid)
                # If the runner dies after TERM and before KILL, only EOF can stop the preview.
                os.killpg(proc.pid, signal.SIGTERM)
                with self.assertRaises(subprocess.TimeoutExpired):
                    proc.wait(timeout=0.5)
                proc.stdin.close()
                self.assertEqual(proc.wait(timeout=5), -signal.SIGKILL)
                gui.wait_for(lambda: subprocess.run(
                    ["ps", "-p", str(pid), "-o", "state="], capture_output=True, text=True,
                ).stdout.strip() in ("", "Z"), seconds=5)
            finally:
                try:
                    os.killpg(proc.pid, signal.SIGKILL)
                except (ProcessLookupError, PermissionError):
                    pass
                proc.wait(timeout=5)
                proc.stdin.close()

    def test_active_user_blocks_proof_before_starting_the_driver(self):
        with tempfile.TemporaryDirectory() as folder:
            out = pathlib.Path(folder)
            with patch.multiple(gui, OUT=out, OUTPUT_READY=False), patch.dict(
                gui.os.environ, {"PLASTIC_GUI_MIN_IDLE_SECONDS": "600", "PLASTIC_GUI_INVISIBLE": "0"}
            ), patch.object(gui, "require_free_space"), patch.object(
                gui, "run", side_effect=lambda *args: (
                    '    "HIDIdleTime" = 599999999999\n' if args[0] == "/usr/sbin/ioreg"
                    else self.fail("driver started while the user was active")
                )
            ) as run:
                with self.assertRaisesRegex(RuntimeError, "needs 600 seconds of HID idle time"):
                    gui.prepare_and_run(None, None)
                self.assertEqual(list(out.iterdir()), [])
                self.assertEqual(run.call_count, 1)

    def test_capture_only_rejects_interactive_case_before_creating_output(self):
        for step in ("viewer-toolbar-export-frame", "u1-inspector-title-fonts"):
            with self.subTest(step=step), patch.dict(gui.os.environ, {"PLASTIC_GUI_CAPTURE_ONLY": "1"}), patch.object(
                sys, "argv", ["run.py", "--only", step]
            ), patch.object(gui.tempfile, "mkdtemp") as tmp, patch.multiple(
                gui, CAPTURE_ONLY=False, ONLY=None, OUTPUT_READY=False
            ), redirect_stdout(io.StringIO()) as stdout:
                self.assertEqual(gui.proof_main(), 1)
                self.assertIn(f"FAIL {step}: capture-only proof cannot drive", stdout.getvalue())
                tmp.assert_not_called()

    def test_capture_only_editor_never_drives_synthetic_input(self):
        editor = gui.Editor.__new__(gui.Editor)
        editor.capture_only = True
        for event in ("click", "key", "move", "text", "resize"):
            with self.subTest(event=event), self.assertRaisesRegex(RuntimeError, "cannot send"):
                editor.drive(event)

    def test_proof_library_overrides_and_restores_the_callers_library(self):
        with patch.dict(gui.os.environ, {"PLASTIC_LIBRARY": "/callers/library"}):
            with gui.isolated_library(pathlib.Path("/proof/output")):
                self.assertEqual(gui.os.environ["PLASTIC_LIBRARY"], "/proof/output")
            self.assertEqual(gui.os.environ["PLASTIC_LIBRARY"], "/callers/library")

    def test_editor_launch_rechecks_idle_and_accepts_the_exact_floor(self):
        env = {"PLASTIC_GUI_MIN_IDLE_SECONDS": "600"}
        for sample, expected_pid in (("", None), ("599999999999", None), ("600000000000", 17)):
            with self.subTest(sample=sample), patch.dict(gui.os.environ, {"PLASTIC_GUI_INVISIBLE": "0"}), patch.object(
                gui, "run", return_value=f'    "HIDIdleTime" = {sample}\n'
            ), patch.object(gui, "InputSocket") as socket, patch.multiple(
                gui, EDITOR_GROUPS={}, EDITOR_PIDS=set()
            ):
                socket.return_value.launch.return_value.pid = 17
                if expected_pid is None:
                    with self.assertRaisesRegex(RuntimeError, "HID idle time"):
                        gui.EditorProcess(["plastic-preview"], env=env)
                    self.assertEqual(gui.EDITOR_PIDS, set())
                else:
                    self.assertEqual(gui.EditorProcess(["plastic-preview"], env=env).pid, expected_pid)

    def test_invisible_proof_skips_hid_idle_sampling(self):
        with patch.dict(gui.os.environ, {"PLASTIC_GUI_INVISIBLE": "1"}), patch.object(gui, "run") as run:
            gui.require_hid_idle({"PLASTIC_GUI_MIN_IDLE_SECONDS": "600"})
            run.assert_not_called()

    def test_round_ui_steps_refuse_visible_launch_before_creating_output(self):
        for step in gui.ROUND_UI_STEPS:
            with self.subTest(step=step), patch.dict(gui.os.environ, {"PLASTIC_GUI_INVISIBLE": "0"}), patch.object(
                sys, "argv", ["run.py", "--only", step]
            ), patch.object(gui.tempfile, "mkdtemp") as tmp, patch.object(
                gui, "ONLY", None
            ), redirect_stderr(io.StringIO()) as stderr:
                with self.assertRaises(SystemExit) as failure:
                    gui.proof_main()
                self.assertEqual(failure.exception.code, 2)
                self.assertIn("requires PLASTIC_GUI_INVISIBLE=1", stderr.getvalue())
                tmp.assert_not_called()

    def test_round_ui_steps_cannot_lower_the_60_gib_floor(self):
        for step in gui.ROUND_UI_STEPS:
            with self.subTest(step=step), patch.object(gui, "ONLY", step), patch.dict(
                gui.os.environ, {"PLASTIC_GUI_MIN_FREE_GIB": "30"}
            ), patch.object(gui.shutil, "disk_usage", return_value=Mock(free=60 * 1024**3 - 1)) as usage:
                with self.assertRaisesRegex(RuntimeError, "GUI proof needs 60 GiB free"):
                    gui.require_free_space(".")
                usage.return_value.free += 1
                gui.require_free_space(".")

    def test_setup_rejects_low_disk_before_starting_the_driver(self):
        with tempfile.TemporaryDirectory() as folder:
            out = pathlib.Path(folder)
            with patch.multiple(gui, OUT=out, OUTPUT_READY=False), patch.dict(
                gui.os.environ, {"PLASTIC_GUI_MIN_FREE_GIB": "45.5"}
            ), patch.object(
                gui.shutil, "disk_usage", return_value=Mock(free=45 * 1024**3)
            ), patch.object(gui, "run", side_effect=AssertionError("driver started below the disk floor")):
                with self.assertRaisesRegex(RuntimeError, "GUI proof needs 45.5 GiB free; 45.0 GiB remain"):
                    gui.prepare_and_run(None, None)
                self.assertEqual(list(out.iterdir()), [])

    def test_default_disk_floor_rejects_below_30_and_accepts_30(self):
        with patch.dict(gui.os.environ), patch.object(gui.shutil, "disk_usage") as usage:
            gui.os.environ.pop("PLASTIC_GUI_MIN_FREE_GIB", None)
            usage.return_value = Mock(free=30 * 1024**3 - 1)
            with self.assertRaisesRegex(RuntimeError, "GUI proof needs 30 GiB free"):
                gui.require_free_space(".")
            usage.return_value.free += 1
            gui.require_free_space(".")

    def test_invalid_disk_floors_fail_before_checking_space(self):
        for floor in ("0", "-1", "nan", "inf", "not a number"):
            with self.subTest(floor=floor), patch.dict(
                gui.os.environ, {"PLASTIC_GUI_MIN_FREE_GIB": floor}
            ), patch.object(gui.shutil, "disk_usage", return_value=Mock(free=100 * 1024**3)):
                with self.assertRaisesRegex(RuntimeError, "PLASTIC_GUI_MIN_FREE_GIB"):
                    gui.require_free_space(".")

    def test_runner_watches_for_activation_through_startup_failure_cleanup(self):
        with tempfile.TemporaryDirectory() as folder:
            out = pathlib.Path(folder)
            log = out / "activation-pids.log"
            watcher = Mock(**{"poll.return_value": None})

            @contextmanager
            def watch(driver, path):
                self.assertEqual(path, log)
                log.write_text("ready\n")
                with patch.object(gui, "ACTIVATIONS", (watcher, log)):
                    yield

            def run_proof(*_):
                gui.EDITOR_PIDS.add(17)
                raise RuntimeError("editor startup failed")

            def stop():
                log.write_text("ready\n17\n")

            with patch.object(gui, "require_hid_idle"), patch.multiple(
                gui, OUT=out, OUTPUT_READY=False, DRIVE=None, EDITOR_PIDS=set(), create=True
            ), patch.object(
                gui, "run", return_value="4 1 2 30 30.01 12\n"
            ), patch.object(gui, "require_free_space"), patch.object(gui, "watch_activations", side_effect=watch), patch.object(
                gui, "run_proof", side_effect=run_proof
            ), patch.object(gui, "stop_editors", side_effect=stop):
                with self.assertRaisesRegex(RuntimeError, "Plastic activated after proof run: pid 17"):
                    gui.prepare_and_run(None, None)

    def test_quit_reaps_editor_even_if_it_became_frontmost(self):
        editor = gui.Editor.__new__(gui.Editor)
        editor.proc = gui.EditorProcess(
            [sys.executable, "-c", "import sys; sys.stdin.read()"], env=gui.os.environ
        )
        try:
            with patch.object(gui, "DRIVE", "drive", create=True), patch.object(
                gui, "assert_desktop", side_effect=RuntimeError("Plastic is frontmost")
            ):
                with self.assertRaisesRegex(RuntimeError, "Plastic is frontmost"):
                    editor.quit()
            self.assertIsNotNone(editor.proc.returncode)
            self.assertNotIn(editor.proc.pgid, gui.EDITOR_GROUPS)
        finally:
            editor.proc.stop()

    def test_desktop_evidence_records_unchanged_foreground_and_cursor(self):
        with patch.object(gui, "run", side_effect=["4 620.5 233.25 30 30.01 12\n", "4 620.5 233.25 31 31.01 13\n"]):
            with gui.stable_desktop("drive", "trim", editor_pid=17) as evidence:
                pass
        self.assertEqual(evidence["cursor_check"], "unchanged")
        self.assertNotIn("foreground_change", evidence)

    def test_plastic_foreground_aborts_even_when_user_is_active(self):
        with patch.object(gui, "run", return_value="17 620.5 233.25 30 30.01 0.1\n"):
            with self.assertRaisesRegex(RuntimeError, "Plastic is frontmost before trim"):
                with gui.stable_desktop("drive", "trim", editor_pid=17):
                    self.fail("input must not run when Plastic is frontmost")
        with patch.object(gui, "run", side_effect=["4 620.5 233.25 30 30.01 10\n", "17 621.5 233.25 31 31.01 0.1\n"]):
            with self.assertRaisesRegex(RuntimeError, "Plastic is frontmost after trim"):
                with gui.stable_desktop("drive", "trim", editor_pid=17):
                    pass

    def test_other_foreground_changes_and_user_cursor_input_are_allowed(self):
        with patch.object(gui, "run", side_effect=["4 620.5 233.25 30 30.01 12\n", "5 621.5 233.25 31 31.01 0.2\n"]), patch("builtins.print"):
            with gui.stable_desktop("drive", "trim", editor_pid=17) as evidence:
                pass
        self.assertEqual(evidence["foreground_change"], [4, 5])
        self.assertEqual(evidence["cursor_check"], "user active; cursor check skipped")

    def test_app_switch_without_a_frontmost_pid_is_allowed(self):
        with patch.object(gui, "run", side_effect=["4 1 2 30 30.01 12\n", "0 1 2 31 31.01 13\n"]), patch("builtins.print"):
            with gui.stable_desktop("drive", "trim", editor_pid=17) as evidence:
                pass
        self.assertEqual(evidence["foreground_change"], [4, 0])
        self.assertEqual(evidence["cursor_check"], "unchanged")

    def test_cursor_movement_without_user_hid_fails_even_after_another_app_switch(self):
        with patch.object(gui, "run", side_effect=["4 620.5 233.25 30 30.01 12\n", "5 621.5 233.25 31 31.01 13\n"]), patch("builtins.print"):
            with self.assertRaisesRegex(RuntimeError, "cursor moved without user HID input"):
                with gui.stable_desktop("drive", "trim", editor_pid=17):
                    pass

    def test_hid_between_cursor_and_end_of_desktop_sample_is_not_missed(self):
        before = {"frontmost_pid": 4, "cursor": [1, 2], "uptime": 30.,
                  "hid_sampled_at": 30.001, "hid_idle_seconds": 12.}
        after = {"frontmost_pid": 4, "cursor": [3, 4], "uptime": 30.005,
                 "hid_sampled_at": 30.012, "hid_idle_seconds": 0.010}
        with patch.object(gui, "desktop", side_effect=[before, after]):
            with gui.stable_desktop("drive", "trim", editor_pid=17) as evidence:
                pass
        self.assertEqual(evidence["cursor_check"], "user active; cursor check skipped")

    def test_activation_between_samples_fails_even_after_another_app_takes_focus(self):
        log = Mock()
        log.read_text.side_effect = ["ready\n", "ready\n17\n5\n"]
        watcher = Mock(**{"poll.return_value": None})
        with patch.object(gui, "ACTIVATIONS", (watcher, log)), patch.object(
            gui, "run", side_effect=["4 620.5 233.25 30 30.01 12\n", "5 621.5 233.25 31 31.01 0.2\n"]
        ):
            with self.assertRaisesRegex(RuntimeError, "Plastic activated after trim"):
                with gui.stable_desktop("drive", "trim", editor_pid=17):
                    pass

    def test_only_normal_preview_launch_can_activate(self):
        main = gui.ROOT / "crates/plastic-preview/src/main.rs"
        normal_launch = re.compile(r"(?m)^        if !no_activate \{\n            cx\.activate\(true\);\n        \}$")
        self.assertEqual(len(normal_launch.findall(main.read_text())), 1)
        # PID-targeted posts can activate Plastic, just like global posts.
        banned = re.compile(
            r"\bCGWarpMouseCursorPosition\b|\bCGEventPost\w*\b|"
            r"\b(?:postToPid|postToPSN)\b|"
            r"\bactivateIgnoringOtherApps\w*|\bset\s+frontmost\b|"
            r"\.\s*activate\s*\(|\bNSApp\s+(?:\w+\s+)*activate\b|"
            r'["\']activate["\']',
            re.IGNORECASE,
        )
        sources = (gui.ROOT / "crates/plastic-preview", SCRIPT.parent)
        violations = []
        for root in sources:
            for path in root.rglob("*"):
                if path == pathlib.Path(__file__) or path.suffix not in {".rs", ".swift", ".py", ".c", ".m", ".mm", ".h", ".sh", ".js", ".mjs", ".applescript"}:
                    continue
                program = path.read_text()
                if path == main:
                    program = normal_launch.sub("\n\n", program)
                for line, source in enumerate(program.splitlines(), 1):
                    if path.name == "d1b_audio.rs" and source.strip() == "window.activate(request[0] != 0);":
                        continue
                    if banned.search(source) or (root == SCRIPT.parent and re.search(r"\.\s*post\s*\(", source)):
                        violations.append(f"{path.relative_to(gui.ROOT)}:{line}: {source.strip()}")
        self.assertEqual(violations, [])

    def test_output_must_be_empty_and_existing_files_are_preserved(self):
        with tempfile.TemporaryDirectory(prefix="plastic-gui-proof-test-") as root:
            out = pathlib.Path(root) / "proof"
            out.mkdir()
            sentinel = out / "session.mp4"
            sentinel.write_bytes(b"keep")
            with self.assertRaisesRegex(RuntimeError, "fresh, empty"):
                gui.prepare_output_dir(out)
            self.assertEqual(sentinel.read_bytes(), b"keep")

    def test_output_outside_system_temp_is_rejected(self):
        with self.assertRaisesRegex(RuntimeError, "system temp"):
            gui.prepare_output_dir(pathlib.Path.cwd())

    def test_only_step_cleans_pass_and_keeps_failure_or_opt_out(self):
        with tempfile.TemporaryDirectory(prefix="plastic-cleanup-test-") as scratch:
            for mode, code, kept in [
                ("passed", 0, False), ("failed", 1, True),
                ("opt-out", 0, True), ("explicit", 0, True),
            ]:
                with self.subTest(mode=mode):
                    args = ["run.py", "--only", "app-context-and-seek"]
                    if mode == "opt-out":
                        args.append("--keep-temp")
                    if mode == "explicit":
                        args.append(str(pathlib.Path(scratch) / "requested-output"))

                    def short_step(args, parser):
                        self.assertEqual(args.only, "app-context-and-seek")
                        (gui.OUT / "report.json").write_text("short proof")
                        raise gui.FinishedStep(code == 0)

                    log = io.StringIO()
                    with patch.object(gui.tempfile, "tempdir", scratch), patch.object(
                        gui.sys, "argv", args
                    ), patch.multiple(gui, OUT=None, ONLY=None, OUTPUT_READY=False), patch.object(
                        gui, "prepare_and_run", side_effect=short_step
                    ), redirect_stdout(log):
                        self.assertEqual(gui.main(), code)
                        self.assertEqual(gui.OUT.exists(), kept)
                        message = "Kept GUI proof output" if kept else "Removed GUI proof temp directory"
                        self.assertIn(f"{message}: {gui.OUT}", log.getvalue())
                        if kept:
                            self.assertEqual((gui.OUT / "report.json").read_text(), "short proof")

    def test_setup_error_keeps_temp_and_prints_path(self):
        with tempfile.TemporaryDirectory(prefix="plastic-cleanup-test-") as scratch:
            log = io.StringIO()
            with patch.object(gui.tempfile, "tempdir", scratch), patch.object(
                gui.sys, "argv", ["run.py", "--only", "app-context-and-seek"]
            ), patch.multiple(gui, OUT=None, ONLY=None, OUTPUT_READY=False), patch.object(
                gui, "prepare_and_run", side_effect=RuntimeError("fixture setup failed")
            ), redirect_stdout(log):
                with self.assertRaisesRegex(RuntimeError, "fixture setup failed"):
                    gui.main()
                self.assertTrue(gui.OUT.is_dir())
                self.assertIn(f"Kept GUI proof output: {gui.OUT}", log.getvalue())

    def test_session_video_does_not_write_before_output_validation(self):
        with tempfile.TemporaryDirectory(prefix="plastic-gui-proof-test-") as root:
            out = pathlib.Path(root)
            (out / "video-frames").mkdir()
            (out / "video-frames" / "00000.png").write_bytes(b"fixture")
            old_out, old_ready = gui.OUT, gui.OUTPUT_READY
            try:
                gui.OUT, gui.OUTPUT_READY = out, False
                with patch.object(gui, "run") as run:
                    gui.session_video()
                    run.assert_not_called()
                self.assertFalse((out / "session.mp4").exists())
            finally:
                gui.OUT, gui.OUTPUT_READY = old_out, old_ready

    def test_cache_environment_selects_isolated_directory(self):
        with tempfile.TemporaryDirectory(prefix="plastic-gui-cache-test-") as root:
            selected = pathlib.Path(root) / "code-cache"
            env = gui.code_cache_env(selected)
            self.assertEqual(pathlib.Path(env["PLASTIC_CODE_CACHE"]), selected.resolve())

    def test_waveform_wait_finds_a_file_published_after_the_first_poll(self):
        with tempfile.TemporaryDirectory(prefix="plastic-gui-wave-test-") as root:
            cache = pathlib.Path(root)
            (cache / "legacy.peaks.json").write_text("[0.5, 0.6]")
            published = cache / "new.peaks.json"
            with patch.object(gui.time, "sleep", side_effect=lambda _: published.write_text("[2, [0.5]]")) as poll:
                self.assertEqual(gui.wait_for_waveform(cache), published)
            poll.assert_called_once()

    def test_click_uses_live_target_and_waits_for_first_render(self):
        editor = gui.Editor.__new__(gui.Editor)
        editor.drive = Mock()
        editor.settle = Mock()
        state = {"renders": 5, "geometry": {"viewport": [1280, 900], "targets": {"export_go": [106, 120]}}}
        moved = {"renders": 6, "geometry": {"viewport": [1280, 900], "targets": {"export_go": [106, 156]}}}
        with patch.object(gui, "app", side_effect=[state, moved, {"renders": 6}, {"renders": 7}]) as app:
            editor.click_target("export_go")
        self.assertEqual(editor.drive.call_args_list, [call("move", 106, 120), call("click", 106, 156, prime=False)])
        self.assertEqual(app.call_count, 4)

    def test_window_capture_falls_back_without_changing_targets(self):
        editor = gui.Editor.__new__(gui.Editor)
        editor.proc = Mock(pid=17, **{"poll.return_value": None})
        denied = RuntimeError("could not create image from window")
        with patch.object(gui, "DRIVE", "drive", create=True), patch("builtins.print"):
            with patch.object(gui, "run", side_effect=[denied, ""]) as run:
                self.assertEqual(editor.capture("proof.png"), "")
            self.assertEqual(run.call_args_list, [call("drive", "shot", 17, "proof.png"),
                                                  call("drive", "shot-independent", 17, "proof.png")])
            editor.proc.poll.return_value = 1
            with patch.object(gui, "run", side_effect=denied) as run:
                with self.assertRaisesRegex(RuntimeError, "could not create image"):
                    editor.capture("proof.png")
            run.assert_called_once_with("drive", "shot", 17, "proof.png")

    def test_targeted_run_keeps_only_the_target_screenshot(self):
        class Editor:
            def drive(self, action, path):
                if action != "shot":
                    raise AssertionError(action)
                path.write_bytes(b"window")

        with tempfile.TemporaryDirectory(prefix="plastic-gui-proof-test-") as root:
            out = pathlib.Path(root)
            with patch.multiple(gui, OUT=out, ONLY="trim", steps=[]):
                setup = gui.observe_step("setup", Editor(), lambda: (True, "ready"), 0)
                trim = gui.observe_step("trim", Editor(), lambda: (True, [2, 7]), 0)
            self.assertEqual(setup, (None, True, "ready"))
            self.assertEqual(trim, (out / "00-trim.png", True, [2, 7]))
            self.assertEqual([(p.name, p.read_bytes()) for p in out.iterdir()],
                             [("00-trim.png", b"window")])

    def test_modifier_click_retries_only_an_unchanged_selection(self):
        editor = gui.Editor.__new__(gui.Editor)
        editor.x = Mock(return_value=250)
        editor.row_y = Mock(return_value=45)
        editor.drive = Mock()
        with patch.object(gui, "app", return_value={"selections": ["title"]}), patch.object(
            gui, "wait_for", side_effect=[AssertionError(), [{"title", "caption"}]]
        ), patch("builtins.print"):
            editor.select_clip(6.0, 2, "caption", extend=True)
        self.assertEqual(editor.drive.call_args_list, [call("click", 250, 45, "cmd")] * 2)
        editor.drive.reset_mock()
        with patch.object(gui, "app", side_effect=[{"selections": ["title"]}, {"selections": ["wrong"]}]):
            with self.assertRaisesRegex(AssertionError, "clicked caption"):
                editor.select_clip(6.0, 2, "caption", extend=True)
        editor.drive.assert_called_once_with("click", 250, 45, "cmd")

    def test_benchmark_never_removes_a_shared_cache_sentinel(self):
        with tempfile.TemporaryDirectory(prefix="plastic-gui-bench-test-") as root:
            root = pathlib.Path(root)
            original = root / ".local/work/mah4.plastic"
            original.mkdir(parents=True)
            (original / "project.json").write_text(json.dumps({"project": {"media": {}}}))
            fake_home = root / "fake-home"
            shared = fake_home / "Library" / "Caches" / "plastic" / "code"
            sentinel_dir = shared / "warm-key"
            sentinel_dir.mkdir(parents=True)
            sentinel = sentinel_dir / "keep.png"
            sentinel.write_bytes(b"warm cache")
            out = root / "proof"
            out.mkdir()
            report = {
                "seek_ms": {"p50": 1, "p95": 1, "max": 1},
                "seeks_completed": 10,
                "frames": 590,
                "frames_shown_missing_graphics": 0,
                "temporary_code_cache": [str(sentinel_dir)],
            }
            def launch(args, stdout, stderr, env, stdin, start_new_session, pass_fds):
                self.assertIn("--no-activate", args)
                self.assertTrue(start_new_session)
                self.assertEqual(stdin, gui.subprocess.PIPE)
                self.assertEqual(pass_fds, (int(env["PLASTIC_PROOF_INPUT_FD"]),))
                self.assertEqual(env["PLASTIC_PROOF_STDIN_LEASE"], "1")
                selected = pathlib.Path(env["PLASTIC_CODE_CACHE"])
                self.assertEqual(selected.parent.parent, out.resolve())
                self.assertEqual(selected.name, "code-cache")
                self.assertNotEqual(selected, shared)
                self.assertTrue(pathlib.Path(args[1]).is_relative_to(out))
                self.assertEqual(env["PLASTIC_GUI_MIN_IDLE_SECONDS"], "600")
                stdout.write(json.dumps(report))
                return Mock(pid=173, returncode=0)

            desk = {"frontmost_pid": 4, "cursor": [620.5, 233.25], "uptime": 30.,
                    "hid_sampled_at": 30., "hid_idle_seconds": 12.}
            with patch.object(gui, "require_hid_idle"), patch.object(
                gui, "require_workflow_idle"
            ) as workflow_idle, patch.multiple(
                gui, ROOT=root, OUT=out, DRIVE="drive", EDITOR_PIDS=set(), create=True
            ), patch.object(
                gui, "bench_preflight", return_value={"cpu_idle_percent": 95}
            ), patch.object(gui, "desktop", return_value=desk), patch.dict(
                gui.os.environ, PLASTIC_BENCH_PROJECT=str(original)
            ), patch.object(gui.EditorProcess, "signal_group", return_value=False), patch.object(
                gui.subprocess, "Popen", side_effect=launch
            ) as child, patch("builtins.print"):
                self.assertEqual(gui.bench_fixture(), 0)
                self.assertEqual([c.args[0][c.args[0].index("--at") + 1] for c in child.call_args_list], ["18", "600"])
                self.assertEqual(workflow_idle.call_count, 2)
            self.assertEqual(sentinel.read_bytes(), b"warm cache")

    def test_benchmark_rejects_each_regression(self):
        good = {"frames": 590, "frames_shown_missing_graphics": 0, "seeks_completed": 10, "seek_ms": {"p95": 200}}
        self.assertTrue(gui.bench_passes(good))
        for changed in ({"frames": 589}, {"frames_shown_missing_graphics": 1}, {"seeks_completed": 9},
                        {"seek_ms": {"p95": 200.1}}, {"seek_ms": {"p95": None}}, {"error": "timeout"}):
            with self.subTest(changed=changed):
                self.assertFalse(gui.bench_passes(good | changed))


class FreeSpaceFloorTests(unittest.TestCase):
    def check(self, free_gib, env):
        usage = Mock(free=int(free_gib * 1024**3))
        with patch.dict(gui.os.environ, env, clear=False), patch.object(gui.shutil, "disk_usage", return_value=usage):
            gui.require_free_space(pathlib.Path("/tmp"))

    def test_default_floor_is_30_gib(self):
        with patch.dict(gui.os.environ, {}, clear=False):
            gui.os.environ.pop("PLASTIC_GUI_MIN_FREE_GIB", None)
            self.check(30.5, {})
            with self.assertRaisesRegex(RuntimeError, "needs 30 GiB free; 29.5 GiB remain"):
                self.check(29.5, {})

    def test_floor_follows_the_environment(self):
        self.check(36, {"PLASTIC_GUI_MIN_FREE_GIB": "35"})
        with self.assertRaisesRegex(RuntimeError, "needs 35 GiB free"):
            self.check(34, {"PLASTIC_GUI_MIN_FREE_GIB": "35"})

    def test_bad_floor_values_are_rejected(self):
        for raw in ("abc", "0", "-5", "nan"):
            with self.subTest(raw=raw), self.assertRaisesRegex(RuntimeError, "PLASTIC_GUI_MIN_FREE_GIB"):
                self.check(100, {"PLASTIC_GUI_MIN_FREE_GIB": raw})


class BenchmarkSafetyTests(unittest.TestCase):
    def test_benchmark_editor_launch_refuses_quiet_mode_before_start(self):
        with tempfile.TemporaryDirectory(prefix="plastic-bench-quiet-test-") as root:
            root = pathlib.Path(root)
            quiet = root / ".local/quiet.flag"
            quiet.parent.mkdir()
            quiet.touch()
            with patch.object(gui, "ROOT", root), patch.object(
                gui, "require_hid_idle"
            ), patch.object(gui.subprocess, "Popen") as launch:
                with self.assertRaisesRegex(RuntimeError, "quiet mode is active"):
                    gui.EditorProcess(["plastic-preview", "project.plastic", "--bench"], env={})
                launch.assert_not_called()


if __name__ == "__main__":
    unittest.main()
