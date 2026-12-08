"""Short app control and project-open checks against the public entry points."""

import json
import os
import signal
import subprocess
import sys
import threading
import time


NAMES = {"app-context-and-seek", "app-play-and-pause", "app-screenshot", "reopen"}
COLOR_CUT = 4.5
FIXTURE_DURATION = 8
COLOR_FIXTURE = (f"color=red:s=320x180:r=24:d={FIXTURE_DURATION},"
                 f"drawbox=color=blue:t=fill:enable='gte(t,{COLOR_CUT})'")


def cli(ui, *args, timeout=10):
    return json.loads(ui.proof.run(ui.proof.BIN / "plastic", *args, timeout=timeout))


def mcp(ui, name, *, project=True, **arguments):
    if project:
        arguments["project"] = str(project_path(ui))
    request = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
               "params": {"name": name, "arguments": arguments}}
    reply = json.loads(ui.proof.run(ui.proof.BIN / "plastic", "mcp",
                                    input=json.dumps(request) + "\n", timeout=12 if project else 35))
    assert reply["id"] == 1 and "error" not in reply and not reply["result"].get("isError"), reply
    return json.loads(reply["result"]["content"][0]["text"])


def project_path(ui):
    return ui.proof.OUT / ui.proof.PROJECT_NAME


def displayed(ui, frame, *, pid=None, seconds=6):
    pid = pid if pid is not None else ui.ed.proc.pid
    latest = {}

    def ready():
        state = ui.app()
        latest.update({key: state.get(key) for key in ("pid", "frame", "shown_frame", "renders", "status")})
        if state["pid"] == pid and state["frame"] == state["shown_frame"] == frame:
            return state
        return None

    try:
        return ui.wait(ready, seconds=seconds)
    except AssertionError as error:
        raise AssertionError(f"editor {pid} did not display frame {frame}: {latest}") from error


def viewer_color(ui, name, channel):
    return picture_color(ui.capture(name), ui.geometry()["picture"], channel, name)


def picture_color(capture, bounds, channel, name):
    x, y, w, h = bounds
    pixel = capture.rgb(x + w * 0.25, y + h * 0.25)
    color = ("red", "green", "blue")[channel]
    assert pixel[channel] > 150 and all(pixel[channel] - value > 100
                                        for i, value in enumerate(pixel) if i != channel), (
        f"{name} is not {color}: {pixel}")
    return pixel


def title_pixel_count(capture, bounds):
    x, y, w, h = bounds
    points = [capture.rgb(x + w * i / 100, y + h * j / 100)
              for i in range(40, 60) for j in range(43, 57)]
    return sum(min(pixel) > 170 for pixel in points)


def context_and_seek(ui):
    path = project_path(ui)
    zoom = ui.geometry()["timeline"]["zoom"]
    ident = ui.video()["items"][0]["id"]
    assert cli(ui, "app", "select", path, ident)["selection"] == ident
    initial = displayed(ui, ui.app()["frame"])
    before = cli(ui, "app", "context", path)
    assert before["running"] and before["project"] == str(path), before
    assert before["selection"] == ident and before["frame"] == initial["shown_frame"], before
    before_rgb = viewer_color(ui, "before-seek", 0)
    target = 5.0
    expected = int(target * ui.project()["canvas"]["fps"])
    ack = cli(ui, "app", "seek", target, path)
    assert ack["last_command"] != initial["last_command"] and ack["frame"] == expected, ack
    shown = displayed(ui, expected)
    context = mcp(ui, "app_context")
    assert context["running"] and context["pid"] == initial["pid"], context
    assert context["selection"] == ident and context["playhead"] == target, context
    assert context["shown_frame"] == expected and not context["playing"], context
    project = ui.project()
    expected_summary = {"name": project["name"], "canvas": project["canvas"], "duration": FIXTURE_DURATION,
                        "zoom": zoom, "track_count": len(project["tracks"]),
                        "item_count": sum(len(track["items"]) for track in project["tracks"]), "exporting": None}
    for field, value in expected_summary.items():
        assert before[field] == context[field] == value, (field, value, before.get(field), context.get(field))
    after_rgb = viewer_color(ui, "after-seek", 2)
    returned = mcp(ui, "app_command", cmd="seek", at=4.0)
    assert returned["last_command"] != ack["last_command"] and returned["frame"] == initial["frame"], returned
    displayed(ui, initial["frame"])
    returned_rgb = viewer_color(ui, "after-mcp-seek", 0)
    return {"selection": ident, "shown_frame": shown["shown_frame"], "zoom": zoom,
            "rgb": [before_rgb, after_rgb, returned_rgb]}


def play_and_pause(ui):
    path = project_path(ui)
    result = playback(ui, "cli", lambda: cli(ui, "app", "play", path),
                      lambda: cli(ui, "app", "pause", path))
    cli(ui, "app", "seek", 4, path)
    return {"cli": result, "mcp": playback(ui, "mcp", lambda: mcp(ui, "app_command", cmd="play"),
                                           lambda: mcp(ui, "app_command", cmd="pause"))}


def screenshot(ui):
    from ui_steps import CapturedWindow

    path = project_path(ui)
    proof = ui.proof
    fps = ui.project()["canvas"]["fps"]
    pid = ui.ed.proc.pid
    window_id = int(proof.run(proof.DRIVE, "bounds", pid).split()[-1])
    captures = []
    for at, channel in ((4, 0), (5, 2)):
        cli(ui, "app", "seek", at, path)
        state = displayed(ui, at * fps)
        dest = proof.OUT / f"cli-screenshot-{at}.png"
        with proof.stable_desktop(proof.DRIVE, "plastic screenshot", pid):
            # Swift window lookup can exceed 35 seconds on a busy host.
            shot = cli(ui, "screenshot", dest, path, timeout=70)
        assert shot["out"] == str(dest) and shot["pid"] == pid and shot["window"] == window_id, shot
        captured = CapturedWindow(dest, state["geometry"]["viewport"])
        captures.append(picture_color(captured, state["geometry"]["picture"], channel, dest.name))
    assert cli(ui, "app", "context", path)["frame"] == 5 * fps
    return {"window_id": window_id, "red_then_blue": captures}


def playback(ui, name, play_command, pause_command):
    path = project_path(ui)
    initial = cli(ui, "app", "context", path)
    initial = displayed(ui, initial["frame"])
    before_rgb = viewer_color(ui, f"before-{name}-play", 0)
    play = play_command()
    assert play["playing"] and play["last_command"] != initial["last_command"], play
    fps = ui.project()["canvas"]["fps"]
    cut = int(COLOR_CUT * fps)
    advanced = ui.wait(lambda: state if (state := ui.app())["playing"] and state["shown_frame"] >= cut
                       else None, seconds=5)
    pause = pause_command()
    assert not pause["playing"] and pause["last_command"] != play["last_command"], pause
    assert advanced["shown_frame"] <= pause["frame"] < FIXTURE_DURATION * fps - 1, (advanced, pause)
    displayed(ui, pause["frame"])
    after_rgb = viewer_color(ui, f"{name}-paused", 2)
    time.sleep(0.25)
    still = cli(ui, "app", "context", path)
    assert not still["playing"] and still["frame"] == still["shown_frame"] == pause["frame"], still
    return {"shown_before": initial["shown_frame"], "shown_paused": still["shown_frame"],
            "rgb": [before_rgb, after_rgb]}


def reopen(ui):
    proof = ui.proof
    path = project_path(ui)
    ui.seed({"op": "add_track", "id": "titles", "name": "Titles", "kind": "video", "index": 0})
    before = ui.project()
    ui.key("t")
    ui.wait(lambda: ui.app()["dirty"], seconds=5)
    ui.ed.save()
    saved = ui.project()
    assert len([item for track in saved["tracks"] for item in track["items"] if item["type"] == "text"]) == 1
    def observe(label):
        displayed(ui, ui.app()["frame"])
        count = title_pixel_count(ui.capture(f"title-{label}"), ui.geometry()["picture"])
        assert (count == 0 if label == "undo" else count > 3), (label, count)

    ui.check_history(before, saved, observe=observe)
    first_pid = ui.ed.proc.pid
    ui.key("w", "cmd")
    assert ui.ed.proc.wait(timeout=6) == 0, "closing the saved project did not exit cleanly"
    assert not cli(ui, "app", "context", path)["running"]
    with proof.reopen_with_cli(at=5) as pid:
        assert pid != first_pid
        expected = 5 * saved["canvas"]["fps"]
        displayed(ui, expected, pid=pid, seconds=20)
        context = cli(ui, "app", "context", path)
        assert context["running"] and context["pid"] == pid and not context["dirty"], context
        assert context["project"] == str(path) and ui.project() == saved
        screenshot = ui.capture("reopened-window", pid=pid)
        bounds = context["geometry"]["picture"]
        rgb = picture_color(screenshot, bounds, 2, "the reopened picture")
        title_pixels = title_pixel_count(screenshot, bounds)
        assert title_pixels > 3, "the reopened picture does not show the saved white title"
        return {"closed_pid": first_pid, "reopened_pid": pid, "shown_frame": expected,
                "title_pixels": title_pixels, "rgb": rgb}


def register(case):
    case("app-context-and-seek")(context_and_seek)
    case("app-play-and-pause")(play_and_pause)
    case("app-screenshot")(screenshot)
    case("reopen")(reopen)


def lease_project_open(argv):
    group = os.getpid()
    assert os.getpgrp() == group, "the project-open lease needs its own process group"
    # Keep the lease alive between the runner's TERM and KILL. A caught signal
    # resets on exec, so the CLI and preview still receive TERM normally.
    signal.signal(signal.SIGTERM, lambda *_: None)

    def watch_runner():
        sys.stdin.buffer.read()
        os.killpg(group, signal.SIGKILL)

    watcher = threading.Thread(target=watch_runner, daemon=True)
    watcher.start()
    # The real CLI launches its preview detached from the CLI's lifetime, with
    # no stdin. This group leader keeps both processes on the runner's lease.
    # The CLI normally starts its editor in a new session; keep it in this group so the lease owns it.
    env = {**os.environ, "PLASTIC_PROOF_KEEP_EDITOR_GROUP": "1"}
    reply = subprocess.run(argv, stdin=subprocess.DEVNULL, capture_output=True, text=True, env=env)
    print(json.dumps(dict(code=reply.returncode, stdout=reply.stdout, stderr=reply.stderr)), flush=True)
    watcher.join()


if __name__ == "__main__":
    lease_project_open(sys.argv[1:])
