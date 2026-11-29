"""Pro-effect Inspector controls: key, mask and audio effects. Invisible capture-only steps."""

import json
import subprocess
from array import array

import bf22_stabilize_ui as bf22
import r5_gui_steps as r5
from r16_playback_steps import RASTER, delta, sample
from ui_steps import CapturedWindow


KEY = "fx-key-edit"
MASK = "fx-mask-edit"
AUDIO = "fx-audio-edit"
STILL = "trim=end_frame=1,loop=-1:1:0,setpts=N/30/TB"
GREEN_SCREEN = (f"color=c=0x00b140:s=640x360:r=30[bg];testsrc2=s=320x180:r=30,{STILL}[fg];"
                "[bg][fg]overlay=160:90:shortest=1")
PATTERN = f"testsrc2=s=640x360:r=30,{STILL}"
SRGB = "/System/Library/ColorSync/Profiles/sRGB Profile.icc"


def fixture(proof, step, picture, audio=False):
    proof.PROJECT_NAME = f"{step}.plastic"
    proof.AT = 0.5
    bundle = proof.OUT / proof.PROJECT_NAME
    source = proof.OUT / f"{step}.mp4"
    args = ["ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i", picture]
    if audio:
        args += ["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-c:a", "aac", "-ac", "2"]
    proof.run(*args, "-t", "2", "-c:v", "libx264", "-crf", "10", "-pix_fmt", "yuv420p", source, timeout=60)
    bf22.cli(proof, "new", source, "-o", bundle)
    return bundle


def state(proof):
    return proof.app()["fx"]


def saved(proof, key):
    item = next(i for t in proof.project()["tracks"] for i in t["items"] if i["id"] == "clip")
    return (item.get(key) or {}).get("fx", {})


def close(got, want):
    """Equal, allowing for f32 values read back as f64."""
    if isinstance(want, float) or isinstance(got, float):
        numbers = all(isinstance(v, (int, float)) and not isinstance(v, bool) for v in (got, want))
        return numbers and abs(got - want) < 1e-6
    if isinstance(want, dict):
        return isinstance(got, dict) and got.keys() == want.keys() and all(close(got[k], want[k]) for k in want)
    if isinstance(want, list):
        return isinstance(got, list) and len(got) == len(want) and all(map(close, got, want))
    return got == want


def select(ui):
    ui.proof.command("select", item="clip")
    ui.wait(lambda: ui.app()["selection"] == "clip" and state(ui.proof)["item"] == "clip")


def drive(ui, read, steps):
    """Runs each (control, expected) step and returns the expected state after every step."""
    history = [read()]
    for name, want in steps:
        if name.startswith("prompt:"):
            r5.action(ui, "submit_prompt", text=name.removeprefix("prompt:"))
        else:
            bf22.control(ui, name)
        ui.wait(lambda: close(read(), want))
        history.append(want)
    return history


def undo_redo(ui, read, history, stored):
    """One undo per step back to the start, one redo per step forward, saving at both ends."""
    bf22.save(ui)
    assert close(stored(), history[-1]), stored()
    for want in reversed(history[:-1]):
        r5.action(ui, "undo")
        ui.wait(lambda: close(read(), want))
    bf22.save(ui)
    assert close(stored(), history[0]), stored()
    for want in history[1:]:
        r5.action(ui, "redo")
        ui.wait(lambda: close(read(), want))
    bf22.save(ui)
    assert close(stored(), history[-1]), stored()


def viewer(ui, name):
    """A window capture in sRGB, the space renders use. Captures are tagged Display P3."""
    shown = ui.wait(lambda: s if (s := ui.app())["shown_frame"] == s["frame"] else None)
    r5.capture(ui, name)
    srgb = ui.proof.OUT / f"{name}-srgb.png"
    ui.proof.run("sips", "-m", SRGB, ui.proof.OUT / f"{name}.png", "--out", srgb, timeout=30)
    geometry = ui.geometry()
    return CapturedWindow(srgb, geometry["viewport"]), geometry["picture"], shown["frame"]


def matches_render(ui, name):
    """The viewer's picture against a fresh render of the saved project at the same frame."""
    proof = ui.proof
    shot, picture, frame = viewer(ui, name)
    fps = proof.project()["canvas"]["fps"]
    rows = json.loads(proof.run(
        proof.BIN / "plastic", "look", proof.OUT / proof.PROJECT_NAME, "--fresh", "--at", str((frame + 0.5) / fps),
        "--width", RASTER[0], "--out", proof.OUT / f"{name}-render",
        env=proof.code_cache_env(proof.OUT / "code-cache" / "reference"), timeout=150,
    ))["frames"]
    assert len(rows) == 1 and not rows[0]["warnings"], rows
    reference = CapturedWindow(rows[0]["frame"], RASTER)
    pixels = sample(shot, picture)
    error = sum(delta(a, b) for a, b in zip(pixels, sample(reference, (0, 0, *RASTER)))) / len(pixels)
    assert error < 16, (name, error)
    return shot, picture, round(error, 2)


def at(shot, picture, fx, fy):
    x, y, w, h = picture
    return shot.rgb(x + w * fx, y + h * fy)


def frame_section(ui, top):
    """Scrolls the Inspector so the section whose first control is `top` starts under the tab bar.
    Only painted controls report a point, so this samples the scroll positions where `top` is on
    screen. Points are bottom-up and move linearly with the scroll fraction."""
    def scroll(fraction):
        r5.action(ui, "scroll_inspector", fraction=fraction)
        ui.ed.settle()

    seen = []
    for step in range(21):
        scroll(step / 20)
        if point := ui.targets().get(top):
            seen.append((step / 20, point[1]))
    assert seen, f"{top} never appeared in the Inspector"
    (f0, y0), (f1, y1) = seen[0], seen[-1]
    want = ui.targets()["clip_properties"][1] - 65
    scroll(min(1, max(0, f0 + (want - y0) * (f1 - f0) / (y1 - y0))) if y1 != y0 else f0)


def key(proof):
    bundle = fixture(proof, KEY, GREEN_SCREEN)
    ed, ui = bf22.editor(proof)
    read = lambda: state(proof)["look"]
    try:
        select(ui)
        assert read() == {}, read()
        r5.seek(ui, 0.5)
        before, picture, _ = viewer(ui, "fx-key-before")
        assert at(before, picture, 0.05, 0.05)[1] > 120, at(before, picture, 0.05, 0.05)
        chroma = {"type": "chroma", "color": "#00B140", "tolerance": 0.25, "softness": 0.08, "spill": 0.6}

        def keyer(**change):
            chroma.update(change)
            return {"keyer": dict(chroma)}

        history = drive(ui, read, [
            ("fx_key_chroma", keyer()),
            ("fx_key_tolerance_increase", keyer(tolerance=0.26)),
            ("fx_key_tolerance_increase", keyer(tolerance=0.27)),
            ("fx_key_spill_decrease", keyer(spill=0.55)),
            ("fx_key_softness_increase", keyer(softness=0.09)),
        ])
        bf22.control(ui, "fx_key_color")
        ui.wait(lambda: ui.app()["prompt"] == "Key colour")
        history += drive(ui, read, [("prompt:#00B141", keyer(color="#00B141"))])[1:]
        undo_redo(ui, read, history, lambda: saved(proof, "look"))
        tsx = bf22.cli(proof, "source", "print", bundle, "--tsx")
        assert "keyer=" in tsx and "#00B141" in tsx, tsx
        shot, picture, error = matches_render(ui, "fx-key-viewer")
        corner, centre = at(shot, picture, 0.05, 0.05), at(shot, picture, 0.5, 0.5)
        assert max(corner) < 60 and max(centre) > 60, (corner, centre)
        frame_section(ui, "fx_key_off")
        r5.capture(ui, KEY)
        return {"saved": history[-1], "undo_redo_steps": len(history) - 1, "viewer_vs_render": error,
                "keyed_corner": corner, "os_input": False}
    finally:
        ed.quit()


def mask(proof):
    fixture(proof, MASK, PATTERN)
    ed, ui = bf22.editor(proof)
    read = lambda: state(proof)["look"]
    try:
        select(ui)
        r5.seek(ui, 0.5)
        before, picture, _ = viewer(ui, "fx-mask-before")
        ellipse = {"shape": {"type": "ellipse", "x": 0.5, "y": 0.5, "w": 0.5, "h": 0.5},
                   "feather": 20.0, "expand": 0.0, "invert": False}
        rect = {**ellipse, "feather": 22.0, "shape": {"type": "rect", "x": 0.5, "y": 0.5, "w": 0.51, "h": 0.5, "roundness": 0.0}}
        history = drive(ui, read, [
            ("fx_mask_ellipse", {"mask": ellipse}),
            ("fx_mask_feather_increase", {"mask": {**ellipse, "feather": 22.0}}),
            ("fx_mask_w_increase", {"mask": {**ellipse, "feather": 22.0, "shape": {**ellipse["shape"], "w": 0.51}}}),
            ("fx_mask_rect", {"mask": rect}),
            ("fx_mask_roundness_increase", {"mask": {**rect, "shape": {**rect["shape"], "roundness": 0.05}}}),
            ("fx_mask_invert", {"mask": {**rect, "shape": {**rect["shape"], "roundness": 0.05}, "invert": True}}),
        ])
        undo_redo(ui, read, history, lambda: saved(proof, "look"))
        shot, picture, error = matches_render(ui, "fx-mask-viewer")
        centre = at(shot, picture, 0.5, 0.5)
        corner_before, corner = at(before, picture, 0.05, 0.05), at(shot, picture, 0.05, 0.05)
        assert max(centre) < 40, ("the inverted mask hides the centre", centre)
        assert delta(corner, corner_before) < 24, ("the inverted mask keeps the corner", corner, corner_before)
        frame_section(ui, "fx_mask_off")
        r5.capture(ui, MASK)
        return {"saved": history[-1], "undo_redo_steps": len(history) - 1, "viewer_vs_render": error,
                "hidden_centre": centre, "os_input": False}
    finally:
        ed.quit()


def channel_rms(path):
    raw = subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-i", str(path), "-vn", "-ac", "2",
                          "-c:a", "pcm_f32le", "-f", "f32le", "-"], check=True, capture_output=True).stdout
    samples = array("f", raw)
    left, right = samples[0::2], samples[1::2]
    assert len(left) > 4800, len(left)
    return [(sum(v * v for v in side) / len(side)) ** 0.5 for side in (left, right)]


def audio(proof):
    bundle = fixture(proof, AUDIO, PATTERN, audio=True)
    ed, ui = bf22.editor(proof)
    read = lambda: state(proof)["sound"]
    try:
        select(ui)
        assert read() == {}, read()
        high_pass = {"kind": "highPass", "freq": 80.0, "gainDb": 0.0, "q": 0.7071067811865476}
        shelf = {"kind": "highShelf", "freq": 1000.0, "gainDb": 0.0, "q": 1.0}
        fx = {"pan": -0.3}
        steps = [("fx_pan_decrease", {"pan": round(-0.05 * n, 2)}) for n in range(1, 7)]
        for name, change in [
            ("fx_eq", {"eq": [high_pass]}),
            ("fx_eq_add", {"eq": [high_pass, {**shelf, "kind": "peak"}]}),
            ("fx_eq_0_freq_increase", {"eq": [{**high_pass, "freq": 81.0}, {**shelf, "kind": "peak"}]}),
            ("fx_eq_1_kind", {"eq": [{**high_pass, "freq": 81.0}, shelf]}),
            ("fx_eq_1_gain_increase", {"eq": [{**high_pass, "freq": 81.0}, {**shelf, "gainDb": 0.5}]}),
            ("fx_de_esser", {"deEsser": {"amount": 0.5, "freq": 6500.0}}),
            ("fx_duck", {"duck": {"amountDb": -12.0, "thresholdDb": -35.0, "attack": 0.15, "release": 0.4}}),
            ("fx_duck_amount_decrease", {"duck": {"amountDb": -13.0, "thresholdDb": -35.0, "attack": 0.15, "release": 0.4}}),
        ]:
            fx.update(change)
            steps.append((name, dict(fx)))
        history = drive(ui, read, steps)
        undo_redo(ui, read, history, lambda: saved(proof, "audio"))
        tsx = bf22.cli(proof, "source", "print", bundle, "--tsx")
        assert "pan={-0.3}" in tsx and "deEsser=" in tsx and "duck=" in tsx, tsx
        assert "fx_badge:clip" in ui.targets(), "the timeline shows the FX badge"
        rendered = proof.OUT / "fx-audio-render.mp4"
        proof.run(proof.BIN / "plastic", "render", bundle, "--from", "0.25", "--to", "1.25", "--size", "320x180",
                  "--out", rendered, env=proof.code_cache_env(proof.OUT / "code-cache" / "render"), timeout=150)
        left, right = channel_rms(rendered)
        assert 0.65 < right / left < 0.75, ("pan -0.3 plays the right channel at 70%", left, right)
        r5.seek(ui, 0.5)
        _, _, error = matches_render(ui, "fx-audio-viewer")
        frame_section(ui, "fx_pan_value")
        r5.capture(ui, AUDIO)
        return {"saved": history[-1], "undo_redo_steps": len(history) - 1, "right_over_left": round(right / left, 3),
                "viewer_vs_render": error, "os_input": False}
    finally:
        ed.quit()


STEPS = {KEY: key, MASK: mask, AUDIO: audio}
