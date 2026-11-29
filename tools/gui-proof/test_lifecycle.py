"""Process-level regressions for the real, background-only editor."""
import contextlib
import json
import os
import pathlib
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest

import run as gui


CAPTURE_ONLY = os.environ.get("PLASTIC_GUI_CAPTURE_ONLY") == "1"
STEP = "app-context-and-seek" if CAPTURE_ONLY else "split-at-playhead"


def fixture(mode):
    if driver := os.environ.pop("PLASTIC_LIFECYCLE_TEST_DRIVER", None):
        gui.compile_driver = lambda destination: shutil.copy2(driver, destination)
    if mode == "pass":
        return gui.main()

    def observe(name, editor, check, delay):
        assert name == STEP and editor is not None
        (gui.OUT / "step-started").write_text(str(editor.proc.pid))
        if mode == "raise":
            raise RuntimeError("injected step exception")
        if mode == "fail":
            return None, False, "injected failed check"
        time.sleep(120)
        raise AssertionError("the fixture should have been stopped")

    gui.observe_step = observe
    return gui.main()


def editors(out, project="p.plastic"):
    pattern = r"plastic-preview .*" + re.escape(str(out / project)) + r"( |$)"
    found = subprocess.run(["pgrep", "-f", pattern], capture_output=True, text=True)
    if found.returncode not in (0, 1):
        raise RuntimeError(found.stderr)
    return [int(pid) for pid in found.stdout.split()]


class EditorLifecycleTests(unittest.TestCase):
    _driver = None

    @classmethod
    def driver(cls):
        if cls._driver is None:
            scratch = tempfile.TemporaryDirectory(prefix="plastic-lifecycle-driver-")
            cls.addClassCleanup(scratch.cleanup)
            path = pathlib.Path(scratch.name).resolve() / "drive"
            gui.require_free_space(path.parent)
            gui.require_hid_idle(os.environ)
            gui.compile_driver(path)
            cls._driver = path
        return cls._driver

    def clean_up_editors(self, out):
        # Keep a failed regression from leaving a real editor behind.
        for pid in editors(out):
            with contextlib.suppress(ProcessLookupError):
                os.kill(pid, signal.SIGKILL)

    @contextlib.contextmanager
    def proof(self, mode=None):
        with tempfile.TemporaryDirectory(prefix="plastic-gui-reap-") as root:
            root = pathlib.Path(root).resolve()
            out, log = root / "proof", root / "runner.log"
            # The deadline measures the editor lifecycle, not six Swift builds.
            env = dict(os.environ, PLASTIC_LIFECYCLE_TEST_DRIVER=str(self.driver()))
            with log.open("w") as stream:
                proc = subprocess.Popen(
                    [sys.executable, "-B", __file__, "--fixture", mode or "pass", "--only", STEP, str(out)],
                    env=env, stdout=stream, stderr=subprocess.STDOUT,
                )
            try:
                yield proc, out, log
            except (AssertionError, subprocess.TimeoutExpired) as error:
                raise AssertionError(f"{error}\nRunner log:\n{log.read_text()}") from error
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    try:
                        proc.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                        proc.wait(timeout=5)
                self.clean_up_editors(out)

    def assert_reaped(self, out, seconds=0):
        deadline = time.monotonic() + seconds
        while (remaining := editors(out)) and time.monotonic() < deadline:
            time.sleep(0.05)
        self.assertEqual(remaining, [], f"editor outlived {out}: {remaining}")

    def test_editor_reaped_after_short_step_passes(self):
        with self.proof() as (proc, out, log):
            self.assertEqual(proc.wait(timeout=60), 0, log.read_text())
            report = json.loads((out / "report.json").read_text())
            self.assertEqual((report["passed"], report["of"], report["steps"][0]["step"]), (1, 1, STEP))
            self.assert_reaped(out)

    def test_editor_reaped_after_failed_check(self):
        with self.proof("fail") as (proc, out, log):
            self.assertEqual(proc.wait(timeout=60), 1, log.read_text())
            self.assertIn(f"FAIL {STEP}: injected failed check", log.read_text())
            self.assert_reaped(out)

    def test_editor_reaped_after_step_raises(self):
        with self.proof("raise") as (proc, out, log):
            self.assertEqual(proc.wait(timeout=60), 1, log.read_text())
            self.assertIn("RuntimeError: injected step exception", log.read_text())
            self.assert_reaped(out)

    def assert_signal_reaps_editor(self, signum, status):
        with self.proof("pause") as (proc, out, log):
            marker = out / "step-started"
            gui.wait_for(lambda: proc.poll() is not None or marker.stat().st_size > 0, seconds=60)
            self.assertIsNone(proc.poll(), log.read_text())
            pid = int(marker.read_text())
            self.assertEqual(editors(out), [pid])
            self.assertEqual(os.getpgid(pid), pid)
            proc.send_signal(signum)
            self.assertEqual(proc.wait(timeout=5), status, log.read_text())
            self.assert_reaped(out, seconds=3 if signum == signal.SIGKILL else 0)

    def test_editor_reaped_on_sigterm_mid_step(self):
        self.assert_signal_reaps_editor(signal.SIGTERM, 143)

    def test_editor_reaped_on_sigint_mid_step(self):
        self.assert_signal_reaps_editor(signal.SIGINT, 130)

    def test_editor_lease_reaps_on_runner_sigkill(self):
        self.assert_signal_reaps_editor(signal.SIGKILL, -signal.SIGKILL)

    @unittest.skipIf(CAPTURE_ONLY, "benchmark uses the legacy proof-window socket")
    def test_benchmark_editor_lease_reaps_on_runner_sigkill(self):
        runner = """
import contextlib, os, pathlib, sys
import run as gui
gui.OUT = pathlib.Path(sys.argv[1])
gui.DRIVE = None
gui.stable_desktop = lambda *_: contextlib.nullcontext({})
gui.assert_desktop = lambda *_: None
gui.bench_preflight = dict
copy = gui.copied_project
def block_before_open(original, target):
    copy(original, target)
    (target / '.plastic').mkdir()
    os.mkfifo(target / '.plastic' / 'app.json')
gui.copied_project = block_before_open
gui.bench_fixture()
"""
        with tempfile.TemporaryDirectory(prefix="plastic-bench-lease-") as root:
            out = pathlib.Path(root).resolve()
            source = out / "source.plastic"
            gui.run(gui.BIN / "plastic", "project", "create", "lease-fixture", "--out", source)
            with (out / "runner.log").open("w+") as log:
                proc = subprocess.Popen(
                    [sys.executable, "-B", "-c", runner, str(out)], cwd=pathlib.Path(__file__).parent,
                    env=dict(os.environ, PLASTIC_BENCH_PROJECT=str(source)), stdout=log, stderr=log,
                )
                writer = None
                try:
                    def editor_is_reading():
                        fifo = next(out.glob("bench-*/fixture.plastic/.plastic/app.json"), None)
                        if fifo is not None:
                            return fifo.parents[1], os.open(fifo, os.O_WRONLY | os.O_NONBLOCK)

                    # The real editor reads this sidecar after setting up any lease,
                    # but before creating a window. Keep it blocked until the check ends.
                    project, writer = gui.wait_for(editor_is_reading)
                    self.assertEqual(len(editors(project.parent, project.name)), 1)
                    proc.kill()
                    self.assertEqual(proc.wait(timeout=5), -signal.SIGKILL)
                    deadline = time.monotonic() + 3
                    while (remaining := editors(project.parent, project.name)) and time.monotonic() < deadline:
                        time.sleep(0.05)
                    self.assertEqual(remaining, [], f"benchmark editor outlived runner: {remaining}")
                finally:
                    if proc.poll() is None:
                        proc.kill()
                        proc.wait(timeout=5)
                    for project in out.glob("bench-*/fixture.plastic"):
                        for pid in editors(project.parent, project.name):
                            with contextlib.suppress(ProcessLookupError):
                                os.kill(pid, signal.SIGKILL)
                    if writer is not None:
                        os.close(writer)

    def test_inherited_lease_env_does_not_change_a_non_proof_launch(self):
        with tempfile.TemporaryDirectory(prefix="plastic-lease-gate-") as root:
            missing = pathlib.Path(root) / "missing.plastic"
            env = os.environ.copy()
            env.pop("PLASTIC_PROOF_INPUT_FD", None)
            env.pop("PLASTIC_PROOF_STDIN_LEASE", None)
            # A normal missing-project launch opens the native recovery UI.
            # Benchmark mode still checks the active launch flags without recovery.
            for args in (["--bench"], ["--no-activate"]):
                with self.subTest(flags=args):
                    def launch(variables):
                        return subprocess.run(
                            [gui.BIN / "plastic-preview", missing, *args], env=variables,
                            stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=5,
                        )
                    normal = launch(env)
                    self.assertEqual(normal.returncode, 1, normal.stderr)
                    self.assertIn("project.json", normal.stderr)
                    other = launch(dict(env, PLASTIC_PROOF_STDIN_LEASE="1"))
                    self.assertEqual((other.returncode, other.stderr), (1, normal.stderr))

    def test_atexit_escalates_to_kill_a_term_resistant_helper(self):
        with tempfile.TemporaryDirectory(prefix="plastic-gui-atexit-") as root:
            out = pathlib.Path(root).resolve()
            self.addCleanup(self.clean_up_editors, out)
            preview = out / "plastic-preview"
            preview.write_text("""
import os, pathlib, signal, sys, time
out = pathlib.Path(sys.argv[1]).parent

def stop(*_):
    (out / "received-term").touch()
    sys.exit(0)

if os.fork() == 0:
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    (out / "helper-ready").write_text(str(os.getpid()))
else:
    signal.signal(signal.SIGTERM, stop)
    (out / "leader-ready").write_text(str(os.getpid()))
time.sleep(120)
""")
            runner = """
import os, pathlib, sys
import run as gui
out = pathlib.Path(sys.argv[1])
proc = gui.EditorProcess([sys.executable, out / "plastic-preview", out / "p.plastic"],
                         env=os.environ.copy(), stdout=gui.subprocess.DEVNULL,
                         stderr=gui.subprocess.DEVNULL)
gui.wait_for(lambda: all((out / (role + "-ready")).exists() for role in ("leader", "helper")))
# No finally: the atexit hook has to stop both processes.
"""
            result = subprocess.run(
                [sys.executable, "-B", "-c", runner, str(out)], cwd=pathlib.Path(__file__).parent,
                capture_output=True, text=True, timeout=15,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertTrue((out / "received-term").is_file(), result.stderr)
            self.assert_reaped(out, seconds=3)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--fixture"]:
        mode = sys.argv[2]
        del sys.argv[1:3]
        sys.exit(fixture(mode))
    unittest.main()
