"""Cold/warm playback continuity, audio health and fresh-render checks for mah4."""

import hashlib
import json
import os
import shutil
import time
from pathlib import Path

from app_steps import displayed
from r16_playback_steps import capture, verify_captures
from ui_steps import TICKS, UI


STEP = "r17-long-edit-playback"
START = 600
END = 610
MAX_COLD_FIRST_PICTURE_MS = 2000
MAX_COLD_HOLD_MS = 125
MAX_PRESENTED_HOLD_MS = 250
NO_FRAME = 2**64 - 1
STREAM_HEALTH = ("audio_device_errors", "audio_relay_starvations", "audio_schedule_gaps",
                 "audio_picture_gate_holds")


def assert_audio_continuous(state, label):
    assert state["audio_error"] is None, (label, state["audio_error"])
    for key in STREAM_HEALTH:
        assert state[key] == 0, (label, key, state[key], state["presented_frame"],
                                 state["pictures_ready_until"], state["audio_shared_overloads"])


def playback_pass(proof, ui, label, fps, cuts, *, cold=False):
    start_frame = START * fps
    before = ui.app()
    first_picture_ms = None

    def observe_first_picture(state):
        nonlocal first_picture_ms
        if cold and first_picture_ms is None:
            elapsed = (time.monotonic() - ui.ed.launched_at) * 1000
            first = state.get("first_exact_presented_frame")
            assert elapsed <= MAX_COLD_FIRST_PICTURE_MS, (
                label, "first usable picture from launch (ms)", elapsed, first)
            if first is not None:
                assert first == start_frame, (label, "wrong first usable picture", first)
                first_picture_ms = elapsed

    if not cold:
        assert before["presented_frame"] == start_frame, (label, before["presented_frame"])
    observe_first_picture(before)
    initial = proof.command("play")
    initial_audio = initial["audio_clock_samples"] or 0
    sampled = {"last": None, "cuts": {}}
    shots = []
    hold_sample = (0, None)
    deadline = time.monotonic() + 60
    end_frame = END * fps
    while time.monotonic() < deadline:
        state = ui.app()
        assert_audio_continuous(state, label)
        observe_first_picture(state)
        frame = state["presented_frame"]
        if state["presentation_max_hold_ms"] > hold_sample[0]:
            hold_sample = (state["presentation_max_hold_ms"], frame)
        if frame != NO_FRAME:
            sampled["last"] = frame
            for cut in cuts:
                if cut not in sampled["cuts"] and frame >= cut + 2:
                    assert frame <= cut + fps / 2, (label, "missed cut", cut, frame)
                    sampled["cuts"][cut] = frame
                    shots.append(capture(ui, f"play-{label}-cut-{cut}"))
            if frame >= end_frame:
                break
        time.sleep(0.01)
    else:
        raise AssertionError(f"{label}: playback did not present the end of {START}-{END}s; {sampled}")

    audio_end = state["audio_clock_samples"] or 0
    assert audio_end > initial_audio, (label, "audio clock did not advance", initial_audio, audio_end)
    assert state["audio_clock_frame"] >= end_frame, (label, state["audio_clock_frame"])
    assert not cold or first_picture_ms is not None, (label, "no usable starting picture")
    assert set(sampled["cuts"]) == set(cuts), (label, sampled["cuts"], cuts)
    proof.command("pause")
    final = ui.app()
    assert_audio_continuous(final, label)
    hold_ms = final["presentation_max_hold_ms"]
    assert hold_ms <= (MAX_COLD_HOLD_MS if cold else MAX_PRESENTED_HOLD_MS), (
        label, hold_ms, hold_sample, sampled)
    assert final["presentation_count"] > 1, (label, final["presentation_count"])

    return {"pass": label, "presented_first": start_frame, "presented_last": sampled["last"],
            "cut_samples": sampled["cuts"], "audio_clock_samples": [initial_audio, audio_end],
            **{key: final[key] for key in STREAM_HEALTH},
            "audio_shared_overloads": final["audio_shared_overloads"] - initial["audio_shared_overloads"],
            "first_picture_from_launch_ms": first_picture_ms,
            "playback_buffer_wait_ms": final["playback_buffer_wait_ms"],
            "presented_frames": final["presentation_count"],
            "max_presented_hold_ms": hold_ms}, shots


def exercise(proof):
    root = proof.ROOT.parent.parent if proof.ROOT.parent.name == ".worktrees" else proof.ROOT
    source = Path(os.environ.get("PLASTIC_BENCH_PROJECT", root / ".local/work/mah4.plastic"))
    manifest = source / "project.json"
    original_digest = hashlib.sha256(manifest.read_bytes()).hexdigest()
    old_name, old_at = proof.PROJECT_NAME, proof.AT
    proof.PROJECT_NAME, proof.AT = "mah4-r17-copy.plastic", START
    editor = None
    try:
        fixture = proof.OUT / proof.PROJECT_NAME
        proof.run("cp", "-c", "-R", source, fixture, timeout=60)
        for name in (".plastic", ".revs"):
            copied = fixture / name
            if copied.is_dir():
                shutil.rmtree(copied)
            elif copied.exists():
                copied.unlink()
        payload = json.loads((fixture / "project.json").read_text())
        for media in payload["project"]["media"].values():
            if media.get("path") and not Path(media["path"]).is_absolute():
                media["path"] = str((fixture / media["path"]).resolve())
        (fixture / "project.json").write_text(json.dumps(payload))
        project = payload["project"]
        fps = project["canvas"]["fps"]
        items = [item for track in project["tracks"] for item in track["items"]]
        assert len(items) == 5111 and fps == 60, (len(items), fps)
        cuts = sorted({(item["start"] * fps + TICKS - 1) // TICKS
                       for item in items if item["type"] == "video"
                       and START * TICKS < item["start"] < END * TICKS})
        assert len(cuts) == 3, cuts
        for cache in (proof.OUT / "code-cache" / "editor", Path.home() / "Library/Caches/plastic",
                      fixture / ".plastic"):
            assert not cache.exists() or not any(cache.iterdir()), ("cold pass requires empty caches", cache)
        editor = proof.Editor(startup_timeout=90)
        ui = UI(proof, editor)
        state = ui.app()
        assert not state["playing"] and state["frame"] == START * fps, state
        cold, cold_shots = playback_pass(proof, ui, "cold-empty-cache", fps, cuts, cold=True)
        print(f"INFO {STEP}: {cold}", flush=True)
        proof.command("seek", at=START)
        displayed(ui, START * fps, seconds=45)
        warm_start = ui.wait(lambda: (s if (s := ui.app())["pictures_ready_until"] >= START * fps + 6
                                      and s["presented_frame"] == START * fps else None))
        warm, warm_shots = playback_pass(proof, ui, "warm-same-renderer", fps, cuts)
        warm["precomposed_frames_at_start"] = warm_start["pictures_ready_until"] - START * fps
        print(f"INFO {STEP}: {warm}", flush=True)
        seek_shots = []
        for at in (605.5, 9.0):
            frame = round(at * fps)
            proof.command("seek", at=at)
            displayed(ui, frame, seconds=45)
            ui.ed.settle()
            shot = capture(ui, f"seek-{frame}")
            assert shot[-2:] == (frame, frame), (frame, shot)
            seek_shots.append(shot)
        editor.quit()
        editor = None
        shots = cold_shots + warm_shots + seek_shots
        (proof.OUT / "capture-windows.json").write_text(json.dumps([
            {"capture": path.name, "geometry": geometry, "shown_range": [first, last]}
            for _, path, geometry, first, last in shots
        ], indent=2))
        captures = verify_captures(proof, project, shots, fps, require_caption=False)
        for match in captures:
            if match["capture"].startswith("play-"):
                cut = int(Path(match["capture"]).stem.rsplit("-", 1)[1])
                next_cut = next((frame for frame in cuts if frame > cut), END * fps)
                assert cut <= match["reference"] < next_cut, (cut, next_cut, match)
        return {"items": len(items), "duration": state["duration"], "fps": fps,
                "cut_frames": cuts, "cold": cold, "warm": warm,
                "captures": captures}
    finally:
        if editor is not None:
            editor.quit()
        proof.PROJECT_NAME, proof.AT = old_name, old_at
        assert hashlib.sha256(manifest.read_bytes()).hexdigest() == original_digest, "original fixture changed"
