"""macOS regression: python3 bench-input.py <release-preview-bin> <mah4.plastic>."""

import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time


def wait_for_playback(project, proc):
    deadline = time.monotonic() + 25
    while proc.poll() is None and time.monotonic() < deadline:
        try:
            state = json.loads((project / ".plastic/app.json").read_text())
        except FileNotFoundError:
            state = {}
        if state.get("playing") and 24.0 <= state["playhead"] < 25.0:
            return
        time.sleep(0.025)
    raise AssertionError("preview did not pass 24 seconds during playback")


def run(binary, fixture):
    with tempfile.TemporaryDirectory(prefix="plastic-bench-input-") as directory:
        root = Path(directory)
        driver = root / "click"
        subprocess.run(["swiftc", Path(__file__).with_suffix(".swift"), "-o", driver], check=True)
        project = root / "mah4.plastic"
        shutil.copytree(fixture, project, ignore=shutil.ignore_patterns(".plastic", ".revs"))
        env = dict(os.environ, PLASTIC_CODE_CACHE=str(root / "code-cache"), PLASTIC_SEEK_TRACE="1")
        with (root / "trace").open("w+") as trace:
            proc = subprocess.Popen(
                [binary, project, "--bench", "--at", "18", "--seconds", "10", "--warm"],
                stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=trace, text=True,
                env=env, start_new_session=True,
            )
            try:
                wait_for_playback(project, proc)
                tracks = len(json.loads((project / "project.json").read_text())["project"]["tracks"])
                subprocess.run([driver, str(proc.pid), str(20 + 28 * tracks + 6 - 10)], check=True, timeout=5)
                stdout, _ = proc.communicate(timeout=70)
                report = json.loads(stdout.splitlines()[-1])
                print(json.dumps(report))
                if proc.returncode != 0 or report["frames"] < 590 or report["seeks_completed"] != 10:
                    raise AssertionError("a timeline click disrupted the playback benchmark")
            except Exception:
                trace.seek(0)
                print(trace.read(), file=sys.stderr)
                raise
            finally:
                if proc.poll() is None:
                    os.killpg(proc.pid, signal.SIGINT)
                    proc.wait(timeout=10)


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
