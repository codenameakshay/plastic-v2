"""Invisible GUI proofs for live preview playback-rate controls and exports."""

import hashlib
import json
import os
import statistics
import time
from pathlib import Path

from r17_playback_steps import MAX_PRESENTED_HOLD_MS, STREAM_HEALTH, assert_audio_continuous
from ui_steps import TICKS, UI


RATE_CONTROLS = "bf17-playback-rate-controls"
RATE_AUDIO_SYNC = "bf17-playback-rate-audio-sync"
RATE_EXPORT_EQUIVALENCE = "bf17-playback-rate-export-equivalence"
STEPS = {RATE_CONTROLS, RATE_AUDIO_SYNC, RATE_EXPORT_EQUIVALENCE}
DEFAULT_SOURCE = Path(".local/work/mah4.plastic")
START = 12.0
RATES = ((1.0, "1×"), (1.25, "1.25×"), (1.5, "1.5×"), (2.0, "2×"))
RATE_TOLERANCE = 0.01


def _sha256(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def _internal_files(root):
    return {str(path.relative_to(root)): path.stat().st_size
            for path in sorted(root.rglob("*")) if path.is_file()}


def _copy_requested_fixture(proof, name):
    repo_root = proof.ROOT.parent.parent if proof.ROOT.parent.name == ".worktrees" else proof.ROOT
    source = Path(os.environ.get("PLASTIC_BENCH_PROJECT", repo_root / DEFAULT_SOURCE)).resolve(strict=True)
    before_files = _internal_files(source)
    before_manifest = _sha256(source / "project.json")
    target = proof.OUT / name
    proof.run("cp", "-c", "-R", source, target)
    copied = _internal_files(target)
    assert copied == before_files, ("copy file inventory/byte sizes differ", len(before_files), len(copied))
    assert _sha256(target / "project.json") == before_manifest, "copied manifest is not byte-identical"
    project = json.loads((target / "project.json").read_text())["project"]
    paths = [Path(media["path"]) for media in project["media"].values() if media.get("path")]
    missing = [str(path) for path in paths if not path.is_file()]
    assert paths and not missing, ("requested project media missing", missing[:8])
    return source, target, before_files, before_manifest, project


def _assert_source_unchanged(source, files, manifest):
    assert _internal_files(source) == files, "original project file inventory/byte sizes changed"
    assert _sha256(source / "project.json") == manifest, "original project manifest changed"


def _make_video_fixture(proof, project_name, seconds):
    media = proof.OUT / f"{project_name}-source.mp4"
    video = f"color=0x224466:s=320x180:r=24:d={seconds}"
    proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i", video,
              "-f", "lavfi", "-i", f"sine=frequency=440:duration={seconds}",
              "-c:v", "libx264", "-threads", "2", "-pix_fmt", "yuv420p", "-c:a", "aac",
              "-shortest", media, timeout=120)
    project = proof.OUT / project_name
    proof.run(proof.BIN / "plastic", "new", media, "--out", project, timeout=30)
    proof.PROJECT_NAME = project_name
    proof.AT = 0.0
    return project


def _wait_rate(ui, rate, *, playing=None):
    def ready():
        state = ui.app()
        if state.get("playback_rate") != rate:
            return None
        if playing is not None and state.get("playing") != playing:
            return None
        return state
    return ui.wait(ready, seconds=15)


def _choose_rate(ui, rate, label):
    ui.click("timeline_rate")
    ui.wait(lambda: f"timeline_rate:{label}" in ui.targets())
    ui.click(f"timeline_rate:{label}")
    return _wait_rate(ui, rate, playing=False)


def _set_rate_while_playing(ui, rate, label):
    ui.click("timeline_rate")
    ui.wait(lambda: f"timeline_rate:{label}" in ui.targets())
    ui.click(f"timeline_rate:{label}")
    return _wait_rate(ui, rate, playing=True)


def _play(ui):
    ui.click("timeline_play")
    return ui.wait(lambda: state if (state := ui.app()).get("playing")
                   and state.get("playback_sample_at") is not None else None, seconds=15)


def _measure_rate(ui, expected, duration=8.0):
    """Fit shown-frame slope to the editor's monotonic snapshot publication clock."""
    def running():
        state = ui.app()
        assert state.get("audio_error") is None, ("audio startup failed", state.get("audio_error"))
        return state if (state.get("playing") and state.get("playback_rate") == expected
                         and not state.get("playback_buffering")
                         and isinstance(state.get("audio_frame"), int)
                         and isinstance(state.get("playback_sample_at"), (int, float))) else None

    ready = ui.wait(running, seconds=12)
    # The device clock stays at the seek frame through its initial callback and
    # pitch latency. Measure speed once PCM has started advancing source time.
    first = ui.wait(lambda: state if (state := running())
                    and state["audio_frame"] >= ready["audio_frame"] + 2 else None, seconds=3)
    t0 = float(first["playback_sample_at"])
    samples = [(t0, first["shown_frame"])]
    deadline = time.monotonic() + duration + 8
    last_stamp = t0
    while time.monotonic() < deadline:
        state = ui.app()
        assert state.get("playing") and state.get("playback_rate") == expected, (
            "playback state changed during measurement", state.get("playing"), state.get("playback_rate"), expected)
        assert not state.get("playback_buffering"), "playback buffered during rate measurement"
        assert state.get("audio_error") is None, ("audio startup failed", state.get("audio_error"))
        stamp = state.get("playback_sample_at")
        frame = state.get("shown_frame")
        assert isinstance(stamp, (int, float)) and isinstance(frame, int), (
            "missing displayed-frame sample", stamp, frame)
        if stamp != last_stamp:
            samples.append((float(stamp), frame))
            last_stamp = stamp
        if stamp - t0 >= duration:
            break
        time.sleep(0.025)
    elapsed = samples[-1][0] - samples[0][0] if samples else 0.0
    assert elapsed >= duration, ("monotonic playback sample was too short", elapsed, duration)
    assert len(samples) >= int(duration * 3), ("too few monotonic GUI samples", len(samples), elapsed)
    mean_t = statistics.fmean(t for t, _ in samples)
    mean_f = statistics.fmean(frame for _, frame in samples)
    denom = sum((t - mean_t) ** 2 for t, _ in samples)
    assert denom > 0, ("snapshot clock did not advance", len(samples), elapsed)
    fps = ui.project()["canvas"]["fps"]
    slope = sum((t - mean_t) * (frame - mean_f) for t, frame in samples) / denom / fps
    assert abs(slope - expected) <= expected * RATE_TOLERANCE, (
        "measured playhead rate outside 1% tolerance", expected, round(slope, 5), round(elapsed, 3), len(samples))
    return {"expected_rate": expected, "measured_rate": round(slope, 5),
            "duration_seconds": round(elapsed, 4), "first": samples[0], "last": samples[-1],
            "snapshot_count": len(samples)}


def _compact_picker(ui):
    editor = ui.ed
    full_size = ui.geometry()["viewport"]

    def view(title, ticks):
        with ui.proof.stable_desktop(ui.proof.DRIVE, f"View {title}", editor.proc.pid):
            editor.input.event("native_menu", menu="View", title=title)
            ui.wait(lambda: ui.geometry()["editor_zoom"]["ticks"] == ticks)
            editor.settle()

    editor.drive("resize", 840, 560)
    ui.wait(lambda: ui.geometry()["viewport"] == [840, 560])
    view("Actual Size", 0)
    results = []
    for title, ticks in (("Zoom In", range(1, 7)), ("Zoom Out", range(5, -7, -1))):
        for tick in ticks:
            view(title, tick)
        before = ui.geometry()
        view_width, view_height = before["viewport"]
        play_x, play_y = before["targets"]["timeline_play"]
        rate_x, rate_y = before["targets"]["timeline_rate"]
        assert 0 < play_x < view_width and 0 < play_y < view_height, (play_x, play_y)
        assert 0 < rate_x < view_width and 0 < rate_y < view_height, (rate_x, rate_y)
        assert abs(rate_y - play_y) <= 1 and 0 < rate_x - play_x < 65 * before["editor_zoom"]["scale"], (
            "Play and rate are not adjacent", (play_x, play_y), (rate_x, rate_y)
        )
        _choose_rate(ui, 1.25, "1.25×")
        if tick == 6:
            editor.settle()
            editor.capture(ui.proof.OUT / "bf17-rate-picker-compact-zoom.png")
        _choose_rate(ui, 1.0, "1×")
        editor.settle()
        after = ui.geometry()
        assert after["picture"] == before["picture"], (before["picture"], after["picture"])
        assert after["targets"]["timeline_play"] == [play_x, play_y]
        results.append({"zoom_ticks": tick, "picker_center": [rate_x, rate_y], "picture": after["picture"]})
    view("Actual Size", 0)
    editor.drive("resize", *full_size)
    ui.wait(lambda: ui.geometry()["viewport"] == full_size)
    editor.settle()
    return results


def controls(proof):
    original_name, original_at = proof.PROJECT_NAME, proof.AT
    name = "bf17-rate-controls.plastic"
    _make_video_fixture(proof, name, seconds=150)
    editor = proof.Editor(startup_timeout=90)
    ui = UI(proof, editor)
    try:
        initial = _wait_rate(ui, 1.0, playing=False)
        ui.click("timeline_rate")
        ui.wait(lambda: "timeline_rate:1×" in ui.targets())
        editor.settle()
        picker_shot = proof.OUT / "bf17-rate-picker-open.png"
        editor.drive("shot", picker_shot)
        ui.click("timeline_rate:1×")
        _wait_rate(ui, 1.0, playing=False)
        compact_picker = _compact_picker(ui)
        measured = []
        # Exercise all picker choices with live wall-clock playback measurements.
        for rate, label in RATES:
            proof.command("seek", at=START)
            _choose_rate(ui, rate, label)
            _play(ui)
            measured.append(_measure_rate(ui, rate))
            proof.command("pause")
            _wait_rate(ui, rate, playing=False)

        # Both the unmodified key aliases and their shifted physical-key forms are
        # supported by the active bindings and must reach the same rate action.
        _choose_rate(ui, 1.0, "1×")
        editor.drive("key", ">")
        faster_alias = _wait_rate(ui, 1.25, playing=False)
        editor.drive("key", "<")
        slower_alias = _wait_rate(ui, 1.0, playing=False)
        editor.drive("key", ".", "shift")
        faster_shift = _wait_rate(ui, 1.25, playing=False)
        editor.drive("key", ",", "shift")
        slower_shift = _wait_rate(ui, 1.0, playing=False)
        with proof.stable_desktop(proof.DRIVE, "Playback menu", editor.proc.pid):
            editor.input.event("native_menu", menu="Playback", title="Playback at 1.5×")
        menu_rate = _wait_rate(ui, 1.5, playing=False)["playback_rate"]
        _choose_rate(ui, 1.0, "1×")

        # Paused seek and seek during active playback both preserve their requested
        # target; a live picker change must also take effect without pausing.
        proof.command("seek", at=70.0)
        fps = ui.project()["canvas"]["fps"]
        paused_seek = ui.wait(lambda: state if (state := ui.app())["shown_frame"] == 70 * fps else None)
        proof.command("seek", at=START)
        _play(ui)
        phase_before = _measure_rate(ui, 1.0, duration=6)
        changed = _set_rate_while_playing(ui, 2.0, "2×")
        phase_after = _measure_rate(ui, 2.0, duration=6)
        seek_during_play = proof.command("seek", at=90.0)
        assert seek_during_play["playing"] and seek_during_play["playback_rate"] == 2.0
        assert seek_during_play["frame"] >= 90 * fps
        resumed = ui.wait(lambda: state if (state := ui.app()).get("audio_frame") is not None
                          and state["shown_frame"] >= 90 * fps else None)
        assert resumed["playing"] and resumed["playback_rate"] == 2.0
        proof.command("pause")
        return {"fixture": name, "start_state": {"rate": initial["playback_rate"],
                "paused": not initial["playing"]}, "all_rates": measured,
                "compact_picker": compact_picker,
                "rate_shortcuts": {"greater": faster_alias["playback_rate"],
                    "less": slower_alias["playback_rate"], "shift_period": faster_shift["playback_rate"],
                    "shift_comma": slower_shift["playback_rate"]},
                "picker_screenshot": str(picker_shot),
                "native_menu_rate": menu_rate,
                "paused_seek_frame": paused_seek["shown_frame"],
                "live_change": {"confirmed_rate": changed["playback_rate"],
                    "before": phase_before, "after": phase_after},
                "seek_during_playback": {"frame": resumed["shown_frame"],
                    "still_playing": resumed["playing"], "rate": resumed["playback_rate"]}}
    finally:
        if editor.proc.poll() is None:
            editor.quit()
        proof.PROJECT_NAME, proof.AT = original_name, original_at


def audio_sync(proof):
    original_name, original_at = proof.PROJECT_NAME, proof.AT
    name = "bf17-rate-mah4-copy.plastic"
    source, fixture, source_files, source_manifest, project = _copy_requested_fixture(proof, name)
    audio_tracks = [track for track in project["tracks"] if track["kind"] == "audio"]
    active_audio = [item for track in audio_tracks for item in track["items"]
                    if item["start"] / TICKS <= START < item["end"] / TICKS]
    assert active_audio, "source fixture has no audio at the requested start"
    proof.PROJECT_NAME, proof.AT = name, START
    editor = proof.Editor(startup_timeout=90)
    ui = UI(proof, editor)
    try:
        _choose_rate(ui, 2.0, "2×")
        _play(ui)
        before = ui.wait(lambda: state if (state := ui.app()).get("audio_frame") is not None
                         or state.get("audio_error") else None, seconds=20)
        assert isinstance(before.get("audio_frame"), int) and before.get("audio_error") is None, (
            "device audio clock did not start", before.get("audio_error"))
        start_clock = before.get("playback_sample_at")
        assert isinstance(start_clock, (int, float)), "missing monotonic playback clock"
        last_sample_at = None
        one_second = -1
        samples = []
        observed = 0
        max_skew = 0
        deadline = time.monotonic() + 78
        while time.monotonic() < deadline:
            state = ui.app()
            stamp, shown, audio = (state.get("playback_sample_at"), state.get("shown_frame"),
                                   state.get("audio_frame"))
            assert state.get("playing") and state.get("playback_rate") == 2.0, (
                "playback stopped or rate changed", state.get("playing"), state.get("playback_rate"))
            assert not state.get("playback_buffering"), "playback buffered during the 60-second clock proof"
            assert_audio_continuous(state, "2× heavy playback")
            assert isinstance(stamp, (int, float)) and isinstance(shown, int) and isinstance(audio, int), (
                "missing device/display clock", stamp, shown, audio)
            skew = shown - audio
            assert abs(skew) <= 1, ("display/audio clock skew exceeds one frame", skew, shown, audio)
            max_skew = max(max_skew, abs(skew))
            if stamp != last_sample_at:
                last_sample_at = float(stamp)
                observed += 1
                second = int(last_sample_at - start_clock)
                if second > one_second:
                    one_second = second
                    samples.append({"monotonic_seconds": round(last_sample_at, 6),
                                    "elapsed_seconds": round(last_sample_at - start_clock, 4),
                                    "shown_frame": shown, "audio_frame": audio,
                                    "skew_frames": skew, "buffering": False})
            if last_sample_at is not None and last_sample_at - start_clock >= 60.0:
                break
            time.sleep(0.025)
        elapsed = (last_sample_at - start_clock) if last_sample_at is not None else 0.0
        assert elapsed >= 60.0, ("playback clock did not span 60 seconds", round(elapsed, 3), observed)
        assert len(samples) >= 58, ("not enough per-second paired clock samples", len(samples))
        assert observed >= 200, ("too few fresh app clock snapshots", observed)
        fps = project["canvas"]["fps"]
        first, last = samples[0], samples[-1]
        measured = ((last["shown_frame"] - first["shown_frame"]) / fps
                    / (last["monotonic_seconds"] - first["monotonic_seconds"]))
        assert abs(measured - 2.0) <= 2.0 * RATE_TOLERANCE, (
            "2x wall-clock playhead rate outside 1% tolerance", round(measured, 5), round(elapsed, 3))
        proof.command("pause")
        final = ui.wait(lambda: state if not (state := ui.app())["playing"] else None)
        assert_audio_continuous(final, "2× heavy playback")
        hold_ms = final["presentation_max_hold_ms"]
        assert hold_ms <= MAX_PRESENTED_HOLD_MS, ("2× presentation hold", hold_ms)
        assert final["presentation_count"] > 1, final["presentation_count"]
        return {"source": str(source), "fixture_copy": str(fixture),
                "project_bytes": source_files.get("project.json"), "media_count": len(project["media"]),
                "referenced_media_count": len([m for m in project["media"].values() if m.get("path")]),
                "active_audio_items_at_start": len(active_audio), "rate": 2.0,
                "elapsed_wall_seconds": round(elapsed, 4), "measured_rate": round(measured, 5),
                "fresh_clock_snapshots_checked": observed, "one_second_clock_samples": samples,
                "maximum_abs_frame_skew": max_skew, "max_presented_hold_ms": hold_ms,
                **{key: final[key] for key in STREAM_HEALTH}}
    finally:
        if editor.proc.poll() is None:
            editor.quit()
        proof.PROJECT_NAME, proof.AT = original_name, original_at
        _assert_source_unchanged(source, source_files, source_manifest)


def _export(ui, destination, *, configure):
    ui.click("title_export")
    ui.wait(lambda: {"export_size", "export_fps", "export_path", "export_go"} <= ui.targets().keys())
    if configure:
        for _ in range(3):
            ui.click("export_size")
            ui.click("export_fps")
        ui.click("export_format")
        # MOV/H.264 uses VideoToolbox, whose SEI bytes can vary between exports.
        ui.key("c")  # Select the next MOV codec, software ProRes.
    ui.click("export_path")
    ui.ed.dialog_text(str(destination))
    ui.click("export_go")
    state = ui.wait(lambda: state if (state := ui.app()).get("exporting") is None
                    and "export_outcome" in ui.targets() else None, seconds=180)
    assert state.get("status") == f"exported {destination}", (state.get("status"), str(destination))
    assert destination.is_file() and destination.stat().st_size > 0
    probe = json.loads(ui.proof.run("ffprobe", "-v", "error", "-select_streams", "v:0",
                                    "-show_entries", "stream=codec_name,width,height,avg_frame_rate",
                                    "-show_entries", "format_tags=major_brand", "-of", "json", destination))
    stream = probe["streams"][0]
    assert (stream["codec_name"], stream["width"], stream["height"], stream["avg_frame_rate"]) == (
        "prores", 854, 480, "24/1"), probe
    assert probe["format"]["tags"]["major_brand"].strip() == "qt", probe
    result = {"bytes": destination.stat().st_size, "sha256": _sha256(destination),
              "probe": probe}
    ui.ed.close_export_result()
    return result


def export_equivalence(proof):
    original_name, original_at = proof.PROJECT_NAME, proof.AT
    name = "bf17-rate-export.plastic"
    _make_video_fixture(proof, name, seconds=2)
    editor = proof.Editor(startup_timeout=90)
    ui = UI(proof, editor)
    original_project = (proof.OUT / name / "project.json").read_bytes()
    try:
        _wait_rate(ui, 1.0, playing=False)
        exports = []
        for index, (rate, label) in enumerate(RATES):
            _choose_rate(ui, rate, label)
            destination = proof.OUT / f"bf17-rate-export-{rate:g}x.mov"
            result = _export(ui, destination, configure=index == 0)
            assert ui.app().get("playback_rate") == rate, ("export changed preview rate", rate)
            exports.append({"rate": rate, "destination": str(destination), **result})
        assert len({result["sha256"] for result in exports}) == 1, ("rate change affected exported bytes", exports)
        assert not ui.app()["dirty"], "rate controls changed the exported project"
        assert (proof.OUT / name / "project.json").read_bytes() == original_project, (
            "rate controls changed the project manifest")
        return {"fixture": name, "exports": exports, "byte_identical": True}
    finally:
        if editor.proc.poll() is None:
            editor.quit()
        proof.PROJECT_NAME, proof.AT = original_name, original_at
