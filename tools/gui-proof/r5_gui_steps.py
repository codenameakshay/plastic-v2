"""Background workflow checks. Commands use the app mailbox; evidence uses window IDs."""

import hashlib
import json
import os
from pathlib import Path
import tempfile

import app_steps
from ui_steps import CapturedWindow, UI, audio_rms

TICKS = 705600000


def action(ui, name, **fields):
    state = ui.proof.command("editor_action", action=name, **fields)
    assert not (state["status"] or "").startswith(("app command rejected:", "editor action rejected:")), state["status"]
    return state


def cli(ui, *args):
    ui.proof.require_workflow_idle()
    return app_steps.cli(ui, *args, timeout=30)


def seek(ui, at, pid=None):
    path = app_steps.project_path(ui)
    expected = int(at * ui.project()["canvas"]["fps"])
    assert cli(ui, "app", "seek", at, path)["frame"] == expected
    return app_steps.displayed(ui, expected, pid=pid, seconds=15)


def ready(ui, *, seconds=15):
    state = ui.wait(lambda: (s if (s := ui.app())["displayed_playhead"] == s["playhead"]
                            and s["geometry"]["picture"] else None), seconds=seconds)
    return state


def capture(ui, name, *, pid=None):
    proof = ui.proof
    path = proof.OUT / f"{name}.png"
    if pid is None:
        ui.ed.drive("shot", path)
    else:
        with proof.stable_desktop(proof.DRIVE, name, pid):
            proof.run(proof.DRIVE, "shot", pid, path, timeout=20)
    return CapturedWindow(path, ui.geometry()["viewport"])


def picture(ui, name, channel, *, pid=None):
    return app_steps.picture_color(capture(ui, name, pid=pid), ui.geometry()["picture"], channel, name)


def context(ui):
    expected = seek(ui, 4)
    red = picture(ui, "context-before-seek", 0)
    ident = ui.video()["items"][0]["id"]
    assert cli(ui, "app", "select", app_steps.project_path(ui), ident)["selection"] == ident
    action(ui, "zoom", factor=1.5)
    shown = seek(ui, 5)
    blue = picture(ui, "context-after-seek", 2)
    project = ui.project()
    for state in (cli(ui, "app", "context", app_steps.project_path(ui)), app_steps.mcp(ui, "app_context")):
        assert state["running"] and state["pid"] == expected["pid"], state
        assert state["selection"] == ident and state["selections"] == [ident], state
        assert state["frame"] == state["shown_frame"] == 120, state
        assert state["playhead"] == state["displayed_playhead"] == 5.0, state
        assert state["zoom"] == state["geometry"]["timeline"]["zoom"] == expected["zoom"] * 1.5, state
        assert state["canvas"] == project["canvas"] and state["duration"] == 8, state
        assert state["track_count"] == len(project["tracks"]) and state["item_count"] == 1, state
        assert state["exporting"] is None and state["export_result"] is None, state
    for state in (cli(ui, "app", "context"), app_steps.mcp(ui, "app_context", project=False)):
        matches = [entry for entry in state["windows"] if entry["pid"] == shown["pid"]]
        assert len(matches) == 1 and matches[0]["project"] == str(app_steps.project_path(ui)), matches
        assert matches[0]["displayed_playhead"] == 5.0 and not matches[0]["asleep"], matches
    return {"frame": shown["shown_frame"], "selection": ident, "rgb": [red, blue], "new_zoom": shown["zoom"]}


def save(ui):
    if ui.app()["dirty"]:
        action(ui, "save")
        ui.wait(lambda: not ui.app()["dirty"] and ui.app()["status"] == "saved")
    return ui.project()


def history(ui, before, after, observe):
    assert before != after
    for operation, expected in (("undo", before), ("redo", after)):
        action(ui, operation)
        assert save(ui) == expected, operation
        observe(operation)


def close(ui, choice="close", *, before_reap=None):
    proof = ui.proof
    state = ui.app()
    if choice == "discard_changes":
        assert state["prompt"] == "Unsaved changes" and state["dirty"], state
    else:
        assert not state["dirty"], state
    with proof.stable_desktop(proof.DRIVE, "close through mailbox", ui.ed.proc.pid):
        inbox = app_steps.project_path(ui) / ".plastic/command.json"
        assert not inbox.exists()
        pending = inbox.with_suffix(".close")
        pending.write_text(json.dumps({"id": (state["last_command"] or 0) + 1, "pid": state["pid"],
                                      "cmd": "editor_action", "action": choice}))
        pending.replace(inbox)
        proof.wait_for(ui.ed.proc.exited)
        if before_reap:
            before_reap()
        assert ui.ed.proc.wait(timeout=5) == 0
        assert not inbox.exists(), "editor exited without claiming the command"


def reopen(ui):
    path = app_steps.project_path(ui)
    ui.seed({"op": "add_track", "id": "titles", "name": "Titles", "kind": "video", "index": 0})
    seek(ui, 4)
    before = ui.project()
    action(ui, "add_title")
    assert ui.app()["dirty"] and ui.project() == before
    after = save(ui)

    def observe(label, pid=None):
        ready(ui)
        n = app_steps.title_pixel_count(capture(ui, f"title-{label}", pid=pid), ui.geometry()["picture"])
        assert (n == 0 if label == "undo" else n > 3), (label, n)
        return n

    history(ui, before, after, observe)
    old_pid = ui.ed.proc.pid
    action(ui, "add_title")
    assert ui.app()["dirty"] and ui.app()["item_count"] == sum(len(t["items"]) for t in after["tracks"]) + 1
    action(ui, "close")
    ui.wait(lambda: ui.app()["prompt"] == "Unsaved changes")
    capture(ui, "dirty-close-prompt")
    action(ui, "keep_editing")
    assert ui.app()["prompt"] is None and ui.app()["dirty"] and ui.project() == after
    action(ui, "close")
    ui.wait(lambda: ui.app()["prompt"] == "Unsaved changes")
    close(ui, "discard_changes")
    assert ui.project() == after
    assert not cli(ui, "app", "context", path)["running"]
    with ui.proof.reopen_with_cli(at=5) as pid:
        assert pid != old_pid
        shown = app_steps.displayed(ui, 120, pid=pid, seconds=30)
        assert shown["displayed_playhead"] == 5.0 and not shown["dirty"] and ui.project() == after
        picture(ui, "reopen-blue", 2, pid=pid)
        return {"old_pid": old_pid, "new_pid": pid, "title_pixels": observe("reopened", pid)}


def finished(ui, outcome, destination):
    s = ui.wait(lambda: (s if (s := ui.app())["exporting"] is None and s["export_result"]
                        and "export_outcome" in s["geometry"]["targets"] else None), seconds=120)
    result = s["export_result"]
    assert result["state"] == outcome and Path(result["log_path"]).is_file(), result
    assert "export_log" in s["geometry"]["targets"], s["geometry"]["targets"]
    assert (str(destination) == result["out"] and destination.is_file()) if outcome == "finished" else (
        result["error"] and not destination.exists()), result
    capture(ui, f"export-{outcome}-{destination.stem}")
    return result


def movie(ui, dest):
    duration = float(ui.proof.run("ffprobe", "-v", "error", "-show_entries", "format=duration",
                                  "-of", "csv=p=0", dest).strip())
    assert abs(duration - 8.0) < 0.05, duration
    return duration


def export_status(ui):
    dest = ui.proof.OUT / "warning.mp4"
    ui.seed({"op": "patch", "item": "clip", "set": {"audio": {"volume": 1600}}})
    assert "tab_export_progress" not in ui.targets()
    action(ui, "export", path=str(dest))
    active = ui.wait(lambda: (s if (s := ui.app())["exporting"] and
                              {"export_progress", "tab_export_progress"} <= s["geometry"]["targets"].keys() else None))
    cli_state = cli(ui, "app", "context", app_steps.project_path(ui))
    mcp_state = app_steps.mcp(ui, "app_context")
    for state in (active, cli_state, mcp_state):
        job = state["exporting"]
        assert job and job["out"] == str(dest) and 0 <= job["progress"] <= 1, job
    capture(ui, "export-progress")
    result = finished(ui, "finished", dest)
    assert "tab_export_progress" not in ui.targets()
    for state in (cli(ui, "app", "context", app_steps.project_path(ui)), app_steps.mcp(ui, "app_context")):
        assert state["exporting"] is None and state["export_result"] == result, state
    assert "export_warnings" in ui.targets(), ui.targets()
    assert any("Audio exceeded full scale" in w for w in result["warnings"]), result
    log = Path(result["log_path"]).read_text()
    assert "Warning: Audio exceeded full scale" in log and "Export complete" in log, log
    assert audio_rms(dest) > 0.35
    duration = movie(ui, dest)
    action(ui, "dismiss_export")
    bad = ui.proof.OUT / "nonexistent" / "failed.mp4"
    action(ui, "export", path=str(bad))
    failure = finished(ui, "failed", bad)
    assert "Export failed:" in Path(failure["log_path"]).read_text()
    for state in (cli(ui, "app", "context", app_steps.project_path(ui)), app_steps.mcp(ui, "app_context")):
        assert state["exporting"] is None and state["export_result"] == failure, state
    return {"progress": active["exporting"], "warning": result, "failure": failure, "duration": duration}


def relink(ui, *, folder):
    root = ui.proof.OUT
    dest = root / "relinked.mp4"
    originals = {"source": root / "source.mp4"}
    if folder:
        second = root / "second.mp4"
        fixture(ui.proof, second, video="color=red:s=320x180:r=24:d=8")
        project = app_steps.project_path(ui)
        cli(ui, "media", "add", project, second, "--id", "second")
        # Imports from a temporary folder are copied. Point the fixture at
        # the external file so moving it actually makes the media missing.
        cli(ui, "media", "relink", project, "second", second)
        track = ui.video()
        first = track["items"][0]
        ui.seed(
            {"op": "patch", "item": first["id"], "set": {"end": 6 * TICKS}},
            {"op": "insert", "track": track["id"],
             "item": dict(first, id="second-clip", media="second", start=6 * TICKS, end=8 * TICKS, src_in=0)},
        )
        originals["second"] = second
    moved = root / "moved"
    moved.mkdir()
    replacements = {media: moved / path.name for media, path in originals.items()}
    for media, path in originals.items():
        path.rename(replacements[media])
    replacement_hashes = {media: digest(path) for media, path in replacements.items()}
    before = ui.project()
    action(ui, "export", path=str(dest))
    ui.wait(lambda: "export_relink" in ui.targets())
    capture(ui, "missing-media")
    assert ui.app()["exporting"] is None and not dest.exists() and "Missing media:" in ui.app()["status"]
    action(ui, "relink_media", media="source", path=str(root / "missing.mp4"))
    assert "Relink failed:" in ui.app()["status"] and ui.project() == before and not ui.app()["dirty"]
    if folder:
        action(ui, "relink_folder", path=str(moved))
    else:
        action(ui, "relink_media", media="source", path=str(replacements["source"]))
    ui.wait(lambda: "export_retry" in ui.targets() and "export_relink" not in ui.targets() and ui.app()["dirty"])
    assert ui.project() == before, "relink must not require saving before retry"
    action(ui, "retry_export")
    finished(ui, "finished", dest)
    duration = movie(ui, dest)
    rgb = CapturedWindow(dest, (320, 180)).rgb(40, 40)
    assert rgb[0] > 180 and max(rgb[1:]) < 70, rgb
    action(ui, "dismiss_export")
    after = save(ui)
    assert {media: after["media"][media]["path"] for media in originals} == {
        media: str(path) for media, path in replacements.items()
    }
    for path in originals.values():
        fixture(ui.proof, path, video="color=lime:s=320x180:r=24:d=8")
    old_hashes = {media: digest(path) for media, path in originals.items()}

    def observe(operation):
        seek(ui, 5)
        picture(ui, f"relink-{operation}", 1 if operation == "undo" else 2)
        if folder:
            seek(ui, 7)
            picture(ui, f"relink-{operation}-second", 1 if operation == "undo" else 0)

    history(ui, before, after, observe)
    assert {media: digest(path) for media, path in replacements.items()} == replacement_hashes
    assert {media: digest(path) for media, path in originals.items()} == old_hashes
    return {"duration": duration, "export_rgb": rgb, "replacements_preserved": replacement_hashes}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def frame_export(ui):
    routes = ((4, 0, "export_frame_menu"), (5, 2, "export_frame_shortcut"),
              (6, 2, "activate_control"))
    for at, channel, route in routes:
        def open_export():
            if route == "activate_control":
                action(ui, route, control="viewer_export_frame")
            else:
                action(ui, route)
            ui.wait(lambda: ui.app()["prompt"] == "Export frame path")

        seek(ui, at)
        sample = f"before-frame-{at}"
        picture(ui, sample, channel)
        normalized = ui.proof.OUT / f"viewer-{at}-srgb.png"
        ui.proof.run("sips", "--matchTo", "/System/Library/ColorSync/Profiles/sRGB Profile.icc",
                     ui.proof.OUT / f"{sample}.png", "--out", normalized)
        window = CapturedWindow(normalized, ui.geometry()["viewport"])
        x, y, w, h = ui.geometry()["picture"]
        open_export()
        capture(ui, f"frame-prompt-{at}")
        dest = ui.proof.OUT / f"frame-{at}.png"
        action(ui, "submit_prompt", text=str(dest))
        ui.wait(lambda: ui.app()["status"] == f"Exported frame to {dest}")
        frame = CapturedWindow(dest, (960, 540))
        app_steps.picture_color(frame, (0, 0, 960, 540), channel, sample)
        errors = sorted(max(abs(got - ref) for got, ref in zip(
            frame.rgb(960*i/8, 540*j/8), window.rgb(x+w*i/8, y+h*j/8)))
            for i in range(1, 8) for j in range(1, 8))
        assert errors[len(errors) // 2] < 15, (sample, errors)
        # Compare the off-center marker as well as the flat background.
        u, v = 205 / 320, 90 / 180
        got, ref = frame.rgb(960*u, 540*v), window.rgb(x+w*u, y+h*v)
        assert all(rgb[1] > 180 and max(rgb[0], rgb[2]) < 70 for rgb in (got, ref)), (got, ref)
        assert max(abs(a - b) for a, b in zip(got, ref)) < 15, (got, ref)
        original = digest(dest)
        missing = ui.proof.OUT / f"missing-{at}.png"
        link = ui.proof.OUT / f"link-{at}.png"
        link.symlink_to(missing)
        real_dir = ui.proof.OUT / f"real-{at}"
        real_dir.mkdir()
        alias = ui.proof.OUT / f"alias-{at}"
        alias.symlink_to(real_dir, target_is_directory=True)
        for refused in (dest, link, alias / "frame.png"):
            open_export()
            action(ui, "submit_prompt", text=str(refused))
            ui.wait(lambda: (status := ui.app()["status"] or "").startswith("Frame export failed:")
                    and str(refused.parent if refused.parent == alias else refused) in status)
            assert digest(dest) == original and link.readlink() == missing, refused
            assert not missing.exists() and not list(real_dir.iterdir()), refused
        assert not list(ui.proof.OUT.glob(".plastic-frame-*"))
    return {"frames": [at for at, _, _ in routes],
            "routes": ["registered File action", "GPUI keymap", "viewer button"],
            "each_route_refused": ["existing file", "dangling symlink", "symlinked parent"],
            "input": "editor mailbox; no OS input"}


def captions(ui):
    action(ui, "transcribe")
    def done():
        status = ui.app()["status"] or ""
        assert not status.startswith("Transcription failed:"), status
        return status == "Captions created" and ui.app()["dirty"]
    ui.wait(done, seconds=60)
    generated = save(ui)
    cap = next(i for t in generated["tracks"] for i in t["items"] if i["type"] == "caption")
    ident = cap["id"]
    words = cap["words"]
    assert [w["text"] for w in words] == ["alpha", "beta"], words
    assert words[0]["end"] - words[0]["start"] == TICKS // 2, words
    # The classic preset keeps the previous word highlighted through a short gap.
    # Sample the final word after its new end and before its original end.
    seek(ui, 1.375)
    baseline = samples(ui, "caption-generated")
    cli(ui, "app", "select", app_steps.project_path(ui), ident)
    action(ui, "caption_color", item=ident, color="#00FF00")
    save(ui)
    assert ui.item(ident)["style"]["highlight"] == "#00FF00" and ui.item(ident)["words"] == words
    styled = samples(ui, "caption-styled")
    assert changed_samples(baseline, styled) >= 3, "restyle did not change the displayed caption"
    end = words[1]["start"] + TICKS // 4
    action(ui, "caption_word_end", item=ident, index=1, seconds=end / TICKS)
    save(ui)
    retimed = ui.item(ident)["words"]
    assert retimed == [words[0], dict(words[1], end=end)], retimed
    rendered = samples(ui, "caption-retimed")
    delta = changed_samples(styled, rendered)
    assert delta >= 3, delta
    return {"before": words, "after": retimed, "changed_samples": delta}


def changed_samples(before, after):
    return sum(max(abs(a - b) for a, b in zip(x, y)) > 30 for x, y in zip(before, after))


def samples(ui, name, *, background_channel=None):
    ready(ui)

    def painted():
        image = capture(ui, name)
        x, y, w, h = ui.geometry()["picture"]
        if background_channel is not None:
            # The playhead can be acknowledged before the new window buffer is painted.
            # The fixture's corner is outside the caption and identifies the actual frame.
            corner = image.rgb(x + w * .05, y + h * .95)
            value = corner[background_channel]
            if value <= 150 or any(value - other <= 100 for i, other in enumerate(corner)
                                   if i != background_channel):
                return None
        return [image.rgb(x + w*i/80, y + h*j/80) for j in range(5, 76) for i in range(16, 64)]

    return painted() if background_channel is None else ui.wait(painted)


def diary(ui, *, failed):
    dest = ui.proof.OUT / "graphic.mp4"
    if failed:
        ui.click("title_export")
        ui.click("export_path")
        ui.ed.dialog_text(str(dest))
        ui.click("export_go")
        ui.wait(lambda: "export_anyway" in ui.targets())
        ui.click("export_anyway")
        ui.wait(lambda: "export_anyway" not in ui.targets())
    else:
        action(ui, "export", path=str(dest))
    result = finished(ui, "failed" if failed else "finished", dest)
    log = Path(result["log_path"]).read_text()
    assert "Encoder: H264" in log and "Stage: Preparing graphics" in log, log
    events = [json.JSONDecoder().raw_decode(line.removeprefix("Sandbox: "))[0]
              for line in log.splitlines() if line.startswith("Sandbox: ")]
    code = [media_id for media_id, media in ui.project()["media"].items() if media["type"] == "code"]
    assert len(code) == 1 and events, (code, events, log)
    # Parallel render workers can open the same graphic independently.
    for event in events:
        assert event["event"] == "export.code_sandbox.boot" and event["media"] == code[0], log
        assert event["outcome"] == ("failed" if failed else "succeeded") and event["elapsed_ms"] >= 0, log
    assert ("Export failed:" if failed else "Export complete") in log, log
    if not failed:
        movie(ui, dest)
    pid, pgid = ui.ed.proc.pid, ui.ed.proc.pgid
    profile = f" --user-data-dir={Path(tempfile.gettempdir()).resolve()}/plastic-chrome-{pid}-"
    def reaped():
        lines = ui.proof.run("/bin/ps", "-ww", "-axo", "pid=,pgid=,stat=,command=", timeout=5)
        return not owned_processes(lines, pgid, profile)
    if failed:
        ui.click("export_done")
        ui.key("w", "cmd")
        ui.wait(ui.ed.proc.exited)
        ui.wait(reaped, seconds=10)
        assert ui.ed.proc.wait(timeout=5) == 0
    else:
        close(ui, before_reap=lambda: ui.wait(reaped, seconds=10))
    return {"events": events, "log": result["log_path"], "processes_reaped": True}


def owned_processes(lines, pgid, profile):
    owned = []
    for line in lines.splitlines():
        pid, group, state, *args = line.split(maxsplit=3)
        command = args[0] if args else ""
        if not state.startswith("Z") and (int(group) == pgid or profile in command):
            owned.append(int(pid))
    return owned


def fixture(proof, path, *, video=app_steps.COLOR_FIXTURE, tone=False):
    audio = (["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=8",
              "-c:a", "aac"] if tone else [])
    proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i", video, *audio,
              "-c:v", "libx264", "-threads", "2", "-pix_fmt", "yuv420p", path, timeout=60)


CASES = {
    "r5-app-context": context,
    "r5-project-open": reopen,
    "r5-export-status": export_status,
    "r5-export-relink": lambda ui: relink(ui, folder=False),
    "r5-export-relink-folder": lambda ui: relink(ui, folder=True),
    "r5-export-frame": frame_export,
    "r5-caption-timing": captions,
    "r5-export-diary": lambda ui: diary(ui, failed=False),
    "r5-export-diary-failure": lambda ui: diary(ui, failed=True),
}
NAMES = set(CASES)


def run(proof, name):
    assert proof.CAPTURE_ONLY == (name != proof.R5_EXPORT_OVERRIDE)
    proof.require_workflow_idle()
    assert proof.run(proof.BIN / "plastic-preview", "--r4-proof-capability").strip() == "r4-proof"
    out = proof.OUT
    # 720p keeps a real export active long enough to read both public contexts.
    video = app_steps.COLOR_FIXTURE
    if name == "r5-export-status":
        video = video.replace("320x180", "1280x720")
    if name == "r5-export-frame":
        video += ",drawbox=x=175:y=75:w=60:h=30:color=lime:t=fill"
    fixture(proof, out / "source.mp4", video=video, tone=name in ("r5-caption-timing", "r5-export-status"))
    project = out / proof.PROJECT_NAME
    proof.run(proof.BIN / "plastic", "new", out / "source.mp4", "-o", project)
    if name == "r5-caption-timing":
        model = Path.home() / "Library/Application Support/plastic/models/ggml-large-v3-turbo-q5_0.bin"
        if not model.is_file():
            model.parent.mkdir(parents=True, exist_ok=True)
            model.touch()
        whisper = out / "chat-bin" / "whisper-cli"
        whisper.write_text("""#!/bin/sh
set -euo pipefail
while [ "$1" != "-of" ]; do shift; done
printf '%s' '{"result":{"language":"en"},"transcription":[{"text":"alpha","offsets":{"from":500,"to":1000}},{"text":"beta","offsets":{"from":1100,"to":1500}}]}' > "$2.json"
""")
        whisper.chmod(0o700)
    if name.startswith("r5-export-diary"):
        graphic = out / "diary.tsx"
        graphic.write_text("export default function Graphic({ width, height }) { return <div style={{ width, height, backgroundColor: 'lime' }} />; }\n")
        proof.run(proof.BIN / "plastic", "graphic", project, graphic, "--at", "0",
                  "--duration", "0.2", timeout=45)
    if name == "r5-export-diary-failure":
        previous = os.environ.get("PLASTIC_CHROME")
        os.environ["PLASTIC_CHROME"] = "/usr/bin/false"
        try:
            editor = proof.Editor()
        finally:
            if previous is None:
                del os.environ["PLASTIC_CHROME"]
            else:
                os.environ["PLASTIC_CHROME"] = previous
    else:
        editor = proof.Editor()
    proof.step(name, None, lambda: (True, CASES[name](UI(proof, editor))), suite="r5-gui")
    raise RuntimeError(f"R5 proof did not record {name}")
