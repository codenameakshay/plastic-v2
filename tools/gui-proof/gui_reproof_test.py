from contextlib import nullcontext, redirect_stderr
import io
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import critical_gui_steps
import run as gui
from critical_gui_steps import trash_failure, trash_recovery


class DisposableTrash:
    def __init__(self, root, move):
        self.OUT = root / "proof"
        self.OUT.mkdir()
        self.trash = root / "Trash"
        self.trash.mkdir()
        self.BIN = root / "bin"
        self.DRIVE = root / "drive"
        self.move = move
        self.removals = []
        self.original = None

    def run(self, *args, timeout):
        if args[:3] == (self.BIN / "plastic", "project", "create"):
            original = args[-1]
            self.original = original
            (original / "media").mkdir(parents=True)
            (original / "project.json").write_text("{}")
            (original / "media" / "clip.bin").write_bytes(b"original media")
            return "{}"
        if args[:3] == (self.DRIVE, "trash-root", 0):
            return str(self.trash)
        if args[:3] == (self.BIN / "plastic", "project", "rm"):
            copy = args[3]
            self.removals.append(copy)
            self.move(copy, self.trash / copy.name)
            return json.dumps({"trashed": str(copy)})
        raise AssertionError(f"unexpected verifier command: {args}")


class GuiReproofTests(unittest.TestCase):
    def test_r4_title_edit_uses_only_the_owned_editor_mailbox(self):
        proof = Mock()
        proof.app.return_value = {"pid": 73}
        proof.command.return_value = {"dirty": True}
        editor = Mock(capture_only=True, input=None)
        editor.proc.pid = 73
        editor.proc.poll.return_value = None
        editor.proc.child.args = ["plastic-preview", "--no-activate"]

        with patch.object(gui.r4_live_steps, "require_idle"):
            gui.r4_live_steps.add_title(proof, editor)
            editor.input = Mock()
            with self.assertRaises(AssertionError):
                gui.r4_live_steps.add_title(proof, editor)

        proof.command.assert_called_once_with("proof_add_title", pid=73)
        editor.drive.assert_not_called()
        editor.input.assert_not_called()

    def test_retired_pid_input_is_rejected_before_proof_setup(self):
        with patch.dict(os.environ, {"PLASTIC_GUI_PID_INPUT": "1"}), patch.object(
            sys, "argv", ["run.py", "--only", "app-context-and-seek"]
        ), patch.object(gui.tempfile, "mkdtemp", side_effect=AssertionError("proof setup started")) as allocate, patch.multiple(
            gui, ONLY=None, CAPTURE_ONLY=False, OUTPUT_READY=False
        ), redirect_stderr(io.StringIO()) as stderr:
            with self.assertRaises(SystemExit) as rejected:
                gui.proof_main()
            self.assertEqual(rejected.exception.code, 2)
            self.assertIn("PID-targeted input is disabled", stderr.getvalue())
            allocate.assert_not_called()

    def test_targeted_app_seek_defaults_to_capture_only(self):
        with tempfile.TemporaryDirectory() as path, patch.dict(os.environ), patch.object(
            sys, "argv", ["run.py", "--only", "app-context-and-seek", path]
        ), patch.multiple(gui, CAPTURE_ONLY=False, ONLY=None, OUT=None, OUTPUT_READY=False):
            os.environ.pop("PLASTIC_GUI_CAPTURE_ONLY", None)
            os.environ.pop("PLASTIC_GUI_PID_INPUT", None)

            def observe(*_args):
                self.assertTrue(gui.CAPTURE_ONLY)
                editor = gui.Editor.__new__(gui.Editor)
                editor.capture_only = gui.CAPTURE_ONLY
                with self.assertRaisesRegex(RuntimeError, "cannot send click"):
                    editor.drive("click", 10, 10)
                return 0

            with patch.object(gui, "run_and_close", side_effect=observe):
                self.assertEqual(gui.proof_main(), 0)

    def test_focus_recording_has_no_native_swift_fallback(self):
        cases = {}

        def case(name):
            return lambda fn: cases.setdefault(name, fn)

        critical_gui_steps.register(case, None, None, None, None, None, None)
        with tempfile.TemporaryDirectory() as path:
            root = Path(path).resolve()
            binary = root / "plastic"
            binary.touch()
            fallback = root / "swift"
            fallback.touch(mode=0o700)

            def run(*args, **kwargs):
                if args[:3] == (binary, "project", "create"):
                    args[-1].mkdir()
                    return "{}"
                cli_copy = args[0]
                recorder = cli_copy.with_name("swift")
                recorder.unlink()
                self.assertIsNone(shutil.which("swift", path=kwargs["env"]["PATH"]))
                raise RuntimeError("focus recorder unavailable")

            proof = SimpleNamespace(OUT=root, BIN=root, ROOT=gui.ROOT, DRIVE=root / "drive",
                                    run=run, stable_desktop=lambda *_: nullcontext())
            with patch.dict(os.environ, PATH=str(root)), self.assertRaisesRegex(
                RuntimeError, "focus recorder unavailable"
            ):
                cases["app-focus-request"](SimpleNamespace(proof=proof))

    def test_trash_receipt_requires_the_copy_to_move(self):
        with tempfile.TemporaryDirectory() as path:
            proof = DisposableTrash(Path(path).resolve(), lambda source, target: None)
            with self.assertRaisesRegex(AssertionError, "left the copy in its original location"):
                trash_recovery(proof)

    def test_trash_receipt_restores_the_same_bundle(self):
        for corrupt in (False, True):
            with self.subTest(corrupt=corrupt), tempfile.TemporaryDirectory() as path:
                def move(source, target):
                    source.rename(target)
                    if corrupt:
                        (target / "media" / "clip.bin").write_bytes(b"different media")

                proof = DisposableTrash(Path(path).resolve(), move)
                if corrupt:
                    with self.assertRaisesRegex(AssertionError, "Trash item has different contents"):
                        trash_recovery(proof)
                else:
                    passed, detail = trash_recovery(proof)
                    self.assertTrue(passed and detail["restored"])
                self.assertEqual(list(proof.trash.iterdir()), [])
                copy, = proof.removals
                self.assertTrue(copy.is_relative_to(proof.OUT))
                self.assertNotEqual(copy, proof.original)
                expected = b"different media" if corrupt else b"original media"
                self.assertEqual((copy / "media" / "clip.bin").read_bytes(), expected)
                self.assertEqual((proof.original / "media" / "clip.bin").read_bytes(), b"original media")

    def test_trash_refuses_a_copy_redirected_after_lookup(self):
        with tempfile.TemporaryDirectory() as path:
            root = Path(path).resolve()
            proof = DisposableTrash(root, lambda source, target: source.rename(target))
            real_project = root / "Keep.plastic"
            real_project.mkdir()
            (real_project / "project.json").write_bytes(b"keep me")
            run = proof.run

            def redirect(*args, **kwargs):
                if args[:3] == (proof.DRIVE, "trash-root", 0):
                    copy = args[3]
                    copy.rename(copy.with_suffix(".saved"))
                    copy.symlink_to(real_project, target_is_directory=True)
                return run(*args, **kwargs)

            proof.run = redirect
            with self.assertRaisesRegex(AssertionError, "redirected path"):
                trash_recovery(proof)
            self.assertEqual(proof.removals, [])
            self.assertEqual((real_project / "project.json").read_bytes(), b"keep me")
            self.assertEqual(list(proof.trash.iterdir()), [])

    def test_denied_trash_must_preserve_the_whole_copy(self):
        with tempfile.TemporaryDirectory() as path:
            proof = DisposableTrash(Path(path).resolve(), None)

            def deny(command, **_kwargs):
                copy = command[6]
                self.assertTrue(copy.is_relative_to(proof.OUT))
                if command[-1] == "--yes":
                    (copy / "media" / "clip.bin").write_bytes(b"modified despite denial")
                    return SimpleNamespace(returncode=1, stderr="Operation not permitted")
                return SimpleNamespace(returncode=1, stderr="pass --yes")

            with patch.object(critical_gui_steps.subprocess, "run", side_effect=deny):
                with self.assertRaisesRegex(AssertionError, "denial changed the bundle"):
                    trash_failure(proof)
            self.assertEqual((proof.original / "media" / "clip.bin").read_bytes(), b"original media")

    def test_restore_refuses_a_redirected_destination(self):
        with tempfile.TemporaryDirectory() as path:
            root = Path(path).resolve()
            outside = root / "outside"
            outside.mkdir()

            def redirect_after_move(copy, moved):
                copy.rename(moved)
                copy.parent.rename(copy.parent.with_suffix(".saved"))
                copy.parent.symlink_to(outside, target_is_directory=True)

            proof = DisposableTrash(root, redirect_after_move)
            with self.assertRaisesRegex(AssertionError, "restore directory was redirected"):
                trash_recovery(proof)
            self.assertEqual(list(outside.iterdir()), [])
            copy, = proof.removals
            self.assertEqual((proof.trash / copy.name / "media" / "clip.bin").read_bytes(), b"original media")
