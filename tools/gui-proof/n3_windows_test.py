"""N3 window lifecycle case, run by the existing capture-only proof harness."""

import fcntl
import json
import os
from pathlib import Path
import subprocess
import time
from contextlib import ExitStack

import r4_live_steps as live

STEP = "n3-windows"


def cli(proof, *args):
    proof.require_workflow_idle()
    return json.loads(proof.run(proof.BIN / "plastic", *args, timeout=70))


def state(project):
    return json.loads((project / ".plastic" / "app.json").read_text())


def mcp(proof, project, cmd, **args):
    return json.loads(live.mcp(proof, "app_command", project, cmd=cmd, **args)["content"][0]["text"])


def picture(proof, project, pid, label):
    proof.require_workflow_idle()
    with proof.stable_desktop(proof.DRIVE, label, pid):
        path = proof.OUT / f"{label}.png"
        try:
            proof.run(proof.DRIVE, "shot", pid, path, timeout=20)
        except RuntimeError:
            proof.require_workflow_idle()
            proof.run(proof.DRIVE, "shot-independent", pid, path, timeout=20)
        assert state(project)["pid"] == pid and path.stat().st_size > 0
        return path


def export_frame(proof, path, seconds):
    proof.require_workflow_idle()
    return subprocess.run(
        ["ffmpeg", "-nostdin", "-v", "error", "-ss", str(seconds), "-i", str(path),
         "-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1"],
        check=True, capture_output=True, timeout=12,
    ).stdout


def close_after_ack(proof, project, pid):
    directory = project / ".plastic"
    with (directory / "command.lock").open("a+b") as lock:
        # Simulate a slow mailbox reader without posting any desktop input.
        fcntl.flock(lock, fcntl.LOCK_EX)
        command_id = (state(project)["last_command"] or 0) + 1
        pending = directory / "proof-close.tmp"
        pending.write_text(json.dumps({"cmd": "close", "pid": pid, "id": command_id}))
        pending.replace(directory / "command.json")
        proof.wait_for(lambda: (row := state(project))["last_command"] == command_id
                       and row["closing"] and not row["command_error"])
        deadline = time.monotonic() + 1
        proof.wait_for(lambda: time.monotonic() > deadline)
        assert os.getpgid(pid) > 0, "editor exited before its client could read the acknowledgement"
    proof.wait_for(lambda: not cli(proof, "app", "context", project)["running"], seconds=8)


def exercise(proof):
    assert proof.CAPTURE_ONLY
    assert proof.run(proof.BIN / "plastic-preview", "--r4-proof-capability").strip() == "r4-proof"
    sources = []
    for color in ("red", "blue"):
        source = proof.OUT / f"{color}.mp4"
        proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                  f"color={color}:s=192x108:r=24:d=4", "-f", "lavfi", "-i",
                  "sine=frequency=440:sample_rate=48000:duration=4", "-c:v", "libx264",
                  "-threads", "1", "-c:a", "aac", "-pix_fmt", "yuv420p", source, timeout=30)
        sources.append(source)
    projects = [proof.OUT / f"project {n}.plastic" for n in range(5)]
    for n, project in enumerate(projects):
        cli(proof, "new", sources[int(n > 0)], "-o", project)

    with ExitStack() as stack:
        pids = {}

        def open_project(project):
            pid = stack.enter_context(proof.open_via_cli(project, "app", "open", project, "--at", "0.5"))
            proof.wait_for(lambda: state(project)["pid"] == pid and state(project)["displayed_playhead"] == 0.5)
            pids[project] = pid
            return pid

        front, other = projects[:2]
        first, second = open_project(front), open_project(other)
        assert first != second
        assert cli(proof, "app", "open", other)["already_open"] is True
        def window_order():
            return [(row["project"], row["pid"]) for row in cli(proof, "app", "context")["windows"]
                    if row["pid"] in pids.values()]
        expected_order = [(str(front), first), (str(other), second)]
        assert window_order() == expected_order

        with proof.stable_desktop(proof.DRIVE, "target background playback", second):
            assert mcp(proof, other, "play")["playing"]
            played = proof.wait_for(lambda: row if (row := state(other))["playing"]
                                    and row.get("proof_audio_callbacks", [0])[0] > 0
                                    and row["displayed_playhead"] > 0.65 else None)
            assert not played["active"] and played["proof_audio_callbacks"][1] == 0, played
            assert cli(proof, "app", "pause", other)["playing"] is False
        assert state(front)["playhead"] == 0.5 and not state(front)["playing"]
        picture(proof, other, second, "background-playing-result")

        proof.PROJECT_NAME = other.name
        cli(proof, "app", "seek", "0.5", other)
        disk_before = (other / "project.json").read_bytes()
        saved = proof.OUT / "saved.mov"
        live_out = proof.OUT / "live.mov"
        cli(proof, "app", "export", saved, other)
        assert proof.command("proof_add_title", pid=second)["dirty"]
        with proof.stable_desktop(proof.DRIVE, "export live background", second):
            started = mcp(proof, other, "export", out=str(live_out), noWait=True)
            result = proof.wait_for(
                lambda: row if (row := state(other)["background_export_result"])
                and row["command_id"] == started["command_id"] else None, seconds=30)
            assert result["state"] == "finished" and live_out.is_file(), result
            assert "Export complete" in Path(result["log_path"]).read_text()
            assert window_order() == expected_order, "background export raised an editor window"
        before, after = export_frame(proof, saved, 0.75), export_frame(proof, live_out, 0.75)
        assert len(before) == len(after) == 192 * 108 * 3
        white = lambda data: sum(min(data[i:i+3]) > 180 for i in range(0, len(data), 3))
        assert white(before) == 0 and white(after) >= 10, "live export did not render the unsaved title"
        for seconds in (0.25, 3.75):
            assert export_frame(proof, saved, seconds) == export_frame(proof, live_out, seconds)
        assert (other / "project.json").read_bytes() == disk_before
        assert state(front)["playhead"] == 0.5 and not state(front)["playing"]
        assert state(other)["prompt"] is None
        try:
            cli(proof, "app", "close", other)
        except RuntimeError as error:
            assert "unsaved edits" in str(error), error
        else:
            raise AssertionError("close discarded the unsaved title")

        for project in projects[2:-1]:
            open_project(project)
        cli(proof, "app", "seek", "0.5", front)
        before = proof.wait_for(lambda: row if (row := state(other))["displayed_playhead"] == 0.5
                                and row["dirty"] else None)
        open_project(projects[-1])

        def dormant_project():
            return next((project for project in projects
                         if state(project)["sleep_reason"] == "inactive"), None)

        asleep = proof.wait_for(dormant_project, seconds=15)
        assert asleep == other, f"evicted {asleep.name} instead of the least-recently used project"
        assert sum(not state(project)["asleep"] for project in projects) == 4
        dormant = state(asleep)
        assert dormant["resources"] == dict.fromkeys(dormant["resources"], 0), dormant
        assert cli(proof, "app", "context", asleep)["asleep"] is False
        awake = proof.wait_for(lambda: row if (row := state(asleep))["resources"]["picture_bytes"] > 0
                              and row["displayed_playhead"] == before["displayed_playhead"] else None)
        for key in ("pid", "frame", "playhead", "selection", "selections", "zoom", "dirty", "item_count", "revision"):
            assert awake[key] == before[key], (key, before[key], awake[key])
        assert (other / "project.json").read_bytes() == disk_before
        _, at, frame = live.look(proof, other, "unsaved-after-wake")
        assert at == before["playhead"] and white(live.read_frame(frame)) >= 10
        picture(proof, asleep, pids[asleep], "automatic-wake")

        clean = projects[-1]
        close_after_ack(proof, clean, pids[clean])
        assert mcp(proof, projects[-2], "close")["closed"]
        assert not cli(proof, "app", "context", projects[-2])["running"]
        assert cli(proof, "app", "context", other)["pid"] == second and state(other)["dirty"]
        return True, {"open_pids": list(pids.values()), "asleep_project": asleep.name,
                      "audio_callbacks_with_mix_and_output": played["proof_audio_callbacks"],
                      "unsaved_white_pixels_in_export": white(after), "closed": clean.name}


def run(proof):
    proof.step(STEP, None, lambda: exercise(proof), suite="n3-windows")
