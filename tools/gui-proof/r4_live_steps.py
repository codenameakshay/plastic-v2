"""Capture-only R4 proof. Build the proof editor with PLASTIC_BUILD_R4_PROOF=1
cargo build --release -p plastic-preview in a dedicated Cargo target directory.
Use PLASTIC_PROOF_BIN_DIR to point at the matching CLI and proof editor.
"""

import base64
import hashlib
import json
import subprocess
from pathlib import Path

from ui_steps import CapturedWindow


NAMES = {"r4-live-look", "r4-project-sleep"}


def require_no_quiet(proof):
    if (proof.ROOT / ".local/quiet.flag").exists():
        raise RuntimeError("quiet mode started during the R4 GUI proof")


def require_idle(proof):
    require_no_quiet(proof)
    proof.require_hid_idle({"PLASTIC_GUI_MIN_IDLE_SECONDS": "600"})


def command_output(proof, *args, **kwargs):
    require_idle(proof)
    return proof.run(proof.BIN / "plastic", *args, timeout=20, **kwargs)


def cli(proof, *args):
    return json.loads(command_output(proof, *args))


def mcp(proof, name, project, **arguments):
    request = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
               "params": {"name": name,
                          "arguments": {"project": str(project), **arguments}}}
    reply = json.loads(command_output(proof, "mcp", input=json.dumps(request) + "\n"))
    assert reply["id"] == 1 and "error" not in reply and not reply["result"]["isError"], reply
    return reply["result"]


def app_mcp(proof, project, cmd):
    return json.loads(mcp(proof, "app_command", project, cmd=cmd)["content"][0]["text"])


def make_fixture(proof, name):
    # Live look needs one picture and an unsaved overlay, not a full playback
    # fixture. Sleep keeps the longer clip so its decoder/cache checks stay real.
    duration, size = (2, "192x108") if name == "r4-live-look" else (8, "320x180")
    source = proof.OUT / "red.mp4"
    proof.run("ffmpeg", "-nostdin", "-v", "error", "-threads", "1", "-f", "lavfi", "-i",
              f"color=red:s={size}:r=24:d={duration}", "-c:v", "libx264", "-threads", "1",
              "-pix_fmt", "yuv420p", source)
    project = proof.OUT / proof.PROJECT_NAME
    cli(proof, "new", source, "-o", project)
    return project


def add_title(proof, editor):
    require_idle(proof)
    pid = editor.proc.pid
    assert editor.capture_only and editor.input is None and editor.proc.poll() is None
    assert pid == proof.app()["pid"]
    assert "--no-activate" in editor.proc.child.args
    state = proof.command("proof_add_title", pid=pid)
    assert state["dirty"], state["status"]


def look(proof, project, name, at=None):
    args = () if at is None else ("--at", at)
    reply = cli(proof, "look", project, "--out", proof.OUT / name, *args)
    assert len(reply["frames"]) == 1, reply
    return reply["rendered_state"], reply["frames"][0]["at"], reply["frames"][0]["frame"]


def pixels(encoded):
    return subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-threads", "1", "-i", "pipe:0",
                           "-frames:v", "1", "-threads", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"],
                          input=encoded, check=True, capture_output=True, timeout=10).stdout


def read_frame(path):
    return pixels(Path(path).read_bytes())


def screenshot(proof, editor, name):
    require_idle(proof)
    path = proof.OUT / f"{name}.png"
    editor.drive("shot", path)
    geometry = proof.app()["geometry"]
    capture = CapturedWindow(path, geometry["viewport"])
    x, y, w, h = geometry["picture"]
    return [capture.rgb(x + w * i / 100, y + h * j / 100)
            for i in range(12, 89) for j in range(12, 89)]


def wait_for_picture(proof, expected, **fields):
    def current():
        require_idle(proof)
        state = proof.app()
        return (state if state["shown_frame"] == state["frame"] == expected
                and state["resources"]["picture_bytes"] > 0
                and all(state[key] == value for key, value in fields.items()) else None)
    return proof.wait_for(current, seconds=15)


def live_look(proof, project, editor, saved, frame, old_picture):
    source, seconds, path = look(proof, project, "live")
    data = read_frame(path)
    assert source == "live" and seconds == proof.AT and len(data) == len(saved) and data != saved
    width = proof.project()["canvas"]["width"]
    reply = mcp(proof, "look", project, width=width)
    content = reply["content"]
    assert reply["structuredContent"]["rendered_state"] == "live" and content[1]["mimeType"] == "image/png"
    assert pixels(base64.b64decode(content[1]["data"])) == data, "MCP disagreed with CLI live pixels"
    current = wait_for_picture(proof, frame, dirty=True, asleep=False)
    live_picture = screenshot(proof, editor, "live-window")
    white_pixels = sum(min(after) > 180 and min(before) < 70 for before, after in zip(old_picture, live_picture))
    assert white_pixels > 3, "the editor's actual picture does not show the unsaved white title"
    editor.proc.stop()
    fallback, at, path = look(proof, project, "after-close")
    assert fallback == "saved" and at == 0.0 and read_frame(path) == saved
    reply = mcp(proof, "look", project, width=width)
    assert reply["structuredContent"]["rendered_state"] == "saved"
    assert pixels(base64.b64decode(reply["content"][1]["data"])) == saved
    return {"live_sha256": hashlib.sha256(data).hexdigest(), "saved_sha256": hashlib.sha256(saved).hexdigest(),
            "new_white_samples": white_pixels, "playhead_unchanged": current["playhead"]}


def decoder_pids(proof, pid):
    processes = (line.strip().split(None, 2) for line in proof.run("ps", "-axo", "pid=,ppid=,comm=").splitlines())
    return sorted(int(proc) for proc, parent, executable in processes
                  if int(parent) == pid and executable.rsplit("/", 1)[-1] == "ffmpeg")


def project_sleep(proof, project, editor, saved, frame, _old_picture):
    def warmed():
        require_idle(proof)
        state = proof.app()
        return (state if all(state["resources"].values()) and decoder_pids(proof, state["pid"]) else None)

    assert cli(proof, "app", "play", project)["playing"] is True
    try:
        cli(proof, "app", "sleep", project)
    except RuntimeError as error:
        assert "Cannot sleep while playing" in str(error), error
    else:
        raise AssertionError("sleep accepted a playing project")
    assert cli(proof, "app", "pause", project)["asleep"] is False
    cli(proof, "app", "seek", str(proof.AT), project)
    wait_for_picture(proof, frame, dirty=True, asleep=False)
    before = proof.wait_for(warmed, seconds=15)
    pid = before["pid"]
    initial_decoders = decoder_pids(proof, pid)
    picture = screenshot(proof, editor, "awake-window")
    provenance, at, path = look(proof, project, "awake-look")
    assert provenance == "live" and at == proof.AT
    live = read_frame(path)
    assert live != saved, "the unsaved title is missing before sleep"
    asleep = cli(proof, "app", "sleep", project)
    assert asleep["asleep"] is True and asleep["resources"] == dict.fromkeys(before["resources"], 0), asleep
    proof.wait_for(lambda: not decoder_pids(proof, pid), seconds=8)
    state = cli(proof, "app", "context", project)
    assert state["running"] and state["dirty"] and state["pid"] == pid and state["frame"] == frame, state
    sleeping = screenshot(proof, editor, "asleep-window")
    assert sleeping != picture, "sleep did not remove the preview picture"
    provenance, at, path = look(proof, project, "sleep-look")
    assert (provenance, at, read_frame(path)) == ("live", proof.AT, live) and proof.app()["asleep"]
    wake = app_mcp(proof, project, "wake")
    assert wake["asleep"] is False
    wait_for_picture(proof, frame, dirty=True, asleep=False, pid=pid)
    again = proof.wait_for(warmed, seconds=15)
    assert screenshot(proof, editor, "woken-window") == picture, "wake changed the displayed frame"
    provenance, at, path = look(proof, project, "woken-look")
    assert (provenance, at, read_frame(path)) == ("live", proof.AT, live)
    sleep_mcp = app_mcp(proof, project, "sleep")
    assert sleep_mcp == asleep
    assert cli(proof, "app", "wake", project)["asleep"] is False
    wait_for_picture(proof, frame, dirty=True, asleep=False, pid=pid)
    return {"before": before["resources"], "asleep": asleep["resources"], "woken": again["resources"],
            "decoder_pids_before": initial_decoders, "decoder_pids_asleep": [], "shown_frame": frame}


def run(proof, name):
    assert proof.CAPTURE_ONLY, "R4 proof cannot use the synthetic input socket"
    require_idle(proof)
    assert proof.run(proof.BIN / "plastic-preview", "--r4-proof-capability").strip() == "r4-proof"
    if name == "r4-live-look":
        proof.AT = 0.5
    project = make_fixture(proof, name)
    source, seconds, path = look(proof, project, "closed-at-start", proof.AT)
    assert source == "saved" and seconds == proof.AT
    saved = read_frame(path)
    canvas = proof.project()["canvas"]
    assert len(saved) == canvas["width"] * canvas["height"] * 3
    assert saved[0] > 220 and max(saved[1:3]) < 50
    disk_before = (project / "project.json").read_bytes()
    require_idle(proof)
    editor = proof.Editor()
    frame = int(proof.AT * proof.project()["canvas"]["fps"])

    def check():
        wait_for_picture(proof, frame, dirty=False, asleep=False)
        old_picture = screenshot(proof, editor, "saved-window")
        add_title(proof, editor)
        wait_for_picture(proof, frame, dirty=True, asleep=False)
        inspect = live_look if name == "r4-live-look" else project_sleep
        evidence = inspect(proof, project, editor, saved, frame, old_picture)
        assert (project / "project.json").read_bytes() == disk_before, "the editor wrote the unsaved title to disk"
        return True, evidence

    proof.step(name, editor, check, suite="r4-live")
    raise RuntimeError(f"R4-live proof did not record {name}")
