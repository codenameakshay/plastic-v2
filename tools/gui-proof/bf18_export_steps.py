"""Visible-output assertions shared by BF18 export proof cases."""

import hashlib
import json
import math
import os
import re
import subprocess
from array import array
from pathlib import Path


INTEGRATED_LUFS = re.compile(r"^\s*I:\s*(-?\d+(?:\.\d+)?)\s+LUFS\s*$", re.MULTILINE)
TRUE_PEAK_DBFS = re.compile(r"^\s*Peak:\s*(-?\d+(?:\.\d+)?)\s+dBFS\s*$", re.MULTILINE)
NAMES = {
    "bf18-preset-roundtrip",
    "bf18-loudness-true-peak",
    "bf18-srt-edit-timing",
    "bf18-burnt-vs-clean-pixels",
    "bf18-source-refusal-reveal",
    "bf18-progress-after-close",
    "bf18-warning-override",
    "bf18-timeline-finalcut",
    "bf18-timeline-premiere",
    "bf18-video-range-pointer",
    "bf18-video-range-keyboard",
    "bf18-video-range-selection",
    "export-replace-needs-confirm",
    "export-replace-dismisses-without-write",
    "export-cancel-keeps-earlier-file",
}
CASES = {}
TICKS = 705600000


def proof_source(ui):
    media = ui.video()["items"][0]["media"]
    project = ui.proof.OUT / ui.proof.PROJECT_NAME
    source = (project / ui.project()["media"][media]["path"]).resolve(strict=True)
    assert source.is_relative_to(ui.proof.OUT), source
    return source


def _export_and_probe(ui, dest):
    from ui_steps import expect_export_finished

    ui.click("export_path")
    ui.ed.dialog_text(str(dest))
    ui.click("export_go")
    expect_export_finished(ui, dest)
    result = json.loads(ui.proof.run(
        "ffprobe", "-v", "error", "-select_streams", "v:0",
        "-show_entries", "stream=codec_name,width,height,avg_frame_rate,duration",
        "-of", "json", dest,
    ))
    assert len(result["streams"]) == 1, result
    return result["streams"][0]


def _verify_bf14_fixture(ui):
    original = ui.video()["items"][0]
    project = ui.proof.OUT / ui.proof.PROJECT_NAME
    silent = ui.proof.OUT / "silent-picture.mp4"
    ui.proof.run("ffmpeg", "-nostdin", "-v", "error", "-i", proof_source(ui),
                 "-c:v", "copy", "-an", silent)
    ui.proof.run(ui.proof.BIN / "plastic", "media", "add", project, silent, "--id", "silent-picture")
    source = dict(original, media="silent-picture")
    t = TICKS
    jump = dict(source, id="bf14-target-jump", name="BF14 target jump",
                start=round(2.5 * t), end=round(4.5 * t), src_in=round(4.5 * t), audio=None)
    flash = dict(source, id="bf14-picture-flash", name="BF14 picture flash",
                 start=round(4.5 * t), end=round(4.58 * t), src_in=round(0.5 * t), audio=None)
    after_gap = dict(source, id="bf14-after-flash", name="BF14 after flash",
                     start=round(4.58 * t), end=round(6 * t), src_in=round(6 * t), audio=None)
    left = dict(source, id="bf14-gap-before", name="BF14 gap before",
                start=0, end=round(2.5 * t), src_in=0, audio=None)
    ui.seed({"op": "delete", "item": source["id"]},
            {"op": "insert", "track": ui.video()["id"], "item": left},
            {"op": "insert", "track": ui.video()["id"], "item": jump},
            {"op": "insert", "track": ui.video()["id"], "item": flash},
            {"op": "insert", "track": ui.video()["id"], "item": after_gap})
    full = json.loads(ui.proof.run(ui.proof.BIN / "plastic", "verify", "--json", "--no-retakes", project))
    flashes = full.get("picture_flashes", [])
    expected = [row for row in flashes if row.get("item") == "bf14-picture-flash"]
    assert len(expected) == 1 and expected[0].get("reason") == "silent picture flash", full
    jump_only = json.loads(ui.proof.run(
        ui.proof.BIN / "plastic", "verify", "--json", "--no-retakes", "--from-time", "2.4", "--to-time", "2.6", project,
    ))
    assert not jump_only.get("picture_flashes"), jump_only
    return {"reported_flash": expected[0], "target_jump_range": [2.4, 2.6], "target_jump_has_no_flash": True}


def preset_roundtrip(ui):
    assert ui.project()["canvas"]["fps"] == 30, ui.project()["canvas"]
    clip = ui.video()["items"][0]
    ui.seed({"op": "patch", "item": clip["id"], "set": {"end": TICKS // 2}})
    ui.click("title_export")
    ui.click("export_preset_youtube_1080p60")
    preset_path = ui.proof.OUT / ui.proof.PROJECT_NAME / ".plastic/export-preset.json"
    preset = json.loads(preset_path.read_text())
    assert (preset["size"], preset["aspect"], preset["fps"]) == ("1080p", "Landscape 16:9", "60"), preset
    assert ui.project()["canvas"]["fps"] == 30
    ui.capture("youtube-preset-selected")
    old_pid = ui.ed.proc.pid
    ui.ed.quit()
    ui.ed = ui.proof.Editor()
    ui.click, ui.key = ui.ed.click_target, ui.ed.key
    assert ui.ed.proc.pid != old_pid
    ui.click("title_export")
    reloaded = json.loads(preset_path.read_text())
    assert reloaded == preset, reloaded
    second = ui.proof.OUT / "preset-reopened.mp4"
    second_stream = _export_and_probe(ui, second)
    assert (second_stream["width"], second_stream["height"], second_stream["avg_frame_rate"]) == (1920, 1080, "60/1"), second_stream
    ui.ed.close_export_result()
    ui.click("title_export")
    ui.click("export_canvas_fps")
    changed = ui.wait(lambda: rate if (rate := ui.app()["canvas"]["fps"]) != 30 else None)
    ui.click("export_dismiss")
    ui.key("z", "cmd")
    ui.wait(lambda: ui.app()["canvas"]["fps"] == 30)
    ui.key("z", "cmd", "shift")
    ui.wait(lambda: ui.app()["canvas"]["fps"] == changed)
    ui.key("z", "cmd")
    ui.wait(lambda: ui.app()["canvas"]["fps"] == 30)
    return {"project_fps": ui.project()["canvas"]["fps"], "preset": preset,
            "reopened_export": second_stream, "canvas_fps_undo_redo": [changed, 30, changed, 30]}


CASES["bf18-preset-roundtrip"] = preset_roundtrip


def _range_fixture(ui):
    project = ui.proof.OUT / ui.proof.PROJECT_NAME
    source = ui.proof.OUT / "picture-and-tone-boundaries.mov"
    colors = ("green", "red", "blue", "yellow")
    ends = (1, 1.75, 2.5)
    draw = ",".join(
        f"drawbox=c={color}:t=fill:enable='gte(t,{at})'"
        for color, at in zip(colors[1:], ends)
    )
    hz = "if(lt(t,1),330,if(lt(t,1.75),620,if(lt(t,2.5),950,1350)))"
    ui.proof.run("ffmpeg", "-nostdin", "-v", "error",
                 "-f", "lavfi", "-i", "color=green:s=320x180:r=60:d=4",
                 "-f", "lavfi", "-i", f"aevalsrc='0.3*sin(2*PI*t*{hz})':s=48000:d=4",
                 "-vf", draw, "-c:v", "h264_videotoolbox", "-c:a", "pcm_s16le", source)
    ui.proof.run(ui.proof.BIN / "plastic", "media", "add", project, source, "--id", "range-boundaries")
    original = ui.video()["items"][0]
    clip = dict(original, media="range-boundaries", start=602 * TICKS, end=606 * TICKS, src_in=0,
                audio={"volume": 100})
    tail = dict(clip, id="range-tail", start=639 * TICKS, end=640 * TICKS)
    ui.seed({"op": "delete", "item": original["id"]},
            *({"op": "insert", "track": ui.video()["id"], "item": item} for item in (clip, tail)))
    return project, source


def _cut_with_pointer(ui, prefs):
    def coordinate(frame, start, end):
        targets = ui.targets()
        left, y = targets["export_video_strip_left"]
        right, _ = targets["export_video_strip_right"]
        return (left - 0.5) + (right - left + 1) * (frame - start) / (end - start), y

    total = 640 * 60
    ui.ed.drive("drag", *coordinate(601 * 60, 0, total), *coordinate(606 * 60, 0, total))
    coarse = ui.wait(lambda: json.loads(prefs.read_text())["video_range"]["custom"])
    start, end = (coarse[edge] // (TICKS // 60) for edge in ("start", "end"))
    assert start < 603 * 60 < 604.5 * 60 < end, coarse
    ui.click("export_range_zoom")
    width = max(48, (end - start) * 2)
    view_start = min(total - width, max(0, start - (width - (end - start)) // 2))
    for edge, at in (("in", 603), ("out", 604.5)):
        handle = ui.targets()[f"export_video_handle_{edge}"]
        ui.ed.drive("drag", *handle, *coordinate(round(at * 60), view_start, view_start + width))


def _mono_samples(media):
    raw = subprocess.check_output(["ffmpeg", "-nostdin", "-v", "error", "-i", str(media), "-vn",
                                   "-ac", "1", "-f", "f32le", "-"], timeout=30)
    return array("f", raw)


def _probe_cut(ui, media, expected_audio):
    entry = "stream=codec_type,nb_read_frames,avg_frame_rate,duration,sample_rate"
    video, audio = json.loads(ui.proof.run(
        "ffprobe", "-v", "error", "-count_frames", "-show_entries", entry, "-of", "json", media,
    ))["streams"]
    assert (video["nb_read_frames"], video["avg_frame_rate"], float(video["duration"])) == ("90", "60/1", 1.5), video
    assert audio["sample_rate"] == "48000" and abs(float(audio["duration"]) - 1.5) < 0.025, audio
    boundary_rgb = [list(rgb_frame(ui.proof, media, at)[:3]) for at in (0, 89 / 60)]
    for color, channel in zip(boundary_rgb, (0, 2)):
        assert color[channel] > 225 and all(v < 28 for c, v in enumerate(color) if c != channel), boundary_rgb
    mono = _mono_samples(media)
    assert 72000 <= len(mono) < 73024, len(mono)

    def crossing_hz(samples):
        count = sum(a <= 0 < b for a, b in zip(samples, samples[1:]))
        return count * 48000 / len(samples)

    hz = [crossing_hz(mono[start:start + 4800]) for start in (480, 66720)]
    assert abs(hz[0] - 620) <= 10 and abs(hz[1] - 950) <= 10, hz
    def correlation_at(start):
        a = expected_audio[start:start + 4800]
        b = mono[start:start + 4800]
        return sum(x * y for x, y in zip(a, b)) / math.sqrt(sum(x*x for x in a) * sum(y*y for y in b))

    correlation = [correlation_at(start) for start in (0, 33_600, 67_200)]
    assert min(correlation) > 0.99, correlation
    return {"frames": 90, "fps": 60, "boundary_rgb": boundary_rgb, "boundary_hz": hz,
            "source_audio_correlation": correlation}, mono[:72000]


def video_range(ui, *, pointer):
    project, source = _range_fixture(ui)
    prefs = project / ".plastic/export-preset.json"
    edit_before = hashlib.sha256((project / "project.json").read_bytes()).hexdigest()
    ui.click("title_export")
    ui.click("export_preset_youtube_1080p60")
    ui.click("export_range_custom")
    if pointer:
        _cut_with_pointer(ui, prefs)
    else:
        ui.key("tab")
        ui.key("return")
        assert "Export in" in (ui.app()["prompt"] or ""), ui.app()["prompt"]
        ui.ed.dialog_text("603.0")
        ui.click("export_range_out")
        ui.ed.dialog_text("00:10:04.500000")
    expected = {"mode": "custom", "custom": {"start": 603 * TICKS, "end": 1209 * TICKS // 2}}
    current_range = lambda: json.loads(prefs.read_text())["video_range"]
    assert current_range() == expected, current_range()
    ui.capture("video-range-pointer" if pointer else "video-range-keyboard")

    ui.ed.quit()
    ui.ed = ui.proof.Editor()
    ui.click, ui.key = ui.ed.click_target, ui.ed.key
    ui.click("title_export")
    ui.wait(lambda: "export_range_in" in ui.targets() and "export_range_out" in ui.targets())
    dest = ui.proof.OUT / "range-gui.mp4"
    _export_and_probe(ui, dest)
    expected_audio = _mono_samples(source)[48000:120000]
    gui, gui_audio = _probe_cut(ui, dest, expected_audio)
    ref = ui.proof.OUT / "range-cli.mp4"
    ui.proof.run(ui.proof.BIN / "plastic", "export", project, ref, "--from", "603", "--to", "604.5",
                 "--fps", "60", "--size", "1920x1080", timeout=60)
    cli, cli_audio = _probe_cut(ui, ref, expected_audio)
    assert gui["boundary_rgb"] == cli["boundary_rgb"], (gui, cli)
    rms_delta = math.sqrt(sum((a - b)**2 for a, b in zip(gui_audio, cli_audio)) / len(cli_audio))
    assert rms_delta < 0.002, rms_delta
    assert current_range() == expected, current_range()
    assert not ui.app()["dirty"]
    assert hashlib.sha256((project / "project.json").read_bytes()).hexdigest() == edit_before
    return {"input": "pointer" if pointer else "keyboard", "saved_and_reopened": expected,
            "gui": gui, "cli": cli, "audio_rms_delta": rms_delta, "unchanged_project_sha256": edit_before}


CASES["bf18-video-range-pointer"] = lambda ui: video_range(ui, pointer=True)
CASES["bf18-video-range-keyboard"] = lambda ui: video_range(ui, pointer=False)


def selection_range(ui):
    from ui_steps import expect_export_finished

    _verify_bf14_fixture(ui)
    row = ui.proof.video_row()
    ui.ed.select_clip(3, row, "bf14-target-jump")
    ui.ed.select_clip(5.5, row, "bf14-after-flash", extend=True)
    selection = set(ui.app()["selections"])
    project = ui.proof.OUT / ui.proof.PROJECT_NAME
    prefs = project / ".plastic/export-preset.json"
    edit_before = hashlib.sha256((project / "project.json").read_bytes()).hexdigest()
    ui.click("title_export")
    ui.click("export_range_selection")
    assert json.loads(prefs.read_text())["video_range"]["mode"] == "selection"
    ui.click("export_range_entire")
    assert json.loads(prefs.read_text())["video_range"]["mode"] == "entire"
    ui.click("export_range_selection")
    ui.click("export_preset_youtube_1080p60")
    dest = ui.proof.OUT / "selected-clips.mp4"
    ui.click("export_path")
    ui.ed.dialog_text(str(dest))
    ui.click("export_go")
    ui.wait(lambda: "export_warning_jump_0" in ui.targets(), seconds=30)
    ui.click("export_warning_jump_0")
    ui.wait(lambda: abs(ui.app()["playhead"] - 4.5) <= 1 / 30)
    assert set(ui.app()["selections"]) == selection, ui.app()["selections"]
    ui.click("export_anyway")
    expect_export_finished(ui, dest)
    video = json.loads(ui.proof.run(
        "ffprobe", "-v", "error", "-select_streams", "v:0", "-count_frames",
        "-show_entries", "stream=nb_read_frames,avg_frame_rate", "-of", "json", dest,
    ))["streams"][0]
    assert (video["nb_read_frames"], video["avg_frame_rate"]) == ("210", "60/1"), video
    assert not ui.app()["dirty"]
    assert hashlib.sha256((project / "project.json").read_bytes()).hexdigest() == edit_before
    return {"preserved_selection": sorted(selection), "range_seconds": [2.5, 6], "video": video}


CASES["bf18-video-range-selection"] = selection_range


def timeline_export(ui, *, target, suffix, root_token):
    ui.click("title_export")
    ui.click(target)
    dest = ui.proof.OUT / f"{ui.proof.PROJECT_NAME}-{suffix}"
    ui.click("export_path")
    ui.ed.dialog_text(str(dest))
    ui.click("export_go")
    from ui_steps import expect_export_finished
    expect_export_finished(ui, dest)
    data = dest.read_bytes()
    assert data.startswith(b"<?xml") or data.startswith(b"\xef\xbb\xbf<?xml"), data[:80]
    text = data.decode("utf-8-sig")
    assert root_token in text, text[:500]
    return {"destination": target, "bytes": len(data), "root_token": root_token}


CASES["bf18-timeline-finalcut"] = lambda ui: timeline_export(
    ui, target="export_destination_finalcut", suffix="timeline.fcpxml", root_token="fcpxml",
)
CASES["bf18-timeline-premiere"] = lambda ui: timeline_export(
    ui, target="export_destination_premiere", suffix="timeline.xml", root_token="xmeml",
)


def warning_override(ui):
    from ui_steps import expect_export_finished

    fixture = _verify_bf14_fixture(ui)
    dest = ui.proof.OUT / "warning-override.mp4"
    ui.click("title_export")
    if "export_preset_same" in ui.targets():
        ui.click("export_preset_same")
    ui.click("export_path")
    ui.ed.dialog_text(str(dest))
    ui.click("export_go")
    warning = ui.wait(lambda: s if (s := ui.app()).get("exporting") is None
                      and (dest.exists() or "export_anyway" in s["geometry"]["targets"]) else None, seconds=30)
    assert not dest.exists(), "quick-verify warning must block publication until override"
    ui.capture("warning-blocked-before-override")
    targets = [key for key in ui.targets() if key.startswith("export_warning_jump_")]
    assert targets, "missing actionable verify warning"
    for jump in targets:
        ui.click(jump)
        if abs(ui.app()["playhead"] - fixture["reported_flash"]["timeline_from"]) <= 1 / 30:
            break
    else:
        raise AssertionError(f"no verify warning jumped to the flash: {ui.app()['playhead']}")
    ui.click("export_anyway")
    ui.wait(lambda: "export_anyway" not in ui.targets())
    expect_export_finished(ui, dest)
    assert "export_warnings" in ui.targets(), ui.targets()
    logs = list((ui.proof.OUT / ui.proof.PROJECT_NAME / ".plastic").rglob("*.log"))
    assert any("silent picture flash" in path.read_text() for path in logs), logs
    return {"blocked_until_override": True, "warning_preserved": True,
            "preflight_status": warning["status"], **fixture}


CASES["bf18-warning-override"] = warning_override


def loudness_export(ui):
    project = ui.proof.OUT / ui.proof.PROJECT_NAME
    wav = ui.proof.OUT / "high-crest.wav"
    signal = r"aevalsrc=0.17*sin(2*PI*1000*t)+if(lt(mod(t\,0.73)\,0.003)\,0.66*sin(2*PI*7000*t)\,0):s=48000:d=4"
    ui.proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i", signal,
                 "-af", "pan=stereo|c0=c0|c1=c0", "-c:a", "pcm_f32le", wav)
    before = ebur128(wav)
    assert -14 - before["integrated_lufs"] > -1.5 - before["true_peak_dbfs"], before
    ui.proof.run(ui.proof.BIN / "plastic", "media", "add", project, wav, "--id", "crest")
    ui.seed({"op": "patch", "item": ui.video()["items"][0]["id"], "set": {"end": 4 * TICKS, "audio": None}},
            {"op": "add_track", "id": "mix", "name": "High crest mix", "kind": "audio", "index": 1},
            {"op": "insert", "track": "mix", "item": {
                "id": "crest-clip", "name": "High crest", "type": "audio", "media": "crest", "src_in": 0,
                "start": 0, "end": 4 * TICKS, "gain": {"volume": 100},
            }})
    ui.click("title_export")
    if "export_preset_same" in ui.targets():
        ui.click("export_preset_same")
    ui.click("export_audio_enable")
    assert {"export_audio_target", "export_audio_ceiling"} <= ui.targets().keys()
    ui.capture("loudness-settings")
    dest = ui.proof.OUT / "mastered.mp4"
    _export_and_probe(ui, dest)
    result = check_export_loudness(dest, ceiling_dbfs=-1.5)
    logs = list((project / ".plastic").rglob("*.log"))
    assert any("LUFS" in path.read_text() and "dBTP" in path.read_text() for path in logs), logs
    return {"source": before, "delivery": result, "measured_result_reported": True}


def seed_caption(ui):
    ui.seed({"op": "patch", "item": ui.video()["items"][0]["id"], "set": {"end": 2 * TICKS}},
            {"op": "add_track", "id": "delivery-captions", "name": "Captions", "kind": "caption", "index": 0},
            {"op": "insert", "track": "delivery-captions", "item": {
                "id": "edited-cue", "name": "Edited cue", "type": "caption", "text": "ORIGINAL WORDS", "words": [],
                "start": 0, "end": 2 * TICKS,
                "style": {"preset": "classic", "position": "center", "highlight": "#FFFFFF", "overrides": {"font_size": 130}},
            }})
    ui.seed({"op": "patch", "item": "edited-cue", "set": {
        "start": TICKS // 2, "end": TICKS * 3 // 2, "text": "EDITED CUE",
    }})


def srt_edit_timing(ui):
    seed_caption(ui)
    ui.click("title_export")
    ui.click("export_srt_sidecar")
    ui.click("export_preset_same")
    dest = ui.proof.OUT / "caption-delivery.mp4"
    _export_and_probe(ui, dest)
    sidecar = dest.with_suffix(".srt").read_text()
    assert sidecar == "1\n00:00:00,500 --> 00:00:01,500\nEDITED CUE\n\n", sidecar
    return {"edited_srt": sidecar, "saved_cue": ui.item("edited-cue")}


def rgb_frame(p, path, at):
    data = subprocess.check_output(["ffmpeg", "-nostdin", "-v", "error", "-ss", str(at), "-i", str(path),
                                    "-frames:v", "1", "-vf", "scale=320:180", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"],
                                   timeout=30)
    assert len(data) == 320 * 180 * 3, (p.OUT, path, len(data))
    return data


def burnt_vs_clean(ui):
    seed_caption(ui)
    source = proof_source(ui)
    ui.click("title_export")
    ui.wait(lambda: "export_burn_captions" in ui.targets())
    ui.click("export_preset_same")
    burnt = ui.proof.OUT / "burned.mp4"
    burnt_stream = _export_and_probe(ui, burnt)
    ui.ed.close_export_result()
    ui.click("title_export")
    ui.click("export_burn_captions")
    ui.capture("burned-caption-toggle-off")
    clean = ui.proof.OUT / "clean.mp4"
    clean_stream = _export_and_probe(ui, clean)
    for stream in (burnt_stream, clean_stream):
        assert (stream["width"], stream["height"], stream["avg_frame_rate"]) == (320, 180, "30/1"), stream
    frame = lambda path, at: rgb_frame(ui.proof, path, at)
    difference = lambda a, b: sum(abs(left - right) for left, right in zip(a, b)) / len(a)
    clean_pixels, burnt_pixels = frame(clean, 1), frame(burnt, 1)
    source_pixels = frame(source, 1)
    assert source_pixels == frame(source, 0.2), "control and cue frames must use the same source pixels"
    flat_control = clean_pixels[:3] * (320 * 180)
    clean_error = difference(flat_control, clean_pixels)
    base_error = difference(source_pixels, clean_pixels)
    assert clean_error < 1, ("clean frame is no longer flat during the cue", clean_error)
    changed = [(pixel % 320, pixel // 320) for pixel in range(320 * 180)
               if max(abs(a - b) for a, b in zip(clean_pixels[pixel*3:pixel*3+3], burnt_pixels[pixel*3:pixel*3+3])) > 24]
    assert len(changed) >= 150 and sum(50 <= y <= 130 for _, y in changed) / len(changed) > 0.95, len(changed)
    assert difference(frame(burnt, 0.2), frame(clean, 0.2)) < 4
    return {"clean_control_mean_error": clean_error,
            "source_encode_mean_error": base_error, "caption_changed_pixels": len(changed)}


def source_refusal_reveal(ui):
    source = proof_source(ui)

    def refuse(path, capture):
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        ui.click("title_export")
        ui.click("export_path")
        ui.ed.dialog_text(str(path))
        ui.click("export_go")
        blocked = ui.wait(lambda: status if "aliases project input" in (status := ui.app().get("status") or "")
                          or "export_replace" in ui.targets() else None, seconds=10)
        assert "aliases project input" in blocked, blocked
        assert ui.app()["exporting"] is None and "export_replace" not in ui.targets()
        assert hashlib.sha256(path.read_bytes()).hexdigest() == digest
        ui.capture(capture)
        if "export_done" in ui.targets():
            ui.ed.close_export_result()
        else:
            ui.click("export_dismiss")
        return {"status": blocked, "preserved_sha256": digest}

    current_refusal = refuse(source, "current-source-refusal")
    ui.click("title_export")
    ui.click("export_preset_same")
    dest = ui.proof.OUT / "fresh-delivery.mp4"
    _export_and_probe(ui, dest)
    ui.click("export_reveal")
    witness = ui.proof.OUT / ui.proof.PROJECT_NAME / ".plastic/export-reveal-request.json"
    request = ui.wait(lambda: json.loads(witness.read_text()) if witness.exists() else None)
    assert request == {"executable": "/usr/bin/open", "args": ["-R", str(dest)]}, request
    ui.ed.close_export_result()
    library = Path(os.environ["PLASTIC_LIBRARY"]).resolve(strict=True)
    assert library.is_relative_to(ui.proof.OUT), library
    downstream = library / "Uses earlier export.plastic"
    ui.proof.run(ui.proof.BIN / "plastic", "new", dest, "-o", downstream)
    assets = json.loads((downstream / "project.json").read_text())["project"]["media"]
    ui.proof.run(ui.proof.BIN / "plastic", "media", "relink", downstream, next(iter(assets)), dest)
    assets = json.loads((downstream / "project.json").read_text())["project"]["media"]
    assert any((downstream / item["path"]).resolve() == dest for item in assets.values()), assets
    library_refusal = refuse(dest, "library-source-refusal")
    return {"current_source": current_refusal, "library_source": library_refusal, "reveal_request": request}


def progress_after_close(ui):
    from ui_steps import expect_export_finished, start_encoding

    ui.click("title_export")
    if "export_preset_youtube_4k60" in ui.targets():
        ui.click("export_preset_youtube_4k60")
    else:
        ui.click("export_size")
    dest = ui.proof.OUT / "background.mp4"
    ui.click("export_path")
    ui.ed.dialog_text(str(dest))
    started = start_encoding(ui)
    pid = ui.ed.proc.pid
    target = started["geometry"]["targets"]["export_progress_dismiss"]
    ui.ed.drive("click", *target, prime=False)
    background = ui.wait(lambda: state if (state := ui.app())["exporting"] is not None
                         and "export_progress" not in state["geometry"]["targets"] else None, seconds=5)
    ui.wait(lambda: (progress := ui.app()["exporting"]) and progress["progress"] > background["exporting"]["progress"], seconds=20)
    assert ui.app()["pid"] == pid
    ui.wait(lambda: ui.app()["exporting"] is None, seconds=120)
    assert "export_outcome" not in ui.targets()
    ui.click("title_export")
    expect_export_finished(ui, dest)
    return {"same_editor_pid": pid, "closed_at_percent": background["exporting"]["percent"], "video_bytes": dest.stat().st_size}


CASES.update({
    "bf18-loudness-true-peak": loudness_export,
    "bf18-srt-edit-timing": srt_edit_timing,
    "bf18-burnt-vs-clean-pixels": burnt_vs_clean,
    "bf18-source-refusal-reveal": source_refusal_reveal,
    "bf18-progress-after-close": progress_after_close,
})


def _seed_existing_export(ui):
    from ui_steps import expect_export_finished

    dest = ui.proof.OUT / "previous-export.mp4"
    ui.click("title_export")
    ui.click("export_path")
    ui.ed.dialog_text(str(dest))
    ui.click("export_go")
    expect_export_finished(ui, dest)
    digest = __import__("hashlib").sha256(dest.read_bytes()).hexdigest()
    ui.ed.close_export_result()
    return dest, digest


def replacement_confirmation(ui):
    dest, digest = _seed_existing_export(ui)
    ui.click("title_export")
    ui.click("export_go")
    state = ui.wait(lambda: s if (s := ui.app()).get("exporting") is None
                    and "export_replace" in s["geometry"]["targets"] else None)
    assert "already exists" in (state.get("status") or ""), state
    assert __import__("hashlib").sha256(dest.read_bytes()).hexdigest() == digest
    return {"confirmation_required": True, "existing_file_preserved": True}


def replacement_dismiss(ui):
    dest, digest = _seed_existing_export(ui)
    ui.click("title_export")
    ui.click("export_go")
    ui.wait(lambda: "export_dismiss" in ui.targets() and "export_replace" in ui.targets())
    ui.click("export_dismiss")
    ui.wait(lambda: "export_replace" not in ui.targets())
    assert __import__("hashlib").sha256(dest.read_bytes()).hexdigest() == digest
    return {"dismissed": True, "existing_file_preserved": True}


def replacement_cancel_keeps_old(ui):
    dest, digest = _seed_existing_export(ui)
    ui.click("title_export")
    ui.click("export_preset_youtube_4k60")
    ui.click("export_go")
    ui.wait(lambda: "export_replace" in ui.targets())
    ui.click("export_replace")
    from ui_steps import click_export_confirmation
    encoding = ui.wait(lambda: s if (s := ui.app()).get("exporting")
                       and s["exporting"].get("stage") == "video"
                       and s["exporting"].get("progress", 0) > 0
                       and "export_cancel" in s["geometry"]["targets"] else None, seconds=90)
    ui.ed.drive("click", *encoding["geometry"]["targets"]["export_cancel"], prime=False)
    click_export_confirmation(ui.proof, ui.ed, "export_confirm_cancel")
    ui.wait(lambda: ui.app()["exporting"] is None and ui.app()["status"] == "export cancelled", seconds=60)
    ui.wait(lambda: {"export_outcome", "export_done"} <= ui.targets().keys())
    assert __import__("hashlib").sha256(dest.read_bytes()).hexdigest() == digest
    assert not list(ui.proof.OUT.glob(".plastic-export-*"))
    return {"cancelled": True, "earlier_file_preserved": True}


CASES["export-replace-needs-confirm"] = replacement_confirmation
CASES["export-replace-dismisses-without-write"] = replacement_dismiss
CASES["export-cancel-keeps-earlier-file"] = replacement_cancel_keeps_old


def ebur128(path):
    """Read the final audio stream's integrated loudness and oversampled true peak."""
    result = subprocess.run(
        ["ffmpeg", "-nostdin", "-hide_banner", "-v", "info", "-i", str(Path(path)),
         "-filter_complex", "ebur128=peak=true", "-f", "null", "-"],
        check=True, capture_output=True, text=True,
    )
    log = result.stderr
    integrated = INTEGRATED_LUFS.search(log)
    peak = TRUE_PEAK_DBFS.search(log)
    assert integrated, f"ffmpeg ebur128 summary has no integrated loudness for {path}:\n{log}"
    assert peak, f"ffmpeg ebur128 summary has no true peak for {path}:\n{log}"
    return {"integrated_lufs": float(integrated.group(1)), "true_peak_dbfs": float(peak.group(1))}


def check_export_loudness(path, *, target_lufs=-14.0, tolerance_lu=0.5, ceiling_dbfs=-1.0):
    result = ebur128(path)
    assert math.isfinite(result["integrated_lufs"]) and math.isfinite(result["true_peak_dbfs"]), result
    assert abs(result["integrated_lufs"] - target_lufs) <= tolerance_lu, {
        **result, "target_lufs": target_lufs, "tolerance_lu": tolerance_lu,
    }
    assert result["true_peak_dbfs"] <= ceiling_dbfs, {
        **result, "ceiling_dbfs": ceiling_dbfs,
    }
    return {**result, "target_lufs": target_lufs, "ceiling_dbfs": ceiling_dbfs}


def srt_time(value):
    """Convert `HH:MM:SS,mmm` into exact integer milliseconds."""
    match = re.fullmatch(r"(\d{2}):(\d{2}):(\d{2}),(\d{3})", value)
    assert match, f"invalid SRT timestamp {value!r}"
    hours, minutes, seconds, millis = (int(part) for part in match.groups())
    assert minutes < 60 and seconds < 60, f"invalid SRT timestamp {value!r}"
    return ((hours * 60 + minutes) * 60 + seconds) * 1000 + millis
