"""An editor killed by a signal leaves a trace in <project>/.plastic/editor.log. Invisible, capture-only."""

import os
import signal
import subprocess
import time

import r5_gui_steps as r5
from bf22_stabilize_ui import editor, fixture

STEP = "editor-exit-log"


def exercise(proof):
    bundle = fixture(proof, STEP)
    ed, ui = editor(proof)
    try:
        state = proof.wait_for(lambda: s if (s := proof.app())["revision"] and s["frame"] is not None else None)
        pid, frame, revision = state["pid"], state["frame"], state["revision"]
        r5.capture(ui, STEP)
        os.kill(pid, signal.SIGTERM)
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            # The runner reaps the editor only at quit, so a dead editor is a zombie until then.
            state = subprocess.run(["/bin/ps", "-o", "stat=", "-p", str(pid)], capture_output=True, text=True).stdout
            if not state.strip() or state.strip().startswith("Z"):
                break
            time.sleep(0.05)
        else:
            raise AssertionError("the editor ignored SIGTERM")
        lines = (bundle / ".plastic/editor.log").read_text().splitlines()
        start = next(line for line in lines if f" start pid {pid} " in line)
        assert " pgid " in start and " sid " in start and " build " in start, start
        exit_line = next(line for line in lines if " signal 15" in line)
        words = exit_line.split()
        assert words[words.index("frame") + 1] == str(frame), (exit_line, frame)
        assert int(words[words.index("revision") + 1], 16) == int(revision[:16], 16), (exit_line, revision)
        return {"start": start, "exit": exit_line, "os_input": False}
    finally:
        ed.quit()
