"""Window-capture proof for playback and seeking in the full mah4 edit."""

import hashlib
import json
import os
from bisect import bisect_right
from pathlib import Path

from app_steps import displayed
from ui_steps import CapturedWindow, TICKS, UI


STEP = "long-edit-playback-and-seek"
START = 600
PASSAGE = 10
RASTER = (960, 540)


def sample(image, bounds):
    x, y, w, h = bounds
    return [image.rgb(x + w * i / 160, y + h * j / 90)
            for j in range(1, 90) for i in range(1, 160)]


def capture(ui, label):
    proof = ui.proof
    path = proof.OUT / f"{label}.png"
    with proof.stable_desktop(proof.DRIVE, label, ui.ed.proc.pid):
        before = ui.app()
        ui.ed.capture(path)
        after = ui.app()
    assert before["geometry"]["picture"] == after["geometry"]["picture"], label
    first, last = before["shown_frame"], after["shown_frame"]
    assert 0 <= last - first <= 90, (label, first, last)
    return label, path, before["geometry"], first, last


def references(proof, fixture, frames, fps, name):
    times = ",".join(str((frame - 0.5) / fps) for frame in frames)
    rows = json.loads(proof.run(
        proof.BIN / "plastic", "look", fixture, "--fresh", "--at", times,
        "--width", RASTER[0], "--out", proof.OUT / name,
        env=proof.code_cache_env(proof.OUT / "code-cache" / "reference"), timeout=150,
    ))["frames"]
    assert len(rows) == len(frames) and all(not row["warnings"] for row in rows), rows
    return dict(zip(frames, [row["frame"] for row in rows]))


def delta(a, b):
    return max(abs(x - y) for x, y in zip(a, b))


def caption_errors(capture, bounds, full, bare):
    x, y, w, h = bounds
    aw, ah = RASTER
    with_caption = without_caption = changed = 0
    for row in range(2, ah // 5, 2):
        for col in range(aw // 8, 7 * aw // 8, 2):
            text, clean = full.rgb(col, row), bare.rgb(col, row)
            if delta(text, clean) > 25:
                pixel = capture.rgb(x + w * col / aw, y + h * row / ah)
                with_caption += delta(pixel, text)
                without_caption += delta(pixel, clean)
                changed += 1
    if changed < 12:
        return None
    return with_caption / changed, without_caption / changed, changed


def verify_captures(proof, project, shots, fps, *, require_caption=True):
    fixture = proof.OUT / proof.PROJECT_NAME
    clean = proof.OUT / "without-captions.plastic"
    clean.mkdir()
    manifest = json.loads((fixture / "project.json").read_text())
    manifest["project"]["tracks"] = [t for t in project["tracks"] if t["kind"] != "caption"]
    (clean / "project.json").write_text(json.dumps(manifest))

    # A playing capture is bracketed by two reads of the last presented frame.
    # Allow two additional display ticks either side for mailbox/compositor latency.
    windows = {label: range(first - 2, last + 3, 4) if label.startswith("play-") else (first,)
               for label, _, _, first, last in shots}
    frames = sorted({frame for window in windows.values() for frame in window})
    full = references(proof, fixture, frames, fps, "reference-with-captions")
    bare = references(proof, clean, frames, fps, "reference-without-captions")
    results = []
    for label, path, geom, first, last in shots:
        capture = CapturedWindow(path, geom["viewport"])
        pixels = sample(capture, geom["picture"])
        candidates = []
        for frame in windows[label]:
            complete = CapturedWindow(full[frame], RASTER)
            picture = CapturedWindow(bare[frame], RASTER)
            caption = caption_errors(capture, geom["picture"], complete, picture)
            if caption is None and require_caption:
                continue
            picture_error = sum(delta(a, b) for a, b in zip(pixels, sample(complete, (0, 0, *RASTER)))) / len(pixels)
            with_caption, without_caption, count = caption or (0, 0, 0)
            matches = picture_error < 16 and (not count or with_caption < without_caption * 0.75)
            candidates.append((not matches, picture_error + with_caption / 5, frame,
                               picture_error, with_caption, without_caption, count))
        assert candidates, f"{label}: no caption pixels in expected frames {list(windows[label])}"
        _, _, frame, picture_error, with_caption, without_caption, count = min(candidates)
        assert picture_error < 16, (label, first, last, frame, picture_error)
        if count:
            assert with_caption < without_caption * 0.75, (label, frame, with_caption, without_caption)
        results.append({"capture": path.name, "shown_range": [first, last], "reference": frame,
                        "picture_error": round(picture_error, 2), "caption_pixels": count,
                        "caption_error": round(with_caption, 2), "without_caption_error": round(without_caption, 2)})
    return results


def exercise(proof):
    root = proof.ROOT.parent.parent if proof.ROOT.parent.name == ".worktrees" else proof.ROOT
    source = Path(os.environ.get("PLASTIC_BENCH_PROJECT", root / ".local/work/mah4.plastic"))
    original = source / "project.json"
    digest = hashlib.sha256(original.read_bytes()).hexdigest()
    name, at = proof.PROJECT_NAME, proof.AT
    proof.PROJECT_NAME, proof.AT = "mah4-copy.plastic", START
    editor = None
    try:
        fixture = proof.OUT / proof.PROJECT_NAME
        proof.copied_project(source, fixture)
        saved = (fixture / "project.json").read_bytes()
        project = proof.project()
        fps = project["canvas"]["fps"]
        items = [item for track in project["tracks"] for item in track["items"]]
        assert len(items) == 5111 and fps == 60
        cuts = sorted({(item["start"] * fps + TICKS - 1) // TICKS for item in items if item["type"] == "video"
                       and START * TICKS < item["start"] < (START + PASSAGE) * TICKS})
        assert len(cuts) >= 3, cuts
        captions = sorted((item for item in items if item["type"] == "caption"),
                          key=lambda item: (item["start"], item["id"]))

        editor = proof.Editor(startup_timeout=90)
        ui = UI(proof, editor)
        start = displayed(ui, START * fps, seconds=75)
        assert not start["playing"] and 2540 < start["duration"] < 2560, start
        ui.click("timeline_play")
        shots = []
        for offset in (1, 3.4, 5.6, 8.1):
            threshold = round((START + offset) * fps)
            ui.wait(lambda: (s := ui.app())["playing"] and s["shown_frame"] >= threshold, seconds=30)
            shot = capture(ui, f"play-{offset}")
            assert threshold <= shot[-2] < threshold + fps * 0.5, shot
            if shots:
                assert shot[-2] > shots[-1][-1], (shots[-1], shot)
            shots.append(shot)
        ui.wait(lambda: (s := ui.app())["playing"] and s["shown_frame"] >= (START + PASSAGE) * fps, seconds=30)
        played_through = ui.app()["shown_frame"]
        proof.command("pause")
        for second in (605.5, 9.0):
            frame = round(second * fps)
            proof.command("seek", at=second)
            displayed(ui, frame, seconds=40)
            editor.settle()
            shot = capture(ui, f"seek-{frame}")
            assert shot[-2:] == (frame, frame), shot
            shots.append(shot)
        ui.click("rail_captions")
        row = 2
        caption = captions[row]
        frame = (caption["start"] * fps + TICKS - 1) // TICKS
        ui.click(f"transcript_caption_{row}")
        state = displayed(ui, frame, seconds=40)
        assert state["selection"] == caption["id"] and not state["playing"], state
        editor.settle()
        shot = capture(ui, f"transcript-{frame}")
        assert shot[-2:] == (frame, frame), shot
        shots.append(shot)
        assert (fixture / "project.json").read_bytes() == saved and not ui.app()["dirty"]
        editor.quit()
        editor = None
        captures = verify_captures(proof, project, shots, fps)
        visited = {bisect_right(cuts, row["reference"]) for row in captures if row["capture"].startswith("play-")}
        assert len(visited) == len(cuts) + 1, ("playing captures must span each cut", cuts, captures)
        return {"items": len(items), "duration": start["duration"], "cut_frames": cuts,
                "played_frames": [START * fps, played_through],
                "transcript": caption["text"], "captures": captures}
    finally:
        if editor is not None:
            editor.quit()
        proof.PROJECT_NAME, proof.AT = name, at
        assert hashlib.sha256(original.read_bytes()).hexdigest() == digest, "original fixture changed"
