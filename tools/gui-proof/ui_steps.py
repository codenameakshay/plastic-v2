"""Isolated editor checks. Fixture edits use the CLI; measured actions use the socket."""

import hashlib
import json
import math
import subprocess
import traceback
from array import array
from functools import partial

import app_steps
import bf18_export_steps
import caption_layer_steps
import caption_steps
import critical_gui_steps
import inspector_steps
import relink_steps
import r16_curves_steps
import r16_export_steps
import source_steps


TICKS = 705600000
CASES = {}


def case(name):
    def register(check):
        if name in CASES:
            raise ValueError(f"duplicate editor proof step: {name}")
        CASES[name] = check
        return check
    return register


class UI:
    def __init__(self, proof, editor):
        self.proof, self.ed = proof, editor
        self.app, self.project = proof.app, proof.project
        self.item, self.wait = proof.item_by_id, proof.wait_for
        self.click, self.key = editor.click_target, editor.key

    def geometry(self):
        return self.app()["geometry"]

    def targets(self):
        return self.geometry()["targets"]

    def video(self):
        return self.project()["tracks"][self.proof.video_row()]

    def managed_fixture(self, media):
        project = (self.proof.OUT / self.proof.PROJECT_NAME).resolve()
        path = (project / self.project()["media"][media]["path"]).resolve(strict=True)
        assert path.is_relative_to(project / "media"), f"not a managed proof fixture: {path}"
        return path

    def select_video(self, at=6):
        item = self.video()["items"][0]
        self.ed.select_clip(at, self.proof.video_row(), item["id"])
        return item["id"]

    def select_library_media(self, expected):
        assert self.app()["browser_selection"] != expected
        self.click("library_first")
        return self.wait(lambda: selected if (selected := self.app()["browser_selection"]) == expected else None)

    def seek(self, at):
        before = self.app()["playhead"]
        for _ in range(2):
            geometry = self.geometry()
            timeline = geometry["timeline"]
            x, y = self.ed.x(at), timeline["ruler_y"]
            assert timeline["label_width"] <= x < geometry["viewport"][0], (at, x, timeline)
            self.ed.drive("click", x, y)
            try:
                self.wait(lambda: abs(self.app()["playhead"] - at) < 0.05, seconds=3)
                return
            except AssertionError:
                observed = self.app()["playhead"]
                assert observed == before, f"seek to {at}s moved to {observed}s instead"
        raise AssertionError(f"ruler click did not seek from {before}s to {at}s at ({x}, {y})")

    def seed(self, *ops):
        path = self.proof.OUT / "seed-ops.json"
        path.write_text(json.dumps(ops))
        project = self.proof.OUT / self.proof.PROJECT_NAME
        self.proof.run(self.proof.BIN / "plastic", "edit", project, "--ops", path)
        revision = hashlib.sha256((project / "project.json").read_bytes()).hexdigest()[:12]
        self.wait(lambda: self.app()["revision"] == revision)

    def scroll_to(self, target, anchor, delta=60, attempts=30):
        for _ in range(attempts):
            targets = self.targets()
            if target in targets:
                return
            x, y = targets[anchor] if isinstance(anchor, str) else anchor
            renders = self.app()["renders"]
            self.ed.drive("scroll", x, y, delta)
            self.wait(lambda: self.app()["renders"] > renders)
        raise AssertionError(f"{target} did not scroll into view")

    def inspector_scroll(self, target, delta=60):
        width, height = self.geometry()["viewport"]
        timeline = self.geometry()["timeline"]["height"]
        self.scroll_to(target, (width - 120, (height + timeline) / 2), delta=delta)

    def capture(self, name, *, pid=None):
        self.ed.settle()
        path = self.proof.OUT / f"{self.proof.PROJECT_NAME}-{name}.png"
        if pid is None:
            self.ed.drive("shot", path)
        else:
            with self.proof.stable_desktop(self.proof.DRIVE, name, pid):
                self.proof.run(self.proof.DRIVE, "shot", pid, path, timeout=5)
        return CapturedWindow(path, self.geometry()["viewport"])

    def render(self, name, start, duration=0.084, *, size=(320, 180)):
        project = self.proof.OUT / self.proof.PROJECT_NAME
        path = self.proof.OUT / f"{self.proof.PROJECT_NAME}-{name}.mp4"
        self.proof.run(self.proof.BIN / "plastic", "render", project, "--from", start,
                       "--to", start + duration, "--size", f"{size[0]}x{size[1]}", "--no-mattes", "--out", path,
                       env=self.proof.code_cache_env(self.proof.OUT / "code-cache" / "render"))
        return path

    def frame(self, name, at, *, size=(320, 180)):
        return CapturedWindow(self.render(name, at, size=size), size)

    def source_tsx(self):
        project = self.proof.OUT / self.proof.PROJECT_NAME
        return self.proof.run(self.proof.BIN / "plastic", "source", "print", project, "--tsx")

    def apply_tsx(self, source):
        project = self.proof.OUT / self.proof.PROJECT_NAME
        path = self.proof.OUT / "seed.tsx"
        revisions = [line.removeprefix("// plastic:rev ").strip() for line in source.splitlines()
                     if line.startswith("// plastic:rev ")]
        assert len(revisions) == 1 and len(revisions[0]) == 12, "missing source revision"
        path.write_text(source)
        self.proof.run(self.proof.BIN / "plastic", "source", "check", project, path)
        self.proof.run(self.proof.BIN / "plastic", "source", "apply", project, path, "--expect-rev", revisions[0])
        revision = hashlib.sha256((project / "project.json").read_bytes()).hexdigest()[:12]
        self.wait(lambda: self.app()["revision"] == revision)

    def check_history(self, before, after, *, observe=None):
        assert before != after, "The history check needs an edit"
        self.key("z", "cmd")
        self.ed.save()
        assert self.project() == before, "Undo did not restore the original project"
        if observe:
            observe("undo")
        self.key("z", "cmd", "shift")
        self.ed.save()
        assert self.project() == after, "Redo did not restore the edited project"
        if observe:
            observe("redo")

    def prepare_navigation_history(self):
        before = self.project()
        self.inspector_scroll("clip_visibility")
        self.click("clip_visibility")
        self.ed.save()
        hidden = self.project()
        assert hidden != before
        self.key("z", "cmd")
        self.ed.save()
        assert self.project() == before
        return hidden

    def check_navigation_history(self, before, hidden):
        self.key("z", "cmd", "shift")
        self.ed.save()
        assert self.project() == hidden, "Navigation erased the pending redo"
        self.key("z", "cmd")
        self.ed.save()
        assert self.project() == before, "Navigation added a history entry"

    def viewer_samples(self, name, grid=20):
        self.wait(lambda: (s := self.app())["shown_frame"] == s["frame"])
        picture = self.capture(name)
        x, y, w, h = self.geometry()["picture"]
        return [picture.rgb(x + w * i / grid, y + h * j / grid)
                for i in range(1, grid) for j in range(1, grid)]


class CapturedWindow:
    def __init__(self, path, viewport):
        ppm = subprocess.run(
            ["ffmpeg", "-nostdin", "-v", "error", "-threads", "1", "-i", str(path),
             "-frames:v", "1", "-threads", "1", "-c:v", "ppm", "-f", "image2pipe", "-"],
            check=True, capture_output=True,
        ).stdout
        magic, size, depth, self.pixels = ppm.split(b"\n", 3)
        self.width, self.height = map(int, size.split())
        assert magic == b"P6" and depth == b"255" and len(self.pixels) == 3 * self.width * self.height
        self.sx, self.sy = self.width / viewport[0], self.height / viewport[1]

    def rgb(self, x, y):
        column = int(x * self.sx)
        row = self.height - 1 - int(y * self.sy)
        assert 0 <= column < self.width and 0 <= row < self.height, (x, y)
        offset = 3 * (row * self.width + column)
        return tuple(self.pixels[offset:offset+3])

    def focus_ring_samples(self, center, width, height):
        """Count focus-blue pixels around a control's expected border."""
        cx, cy = center
        half_w, half_h = width / 2, height / 2
        points = []
        for offset in (0, 1, 2):
            for x in range(math.ceil(-half_w), math.floor(half_w) + 1, 2):
                points.extend(((cx + x, cy + half_h + offset), (cx + x, cy - half_h - offset)))
            for y in range(math.ceil(-half_h), math.floor(half_h) + 1, 2):
                points.extend(((cx + half_w + offset, cy + y), (cx - half_w - offset, cy + y)))
        return sum(blue_focus(self.rgb(x, y)) for x, y in points)


def blue_focus(rgb):
    red, green, blue = rgb
    return blue > 190 and green > 130 and blue > red + 60 and green > red + 20


def changed_pixels(before, after, x_range=range(0, 320, 2), y_range=range(0, 180, 2), threshold=18):
    return sum(max(abs(a - b) for a, b in zip(before.rgb(x, y), after.rgb(x, y))) > threshold
               for x in x_range for y in y_range)


def audio_rms(path):
    audio = subprocess.run(
        ["ffmpeg", "-nostdin", "-v", "error", "-i", str(path), "-vn", "-ac", "1",
         "-c:a", "pcm_f32le", "-f", "f32le", "-"],
        check=True, capture_output=True,
    ).stdout
    samples = array("f", audio)
    assert samples, f"No audio decoded from {path}"
    return math.sqrt(sum(sample * sample for sample in samples) / len(samples))


def run_isolated(proof, only):
    names = [only] if only else list(CASES)
    first = len(proof.steps)
    original_name = proof.PROJECT_NAME
    try:
        run_cases(proof, names, only)
    finally:
        proof.PROJECT_NAME = original_name
    results = proof.steps[first:]
    return 0 if [s["step"] for s in results] == names and all(s["ok"] for s in results) else 1


def run_cases(proof, names, only):
    for name in names:
        # Each case starts with one unedited clip and independent app state.
        proof.PROJECT_NAME = "p.plastic" if only else f"{name}.plastic"
        dark = name in ("viewer-dark-outline", "inspector-title-background")
        tone = name in ("inspector-video-fades", "export-status-warning-log")
        reverse = name == "inspector-reverse-playback"
        app_control = name in app_steps.NAMES
        noisy = name == "export-quality-bitrate"
        solid = name in ("transition-direction-and-easing", "inspector-corner-radius")
        media = proof.OUT / ("ui-fixture-app.mp4" if app_control else
                             "ui-fixture-bf18.mp4" if name in bf18_export_steps.NAMES else
                             "ui-fixture-noisy.mp4" if noisy else
                             "ui-fixture-dark.mp4" if dark else
                             "ui-fixture-tone.mp4" if tone else
                             "ui-fixture-solid.mp4" if solid else
                             "ui-fixture-reverse.mp4" if reverse else "ui-fixture.mp4")
        if not media.exists():
            pattern = "color=black:s=320x180:r=24:d=10" if dark else "testsrc2=size=320x180:rate=24:duration=10"
            if reverse:
                pattern = "color=red:s=320x180:r=24:d=10,drawbox=color=blue:t=fill:enable='gte(t,5)'"
            if solid:
                pattern = "color=lime:s=320x180:r=24:d=10"
            if app_control:
                pattern = app_steps.COLOR_FIXTURE
            if name in bf18_export_steps.NAMES:
                pattern = app_steps.COLOR_FIXTURE.replace("r=24", "r=30")
            if noisy:
                pattern = "color=gray:s=320x180:r=24:d=1,noise=alls=100:allf=t+u:all_seed=31"
            audio = [] if app_control or name.startswith("bf18-") else [
                "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=8"
                if tone else "anullsrc=r=48000:cl=stereo", "-t", "1" if noisy else "8" if name in bf18_export_steps.NAMES else "10", "-c:a", "aac",
            ]
            proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                      pattern, *audio, "-c:v", "libx264",
                      "-threads", "2", "-pix_fmt", "yuv420p", media)
        proof.run(proof.BIN / "plastic", "new", media, "-o", proof.OUT / proof.PROJECT_NAME)
        ui = UI(proof, proof.Editor())
        if name == critical_gui_steps.PROJECT_CREATE_OPEN:
            evidence = {"ed": None, "screenshot": proof.OUT / critical_gui_steps.PROJECT_CREATE_SCREENSHOT}
        else:
            evidence = None
        try:
            try:
                result = True, CASES[name](ui)
            except (AssertionError, KeyError, OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
                caller = next((f for f in reversed(traceback.extract_tb(error.__traceback__))
                               if f.filename in (__file__, app_steps.__file__, caption_steps.__file__,
                                                 caption_layer_steps.__file__, inspector_steps.__file__,
                                                 relink_steps.__file__, source_steps.__file__,
                                                 critical_gui_steps.__file__, r16_curves_steps.__file__,
                                                 r16_export_steps.__file__, bf18_export_steps.__file__)), None)
                location = f" at {caller.name}:{caller.lineno}" if caller else ""
                result = False, f"{type(error).__name__}{location}: {error}"
            if evidence is None:
                evidence = {"ed": ui.ed if ui.ed.proc.poll() is None else None}
            proof.step(name, check=lambda: result, suite="isolated", **evidence)
        finally:
            if ui.ed.proc.poll() is None:
                ui.ed.quit()


# The reference editor's read-only shader-preset docs supply the reference values.
# Each case installs a preset through the catalog and increases a preset control.
# The expected values are independent of the editor.
PRESETS = {
    "duotone": ("12fc648cdb11176c", "balance", 0.5, 0.51),
    "tritone": ("b875bb4c8622b557", "midpoint", 0.5, 0.51),
    "gradient-map": ("734f78aa1962b6db", "blackPoint", 0, 0.01),
    "posterize": ("88dc8ca9154b7974", "levels", 5, 6),
    "solarize": ("6126abbd01e7ff0a", "threshold", 0.5, 0.51),
    "halftone": ("e381a12df2e239db", "angle", 45, 46),
    "dither": ("8754f040273027aa", "pixelSize", 4, 5),
    "engraving": ("5b5196c827ffbd84", "angle", 8, 9),
    "watercolor": ("c812c72a0f1a66b8", "bleed", 1, 1.01),
    "pixelate": ("eadabf48dfec2459", "cells", 50, 51),
    "chromatic-aberration": ("a90daac5e60d399d", "angle", 0, 1),
    "glitch": ("ad2cd417beff4f25", "blockDensity", 10, 11),
    "vhs": ("5c9fe30f9749ce63", "scanlineNoise", 0.6, 0.61),
    "crt-screen": ("e388c3a432c9cd37", "scanlineFrequency", 200, 210),
    "light-leak": ("cf59648887f033c7", "intensity", 0.15, 0.16),
    "lens-flare": ("5dcace528156250a", "ghosts", 0.4, 0.41),
    "zoom-blur": ("3bd741a9c600da6e", "intensity", 30, 31),
    "tilt-shift": ("f8b20287414f4049", "angle", 0, 1),
    "bulge": ("a1eb45fbaf8c4298", "falloff", 0.5, 0.51),
    "spherize": ("0acc80b6ebca6a8c", "depth", 1, 1.05),
    "lens-distortion": ("f008a3ca3cd100e6", "angle", 0, 1),
    "twirl": ("db6ab2315ced9e5a", "intensity", 0.5, 0.6),
    "wave-distortion": ("6ff9d3c0dbe9762b", "angle", 0, 1),
    "kaleidoscope": ("37ca530e9a9c358f", "angle", 0, 1),
    "mirror": ("5bce7a2b9ea43c0b", "angle", 0, 1),
    "polar-coordinates": ("ccf7a0d0fc483956", "radius", 1, 1.01),
    "fluted-glass": ("053e1bbcc8310f18", "aberration", 0.2, 0.21),
    "glass-tiles": ("705a008fd13946be", "intensity", 2, 2.1),
    "aurora": ("f25a83a507ef2c68", "height", 1.2, 1.21),
    "mesh-gradient": ("bf23c5309468110c", "smoothness", 2, 2.01),
    "flowing-gradient": ("7891aebe5cab537c", "distortion", 0.5, 0.51),
    "plasma": ("a31fd1a6c982dc89", "balance", 0.5, 0.51),
    "swirl": ("899c4a660ead8ff4", "blend", 0.45, 0.46),
    "marble": ("6d344a764551447f", "scale", 0.8, 0.9),
    "godrays": ("f9da3e5c1b500db0", "density", 0.3, 0.31),
    "sunburst": ("cf6a85321ee9804b", "feather", 0.5, 0.51),
    "spiral": ("14ed7322d291a102", "scale", 3, 3.1),
    "conic-gradient": ("aa52171b1a9dfcb0", "repeat", 1, 2),
    "voronoi": ("425e481faa9896db", "edgeIntensity", 0.5, 0.51),
    "stripes": ("0573c7dba2a94f99", "angle", 45, 46),
    "studio-background": ("dfc744c61a29a20a", "intensity", 0.4, 0.41),
}


def shader_preset(preset, source_hash, parameter, default, adjusted, ui):
    shader = {"id": "ui-shader", "name": "Proof shader", "start": 0, "end": 10 * TICKS,
              "type": "shader", "source": "void main(){fragColor=texture(u_input,v_uv);}",
              "params": {}}
    ui.seed({"op": "add_track", "id": "ui-effects", "name": "Effects", "kind": "video", "index": 1},
            {"op": "insert", "track": "ui-effects", "item": shader})
    row = next(n for n, track in enumerate(ui.project()["tracks"]) if track["id"] == "ui-effects")
    ui.ed.select_clip(6, row, shader["id"])
    ui.click("graphics_editor")
    ui.click("shader_presets")
    ui.wait(lambda: "shader_preset_viewport" in ui.targets())
    target = f"shader_preset_{preset}"
    ui.scroll_to(target, "shader_preset_viewport")
    ui.click(target)
    ui.wait(lambda: ui.app()["dirty"], seconds=35)
    ui.ed.save()
    applied = ui.item(shader["id"])
    initial = applied["params"][parameter]
    assert len(initial) == 1 and math.isclose(initial[0], default, abs_tol=1e-6), applied["params"]
    source, controls = applied["source"].split("\n// @plastic-shader-controls ", 1)
    assert hashlib.sha256(source.strip().encode()).hexdigest()[:16] == source_hash, preset
    assert parameter in json.loads(controls), parameter
    assert "shader_preset_viewport" not in ui.targets()
    index = 3 + sum(len(values) for key, values in applied["params"].items() if key < parameter)
    increase = f"shader_param_{index}_1"
    ui.inspector_scroll(increase)
    ui.click(increase)
    ui.wait(lambda: ui.app()["dirty"], seconds=35)
    ui.ed.save()
    result = ui.item(shader["id"])
    expected = dict(applied["params"], **{parameter: [adjusted]})
    assert set(result["params"]) == set(expected), result["params"]
    for key, values in result["params"].items():
        assert len(values) == len(expected[key]) and all(
            math.isclose(actual, wanted, abs_tol=1e-6)
            for actual, wanted in zip(values, expected[key])
        ), (key, values, expected[key])
    assert result["source"] == applied["source"] and result["end"] == 10 * TICKS
    return {"preset": preset, "parameter": parameter, "before": initial, "after": result["params"][parameter]}


for preset_id, values in PRESETS.items():
    case(f"preset-{preset_id}")(partial(shader_preset, preset_id, *values))


@case("timeline-frame-step")
def frame_step(ui):
    before = ui.app()["frame"]
    ui.key(".")
    forward = ui.app()["frame"]
    ui.key(",")
    after = ui.app()["frame"]
    assert (forward, after) == (before + 1, before), (before, forward, after)
    return {"frames": [before, forward, after]}


@case("timeline-endpoints")
def endpoints(ui):
    last = ui.video()["items"][0]["end"] * ui.project()["canvas"]["fps"] // TICKS - 1
    ui.key("home")
    start = ui.app()["frame"]
    ui.key("end")
    end = ui.app()["frame"]
    assert (start, end) == (0, last), (start, end, last)
    return {"start": start, "last_frame": end}


@case("timeline-select-all")
def select_all(ui):
    ui.key("t")
    ui.ed.save()
    expected = {i["id"] for track in ui.project()["tracks"] for i in track["items"]}
    assert len(expected) == 2 and len(ui.app()["selections"]) == 1
    ui.key("a", "cmd")
    actual = set(ui.app()["selections"])
    assert actual == expected, (actual, expected)
    return {"selected": sorted(actual)}


@case("timeline-toggle")
def timeline_toggle(ui):
    state = lambda: ui.geometry()["timeline"]
    opened = state()
    assert opened["visible"] and opened["height"] > 0
    ui.click("toggle_timeline")
    ui.wait(lambda: not state()["visible"] and "timeline_resize" not in ui.targets()
            and "timeline_overview" in ui.targets())
    ui.click("toggle_timeline")
    ui.wait(lambda: state()["visible"] and "timeline_resize" in ui.targets())
    assert state()["height"] == opened["height"]
    return {"restored_height": state()["height"]}


@case("timeline-playback-controls")
def playback(ui):
    before = ui.app()["frame"]
    ui.click("timeline_play")
    playing = ui.wait(lambda: (state := ui.app())["playing"] and state["frame"] > before and state)
    ui.key("space")
    paused = ui.wait(lambda: not (state := ui.app())["playing"] and state)
    ui.key("space")
    ui.wait(lambda: ui.app()["playing"] and ui.app()["frame"] > paused["frame"])
    # Playback redraws continuously. Click the current transport position
    # without waiting for the window to become quiet.
    ui.ed.drive("click", *ui.targets()["timeline_play"], prime=False)
    final = ui.wait(lambda: not (state := ui.app())["playing"] and state)
    assert before < playing["frame"] <= paused["frame"] < final["frame"]
    return {"before": before, "first_pause": paused["frame"], "second_pause": final["frame"]}


@case("timeline-trim-both-edges")
def trim_edges(ui):
    id = ui.select_video()
    ui.seek(3)
    ui.click("trim_start")
    ui.ed.save()
    first = ui.item(id)
    assert (first["start"], first["end"]) == (3 * TICKS, 10 * TICKS), first
    ui.seek(7)
    ui.click("trim_end")
    ui.ed.save()
    final = ui.item(id)
    assert (final["start"], final["end"]) == (3 * TICKS, 7 * TICKS), final
    return {"start": final["start"] / TICKS, "end": final["end"] / TICKS}


@case("multi-select-ripple-delete")
def ripple_selected(ui):
    def title(id, start, end):
        return {"type": "text", "id": id, "name": id, "text": id,
                "start": start * TICKS, "end": end * TICKS, "style": {},
                "look": {"transform": {"x": 0, "y": 0, "scale": 1, "rotation": 0}}}

    ui.seed({"op": "add_track", "id": "ripple-titles", "name": "Titles", "kind": "video", "index": 0},
            *({"op": "insert", "track": "ripple-titles", "item": title(*values)}
              for values in (("first", 2, 3), ("second", 4, 5), ("survivor", 8, 9))))
    row = next(n for n, track in enumerate(ui.project()["tracks"]) if track["id"] == "ripple-titles")
    ui.ed.select_clip(2.5, row, "first")
    ui.ed.select_clip(4.5, row, "second", extend=True)
    ui.key("delete", "shift")
    ui.ed.save()
    titles = ui.project()["tracks"][row]["items"]
    assert [(i["id"], i["start"], i["end"]) for i in titles] == [("survivor", 6 * TICKS, 7 * TICKS)], titles
    video = [(i["start"] / TICKS, i["end"] / TICKS) for i in ui.video()["items"]]
    assert video == [(0, 2), (2, 3), (3, 8)], video
    return {"surviving_title": [6, 7], "video_ranges": video}


@case("timeline-snap-drag")
def snap_drag(ui):
    ui.seek(4)
    ui.key("t")
    ui.ed.save()
    row, title = next((n, i) for n, track in enumerate(ui.project()["tracks"])
                      for i in track["items"] if i["type"] == "text")
    ui.seek(3)
    y = ui.ed.row_y(row)
    offset = 5 / ui.geometry()["timeline"]["zoom"]
    states = []
    for enabled in (True, False):
        ui.ed.drive("drag", ui.ed.x(4.5), y, ui.ed.x(3.5 + offset), y)
        ui.ed.save()
        states.append(ui.item(title["id"])["start"] / TICKS)
        if enabled:
            ui.key("z", "cmd")
            ui.ed.save()
            assert ui.item(title["id"])["start"] == 4 * TICKS
            ui.click("timeline_snap")
    frame = 1 / ui.project()["canvas"]["fps"]
    assert states[0] == 3 and states[1] > 3 and abs(states[1] - (3 + offset)) <= frame, states
    return {"snapping_on": states[0], "snapping_off": states[1]}


@case("timeline-zoom-controls")
def timeline_zoom(ui):
    def zoom():
        return ui.geometry()["timeline"]["zoom"]

    def at_zoom(expected):
        value = zoom()
        return value if math.isclose(value, expected, rel_tol=1e-5) else None

    initial = zoom()
    ui.key("=")
    zoomed = ui.wait(lambda: at_zoom(initial * 1.5))
    ui.key("-")
    ui.wait(lambda: at_zoom(initial))
    ui.click("timeline_zoom")
    slider = ui.wait(lambda: value if not math.isclose(value := zoom(), initial) else None)
    ui.click("timeline_fit")
    geometry = ui.wait(lambda: g if (g := ui.geometry())["timeline"]["fit"] else None)
    fitted = geometry["timeline"]
    assert fitted["scroll"] == 0, fitted
    duration = ui.video()["items"][0]["end"] / TICKS
    end = fitted["label_width"] + duration * fitted["zoom"]
    assert 0 < geometry["viewport"][0] - end < 25, (end, geometry["viewport"])
    ui.click("timeline_fit")
    ui.wait(lambda: not (t := ui.geometry()["timeline"])["fit"]
            and math.isclose(t["zoom"], slider, rel_tol=1e-5))
    return {"initial": initial, "zoomed": zoomed, "slider": slider, "fit": fitted["zoom"]}


@case("track-lock-cycle")
def lock_cycle(ui):
    row = ui.proof.video_row()
    id = ui.select_video()
    ui.ed.track_control(row, "lock")
    ui.ed.save()
    assert ui.video()["locked"] is True
    ui.key("delete")
    assert "locked" in ui.app()["status"].lower() and not ui.app()["dirty"]
    assert ui.item(id)["id"] == id
    ui.ed.track_control(row, "lock")
    ui.ed.save()
    assert not ui.video().get("locked", False)
    ui.key("delete")
    ui.ed.save()
    assert ui.video()["items"] == []
    return {"locked_delete_refused": id, "unlocked_remaining": 0}


@case("track-visibility-cycle")
def visibility_cycle(ui):
    row = ui.proof.video_row()
    assert ui.video()["visible"] is True
    visible = []
    for expected in (False, True):
        ui.ed.track_control(row, "hide")
        ui.ed.save()
        visible.append(ui.video()["visible"])
        assert visible[-1] is expected, visible
    return {"visible": visible}


@case("library-search-controls")
def library_search(ui):
    media = ui.video()["items"][0]["media"]
    ui.click("library_search")
    ui.ed.drive("text", "notfound")
    ui.wait(lambda: "library_first" not in ui.targets())
    ui.ed.drive("key", "a", "cmd")
    ui.ed.drive("text", "fixture")
    ui.wait(lambda: "library_first" in ui.targets())
    selected = ui.select_library_media(media)
    assert ui.project()["media"][selected]["name"] == "ui-fixture.mp4"
    assert len(ui.video()["items"]) == 1 and not ui.app()["dirty"]
    return {"match": selected, "items": 1}


@case("library-dock-toggle")
def library_toggle(ui):
    assert "library_search" in ui.targets()
    ui.click("toggle_library")
    ui.wait(lambda: "library_search" not in ui.targets())
    ui.key("[")
    ui.wait(lambda: "library_search" in ui.targets())
    return {"library": "button closed, shortcut reopened"}


def caption_fixture(ui):
    words = [{"text": "one", "start": 0, "end": TICKS},
             {"text": "two", "start": TICKS, "end": 2 * TICKS}]
    caption = {"id": "ui-caption", "name": "Proof caption", "start": 2 * TICKS, "end": 6 * TICKS,
               "type": "caption", "text": "one two", "words": words,
               "style": {"preset": "classic", "position": "bottom", "highlight": "#FFD23F",
                         "segments": [{"text": "one two", "start": 0,
                                       "end": 2 * TICKS, "words": words}]}}
    ui.seed({"op": "add_track", "id": "ui-captions", "name": "Captions", "kind": "caption", "index": 0},
            {"op": "insert", "track": "ui-captions", "item": caption})
    return caption


@case("caption-panel-controls")
def caption_panel(ui):
    caption = caption_fixture(ui)
    assert ui.app()["selection"] is None
    ui.click("rail_captions")
    ui.wait(lambda: "transcript_caption_0" in ui.targets())
    ui.click("transcript_caption_0")
    selected = ui.wait(lambda: ui.app()["selection"] == caption["id"] and ui.app()["selection"])
    ui.click("caption_transcript")
    ui.wait(lambda: "active_caption_style" in ui.targets() and "caption_preset_next" in ui.targets())
    ui.click("caption_words_editor")
    ui.wait(lambda: "active_caption_words_editor" in ui.targets() and "word_0" in ui.targets())
    return {"selection": selected, "tabs": ["style", "words"]}


@case("caption-delete-selection")
def caption_delete(ui):
    caption = caption_fixture(ui)
    other = dict(caption, id="ui-caption-two", start=6 * TICKS, end=10 * TICKS)
    ui.seed({"op": "insert", "track": "ui-captions", "item": other})
    row = next(n for n, t in enumerate(ui.project()["tracks"]) if t["id"] == "ui-captions")
    ui.ed.select_clip(3, row, caption["id"])
    ui.ed.select_clip(7, row, other["id"], extend=True)
    ui.key("delete")
    ui.ed.save()
    assert next(t for t in ui.project()["tracks"] if t["id"] == "ui-captions")["items"] == []
    assert len(ui.video()["items"]) == 1
    return {"captions_removed": [caption["id"], other["id"]], "video_remaining": 1}


@case("caption-transcript-seek")
def caption_transcript_seek(ui):
    first = caption_fixture(ui)
    other = dict(first, id="ui-caption-two", start=6 * TICKS, end=10 * TICKS, style={
        "preset": "classic", "position": "top", "highlight": "#FFD23F",
    })
    ui.seed({"op": "insert", "track": "ui-captions", "item": other})
    before = ui.project()
    assert ui.app()["selection"] is None
    x, y = ui.targets()["rail_captions"]
    ui.ed.drive("click", x, y, prime=False)
    ui.wait(lambda: "transcript_caption_1" in ui.targets())
    assert ui.app()["selection"] is None, "Opening the project transcript changed the selection"
    before_frame = ui.viewer_samples("transcript-before")
    for index, caption in ((1, other), (0, first)):
        ui.click(f"transcript_caption_{index}")
        expected = caption["start"] // TICKS
        shown = expect_playhead(ui, expected)
        assert shown["selection"] == caption["id"] and not shown["dirty"], shown
        after_frame = ui.viewer_samples(f"transcript-caption-{index}")
        assert after_frame != before_frame, f"caption at {expected}s did not change the viewer"
        before_frame = after_frame
    assert ui.project() == before
    ui.click("caption_transcript")
    ui.wait(lambda: "active_caption_style" in ui.targets())
    return {"captions": [first["id"], other["id"]], "seek_seconds": [6, 2]}


def select_caption(ui):
    caption = caption_fixture(ui)
    row = next(n for n, t in enumerate(ui.project()["tracks"]) if t["id"] == "ui-captions")
    ui.ed.select_clip(3, row, caption["id"])
    return caption


@case("caption-preset-panel")
def caption_style_preset(ui):
    caption = select_caption(ui)
    ui.key("c")
    ui.click("caption_preset_next")
    ui.ed.save()
    result = ui.item(caption["id"])
    assert result["style"]["preset"] == "subtitle" and result["words"] == caption["words"], result
    return {"preset": "subtitle", "words_preserved": len(result["words"])}


@case("caption-preset-scope")
def caption_preset_scope(ui):
    first = select_caption(ui)
    other = dict(first, id="second-caption", start=6 * TICKS, end=10 * TICKS)
    ui.seed({"op": "insert", "track": "ui-captions", "item": other})
    before = ui.project()
    ui.key("c")
    times = (3, 7)
    before_frames = [ui.frame(f"preset-before-{at}", at) for at in times]
    ui.click("caption_preset_next")
    ui.ed.save()
    applied = ui.project()
    all_frames = [ui.frame(f"preset-all-{at}", at) for at in times]
    assert all(changed_pixels(old, new) > 12 for old, new in zip(before_frames, all_frames))
    assert all(ui.item(caption)["style"]["preset"] == "subtitle"
               for caption in (first["id"], other["id"]))

    def observe(label):
        references = before_frames if label == "undo" else all_frames
        assert all(changed_pixels(reference, ui.frame(f"preset-{label}-{at}", at)) <= 3
                   for reference, at in zip(references, times))

    ui.check_history(before, applied, observe=observe)
    ui.click("caption_preset_scope")
    ui.click("caption_preset_prev")
    ui.ed.save()
    single = ui.project()
    assert ui.item(first["id"])["style"]["preset"] == "classic"
    assert ui.item(other["id"])["style"]["preset"] == "subtitle"
    assert changed_pixels(before_frames[0], ui.frame("preset-only-first", 3)) <= 3
    assert changed_pixels(all_frames[1], ui.frame("preset-unchanged-other", 7)) <= 3

    def observe_single(label):
        initial = all_frames[0] if label == "undo" else before_frames[0]
        assert changed_pixels(initial, ui.frame(f"preset-only-{label}", 3)) <= 3
        assert changed_pixels(all_frames[1], ui.frame(f"preset-other-{label}", 7)) <= 3

    ui.check_history(applied, single, observe=observe_single)
    return {"global": "subtitle", "only_first": "classic", "retained_second": "subtitle"}


@case("caption-word-correction")
def caption_word_correction(ui):
    caption = select_caption(ui)
    ui.click("caption_words_editor")
    ui.click("word_0")
    ui.ed.dialog_text("corrected")
    ui.ed.save()
    after = ui.item(caption["id"])
    expected = [dict(caption["words"][0], text="corrected"), caption["words"][1]]
    assert after["words"] == expected and after["style"]["segments"][0]["words"] == expected
    return expected


def edit_inline(ui, id, text):
    frame = ui.wait(lambda: ui.app()["item_frame"])
    assert ui.app()["selection"] == id
    ui.ed.drive("dblclick", frame["x"], frame["y"])
    ui.wait(lambda: ui.app()["inline"] is not None)
    ui.ed.drive("key", "a", "cmd")
    ui.ed.drive("text", text)
    ui.wait(lambda: ui.app()["inline"] == text)
    ui.key("return")
    ui.ed.save()
    return ui.item(id)


@case("inline-title-edit")
def inline_title(ui):
    ui.key("t")
    ui.ed.save()
    id = ui.app()["selection"]
    ui.seek(5)
    result = edit_inline(ui, id, "Hello inline")
    assert result["text"] == "Hello inline", result
    return {"title": id, "text": result["text"]}


@case("inline-caption-keeps-word-timings")
def inline_caption(ui):
    caption = select_caption(ui)
    ui.seek(3)
    result = edit_inline(ui, caption["id"], "one tree")
    # Keep the unchanged word in place; the trailing replacement uses the
    # remaining caption span, including the original trailing hold.
    expected = [caption["words"][0], {"text": "tree", "start": TICKS, "end": 4 * TICKS}]
    assert result["text"] == "one tree" and result["words"] == expected, result
    assert result["style"]["segments"][0]["words"] == expected, result
    return expected


@case("canvas-alt-edge-crop")
def canvas_crop(ui):
    ui.key("t")
    ui.ed.save()
    id = ui.app()["selection"]
    ui.seek(5)
    frame = ui.wait(lambda: ui.app()["item_frame"])
    initial = ui.item(id)["look"]
    left = frame["x"] - frame["w"] / 2
    ui.ed.drive("drag", left, frame["y"], left + frame["w"] / 5, frame["y"], "alt")
    ui.ed.save()
    look = ui.item(id)["look"]
    assert math.isclose(look["crop"]["left"], 20, abs_tol=1), look
    assert look["transform"] == initial["transform"]
    assert all(look["crop"][edge] == 0 for edge in ("top", "right", "bottom")), look["crop"]
    return look["crop"]


def select_title_and_caption(ui, title_at=None):
    caption = caption_fixture(ui)
    if title_at is not None:
        ui.seek(title_at)
    ui.key("t")
    ui.ed.save()
    title = ui.item(ui.app()["selection"])
    row = next(n for n, t in enumerate(ui.project()["tracks"]) if t["id"] == "ui-captions")
    ui.ed.select_clip(3, row, caption["id"], extend=True)
    return title, caption


@case("timeline-copy-paste-two-tracks")
def timeline_copy_paste(ui):
    title, caption = select_title_and_caption(ui)
    ui.key("c", "cmd")
    ui.seek(7)
    ui.key("v", "cmd")
    ui.ed.save()
    result = {}
    for track_id, old, start in (("Titles", title, 9), ("ui-captions", caption, 7)):
        track = next(t for t in ui.project()["tracks"] if t["id"] == track_id or t["name"] == track_id)
        copied = [i for i in track["items"] if i["id"] != old["id"]]
        assert len(copied) == 1, track
        new = copied[0]
        assert new["start"] == start * TICKS and new["end"] - new["start"] == old["end"] - old["start"]
        assert new["text"] == old["text"] and new.get("words") == old.get("words")
        result[track_id] = {"id": new["id"], "start_secs": start}
    return result


@case("timeline-cut-two-tracks")
def timeline_cut(ui):
    title, caption = select_title_and_caption(ui)
    ui.key("x", "cmd")
    ui.ed.save()
    remaining = [i["id"] for track in ui.project()["tracks"] for i in track["items"]]
    assert remaining == ["clip"], remaining
    ui.seek(7)
    ui.key("v", "cmd")
    ui.ed.save()
    pasted = {}
    for track_name, old, start in (("Titles", title, 9), ("Captions", caption, 7)):
        track = next(t for t in ui.project()["tracks"] if t["name"] == track_name)
        assert len(track["items"]) == 1, track
        new, = track["items"]
        assert new["type"] == old["type"] and new["text"] == old["text"]
        assert new.get("words") == old.get("words")
        assert new["start"] == start * TICKS and new["end"] - new["start"] == old["end"] - old["start"]
        pasted[track_name] = new["start"] / TICKS
    return {"cut": [title["id"], caption["id"]], "pasted_at": pasted}


@case("timeline-duplicate-title")
def duplicate_title(ui):
    ui.key("t")
    ui.ed.save()
    title = ui.item(ui.app()["selection"])
    ui.key("d", "cmd")
    ui.ed.save()
    copies = [i for t in ui.project()["tracks"] for i in t["items"]
              if i["type"] == "text" and i["id"] != title["id"]]
    assert len(copies) == 1, copies
    copy = copies[0]
    assert copy["id"] != title["id"] and copy["text"] == title["text"]
    assert (copy["start"], copy["end"]) == (7 * TICKS, 10 * TICKS), copy
    return {"original": title["id"], "copy": copy["id"], "starts_at": 7}


@case("inspector-transform-controls")
def transform_controls(ui):
    id = ui.select_video()
    for target in ("transform_x", "transform_y", "scale", "rotation"):
        ui.inspector_scroll(f"{target}_increase")
        ui.click(f"{target}_increase")
    ui.ed.save()
    transform = ui.item(id)["look"]["transform"]
    assert {key: transform[key] for key in ("x", "y", "rotation")} == {"x": 10, "y": 10, "rotation": 5}
    assert math.isclose(transform["scale"], 1.05, abs_tol=1e-6), transform
    return transform


@case("inspector-audio-volume")
def audio_volume(ui):
    id = ui.select_video()
    assert ui.item(id)["audio"]["volume"] == 100
    ui.inspector_scroll("volume_increase")
    ui.click("volume_increase")
    ui.wait(lambda: ui.app()["dirty"])
    ui.ed.save()
    assert ui.item(id)["audio"]["volume"] == 105
    assert type_volume(ui, id, "audio") == 150
    return {"start_percent": 100, "step_percent": 105, "typed_percent": 150}


def type_volume(ui, item, property):
    frame = ui.app()["frame"]
    assert frame > 0 and ui.app()["selections"] == [item]
    ui.inspector_scroll("volume_value")
    ui.click("volume_value")
    ui.ed.drive("key", "right")
    ui.ed.drive("key", "a", "cmd")
    ui.ed.drive("text", "5")
    ui.ed.drive("key", "home")
    ui.ed.drive("text", "1")
    ui.ed.drive("key", "end")
    ui.ed.drive("text", "0")
    ui.key("return")
    assert ui.app()["frame"] == frame and ui.app()["selections"] == [item]
    ui.wait(lambda: ui.app()["dirty"])
    ui.ed.save()
    return ui.item(item)[property]["volume"]


@case("inspector-audio-only-volume")
def audio_only_volume(ui):
    clip = ui.video()["items"][0]
    source = ui.proof.OUT / "ui-fixture-audio.wav"
    ui.proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                 "anullsrc=r=48000:cl=stereo", "-t", "10", source)
    ui.proof.run(ui.proof.BIN / "plastic", "media", "add", ui.proof.OUT / ui.proof.PROJECT_NAME,
                 source, "--id", "ui-audio-source")
    audio = {"id": "ui-audio", "name": "Proof audio", "start": 0, "end": 10 * TICKS,
             "type": "audio", "media": "ui-audio-source", "src_in": 0, "gain": {"volume": 100}}
    ui.seed({"op": "add_track", "id": "ui-audio-track", "name": "Proof audio", "kind": "audio", "index": 0},
            {"op": "insert", "track": "ui-audio-track", "item": audio})
    row = next(n for n, t in enumerate(ui.project()["tracks"]) if t["id"] == "ui-audio-track")
    ui.ed.select_clip(6, row, audio["id"])
    ui.inspector_scroll("volume_increase")
    ui.click("volume_increase")
    ui.wait(lambda: ui.app()["dirty"])
    ui.ed.save()
    assert ui.item(audio["id"])["gain"]["volume"] == 105
    assert type_volume(ui, audio["id"], "gain") == 150
    assert ui.item(clip["id"]) == clip
    return {"clip_kind": "audio", "step_percent": 105, "typed_percent": 150}


@case("inspector-colour-all-sliders")
def all_colour_sliders(ui):
    id = ui.select_video()
    ui.click("colour_panel")
    names = ("exposure", "contrast", "temperature", "tint", "saturation", "highlights", "shadows")
    for n in range(len(names)):
        target = f"colour_increase_{n}"
        ui.inspector_scroll(target)
        ui.click(target)
    ui.ed.save()
    sliders = ui.item(id)["look"]["color"]["sliders"]
    assert math.isclose(sliders["exposure"], 0.1, abs_tol=1e-6), sliders
    assert all(sliders[name] == 5 for name in names[1:]), sliders
    return sliders


def type_exposure(ui):
    id = ui.select_video()
    ui.click("colour_panel")
    ui.click("colour_0_value")
    ui.ed.drive("text", "-0,75")
    ui.key("return")
    ui.ed.save()
    assert ui.item(id)["look"]["color"]["sliders"]["exposure"] == -0.75
    return id


@case("colour-field-accepts-typed-value")
def typed_exposure(ui):
    id = type_exposure(ui)
    return {"exposure": ui.item(id)["look"]["color"]["sliders"]["exposure"]}


@case("numeric-escape-reverts")
def revert_exposure(ui):
    id = type_exposure(ui)
    ui.click("colour_0_value")
    ui.ed.drive("text", "1,25")
    ui.key("escape")
    assert not ui.app()["dirty"] and ui.item(id)["look"]["color"]["sliders"]["exposure"] == -0.75
    ui.key("delete")
    ui.ed.save()
    assert ui.video()["items"] == []
    return {"discarded_draft": 1.25, "saved_exposure": -0.75, "delete_reached_timeline": True}


@case("transition-panel")
def transition_panel(ui):
    id = ui.select_video()
    ui.click("motion_panel")
    ui.click("transition_next_0")
    ui.click("transition_longer_0")
    ui.ed.save()
    result = ui.item(id)["look"]["transition_in"]
    assert result["preset"] == "fade" and result["duration"] == 423360000, result
    return result


@case("inspector-transition-removal")
def transition_removal(ui):
    id = ui.select_video()
    ui.click("motion_panel")
    ui.click("transition_next_0")
    ui.ed.save()
    assert ui.item(id)["look"]["transition_in"]["preset"] == "fade"
    ui.click("transition_previous_0")
    ui.ed.save()
    assert ui.item(id)["look"].get("transition_in") is None
    return {"transition_in": ["fade", None]}


@case("transition-direction-and-easing")
def transition_options(ui):
    ident = ui.video()["items"][0]["id"]
    incoming = {"preset": "push-left", "duration": TICKS}
    outgoing = {"preset": "wipe-right", "duration": TICKS // 2, "direction": "right", "easing": "ease-out"}
    ui.seed({"op": "patch", "item": ident, "set": {"look": {
        "transition_in": incoming, "transition_out": outgoing,
    }}})
    ui.select_video()
    before = ui.item(ident)
    ui.click("motion_panel")

    def expect_span(label, at, axis, span):
        frame = ui.frame(label, at)
        samples = ([frame.rgb(x, 90) for x in range(320)] if axis == "x"
                   else [frame.rgb(160, y) for y in range(180)])
        painted = [i for i, (r, g, b) in enumerate(samples) if g > 180 and max(r, b) < 50]
        assert painted, (label, "no green pixels")
        actual = (painted[0], painted[-1] + 1)
        assert all(abs(a - b) <= 2 for a, b in zip(actual, span)), (label, axis, actual, span)
        assert len(painted) == actual[1] - actual[0], (label, "broken green span")
        return actual

    spans = {
        "original-push": expect_span("original-push", 0.25, "x", (280, 320)),
        "original-wipe": expect_span("original-wipe", 9.75, "x", (240, 320)),
    }
    for name, target, at, axis, span in (
        ("push-right", "transition_direction_0", 0.25, "x", (0, 40)),
        ("push-linear", "transition_easing_0", 0.25, "x", (0, 80)),
        ("wipe-top", "transition_direction_1", 9.75, "y", (135, 180)),
        ("wipe-ease-in-out", "transition_easing_1", 9.75, "y", (90, 180)),
        ("wipe-bottom", "transition_direction_1", 9.75, "y", (0, 90)),
    ):
        previous = ui.project()
        ui.inspector_scroll(target)
        ui.click(target)
        ui.ed.save()
        spans[name] = expect_span(name, at, axis, span)
        if name in ("wipe-top", "wipe-bottom"):
            direction = name.removeprefix("wipe-")
            transition, _ = json.JSONDecoder().raw_decode(ui.source_tsx().split("transitionOut={", 1)[1])
            assert transition["direction"] == direction and transition["duration"] == 0.5, transition
        ui.check_history(previous, ui.project())
    expected = dict(before["look"], transition_in=dict(incoming, direction="right", easing="linear"),
                    transition_out=dict(outgoing, direction="bottom", easing="ease-in-out"))
    assert ui.item(ident) == dict(before, look=expected), ui.item(ident)

    ui.seed({"op": "patch", "item": ident, "set": {"look": {"transition_in": {
        "preset": "glitch", "direction": None, "easing": None,
    }}}})
    linear_glitch = ui.project()
    baseline = ui.frame("glitch-default-linear", 0.75).rgb(160, 90)[1]
    ui.inspector_scroll("transition_easing_0", delta=-60)
    ui.click("transition_easing_0")
    ui.ed.save()
    eased = ui.frame("glitch-ease-in", 0.75).rgb(160, 90)[1]
    assert baseline > 50 and eased < baseline / 3, ("first easing click did not change the glitch", baseline, eased)
    assert ui.item(ident)["look"]["transition_in"] == {"preset": "glitch", "duration": TICKS, "easing": "ease-in"}
    ui.check_history(linear_glitch, ui.project())
    return {"pixel_spans": spans, "transition_in": expected["transition_in"],
            "transition_out": expected["transition_out"], "glitch_green_channel": [baseline, eased]}


@case("inspector-tabs-stage")
def inspector_tabs(ui):
    ui.select_video()
    stage = ui.geometry()["picture"]
    assert stage and "active_clip_properties" in ui.targets()
    tabs = {"colour_panel": "colour_0_value", "motion_panel": "transition_next_0",
            "keys_editor": "key_previous", "clip_properties": "transform_x_value"}
    for name, witness in tabs.items():
        ui.click(name)
        ui.wait(lambda: f"active_{name}" in ui.targets() and witness in ui.targets())
        assert all(other == witness or other not in ui.targets() for other in tabs.values())
        assert ui.geometry()["picture"] == stage
    return {"active_tabs_and_controls": tabs, "picture": stage}


@case("keyframe-add-and-remove")
def keyframes(ui):
    id = ui.select_video()
    ui.click("motion_panel")
    ui.click("motion_keyframe")
    ui.ed.save()
    saved = {field["property"]: field["keyframes"] for field in ui.item(id)["look"]["keyframes"]}
    assert saved == {
        prop: [{"time": 4 * TICKS, "value": value}]
        for prop, value in (("x", 0), ("y", 0), ("scale", 1), ("opacity", 1))
    }, saved
    ui.click("keys_editor")
    ui.click("key_select_0_0")
    ui.click("key_delete")
    ui.ed.save()
    remaining = {field["property"]: field["keyframes"] for field in ui.item(id)["look"]["keyframes"]}
    assert not remaining.get("x") and {p: v for p, v in remaining.items() if p != "x"} == {
        p: v for p, v in saved.items() if p != "x"
    }, remaining
    return {"added": saved, "removed": "x"}


@case("export-path-finished")
@case("export-local-settings")
def export_settings(ui):
    ui.key("e", "cmd")
    ui.click("export_size")
    ui.click("export_size")
    ui.ed.drive("key", "c")
    ui.ed.drive("key", "f")
    ui.ed.drive("key", "f")
    out = (ui.proof.OUT / ui.proof.PROJECT_NAME).with_suffix(".mp4")
    ui.click("export_path")
    ui.ed.dialog_text(str(out))
    ui.click("export_go")
    expect_export_finished(ui, out)
    probe = json.loads(ui.proof.run("ffprobe", "-v", "error", "-select_streams", "v:0",
                                   "-show_entries", "stream=codec_name,width,height,avg_frame_rate:format=format_name",
                                   "-of", "json", out))
    assert probe["streams"] == [{"codec_name": "hevc", "width": 1280, "height": 720,
                                  "avg_frame_rate": "60/1"}], probe
    assert "mp4" in probe["format"]["format_name"].split(","), probe
    return probe


def expect_export_finished(ui, dest):
    def finished():
        state = ui.app()
        targets = state["geometry"]["targets"]
        assert "export_anyway" not in targets, state["status"]
        return state if state["exporting"] is None and "export_outcome" in targets else None

    state = ui.wait(finished, seconds=120)
    assert state["status"] == f"exported {dest}", ("export outcome", state["status"], str(dest))
    assert {"export_reveal", "export_done"} <= state["geometry"]["targets"].keys()
    assert dest.stat().st_size > 0 and not list(ui.proof.OUT.glob(".plastic-export-*"))


@case("file-export-displayed-frame")
def file_export_frame(ui, trigger=None):
    if trigger is None:
        trigger = lambda: ui.key("e", "cmd", "shift")
    ui.wait(lambda: (state := ui.app())["frame"] == state["shown_frame"])
    before = ui.project()
    frame_name = "frame-before-export"
    ui.capture(frame_name)
    capture = ui.proof.OUT / f"{ui.proof.PROJECT_NAME}-{frame_name}.png"
    normalized = ui.proof.OUT / "viewer-srgb.png"
    # WindowServer tags the screenshot with the display ICC profile. The
    # RenderImage exported as PNG contains the editor's sRGB texture bytes.
    ui.proof.run("sips", "--matchTo", "/System/Library/ColorSync/Profiles/sRGB Profile.icc",
                 capture, "--out", normalized)
    frame = CapturedWindow(normalized, ui.geometry()["viewport"])
    x, y, w, h = ui.geometry()["picture"]
    samples = [frame.rgb(x + w * i / 8, y + h * j / 8) for i in range(1, 8) for j in range(1, 8)]
    out = ui.proof.OUT / "displayed-frame.png"
    trigger()
    ui.wait(lambda: ui.app()["prompt"] == "Export frame path")
    ui.ed.dialog_text(str(out))
    ui.wait(lambda: ui.app()["status"] == f"Exported frame to {out}" and out.is_file())
    loaded = CapturedWindow(out, (960, 540))
    exported = [loaded.rgb(960 * x / 8, 540 * y / 8) for x in range(1, 8) for y in range(1, 8)]
    errors = sorted(max(abs(a - b) for a, b in zip(left, right)) for left, right in zip(samples, exported))
    assert any(max(pixel) > 150 for pixel in exported) and errors[len(errors) // 2] < 15, errors
    existing = ui.proof.OUT / "previous-frame.png"
    saved = b"existing output"
    with existing.open("xb") as writer:
        writer.write(saved)
    trigger()
    ui.ed.dialog_text(str(existing))
    ui.wait(lambda: (ui.app()["status"] or "").startswith("Frame export failed:"))
    assert existing.read_bytes() == saved
    assert ui.project() == before and not ui.app()["dirty"]
    return {"shown_frame": ui.app()["shown_frame"], "median_channel_error": errors[len(errors) // 2]}


def export_preset(ui, size_steps, expected_size, duration):
    ident = ui.video()["items"][0]["id"]
    ui.seed({"op": "patch", "item": ident, "set": {"end": round(duration * TICKS)}})
    before = ui.project()
    ui.click("title_export")
    for _ in range(size_steps):
        ui.click("export_size")
    ui.click("export_format")  # MOV, still H.264
    for _ in range(3):
        ui.click("export_fps")  # 24 fps
    dest = (ui.proof.OUT / ui.proof.PROJECT_NAME).with_suffix(".mov")
    ui.click("export_go")
    expect_export_finished(ui, dest)
    probe = json.loads(ui.proof.run(
        "ffprobe", "-v", "error", "-select_streams", "v:0", "-of", "json",
        "-show_entries", "stream=codec_name,width,height,avg_frame_rate,duration:format_tags=major_brand", dest,
    ))
    stream = probe["streams"][0]
    assert (stream["width"], stream["height"]) == expected_size, probe
    assert stream["codec_name"] == "h264" and stream["avg_frame_rate"] == "24/1", probe
    assert probe["format"]["tags"]["major_brand"].strip() == "qt", probe
    assert math.isclose(float(stream["duration"]), duration, abs_tol=1 / 24), probe
    ref = inspector_steps.decode_export_sample(ui.proof.OUT / "ui-fixture.mp4", 0)
    got = inspector_steps.decode_export_sample(dest, 0)
    error = sum(abs(a - b) for a, b in zip(got, ref)) / len(ref)
    assert error < 12, ("decoded export differs from fixture", error)
    assert ui.project() == before and not ui.app()["dirty"]
    return dict(stream, mean_rgb_error=round(error, 2))


case("export-preset-480p")(partial(export_preset, size_steps=3, expected_size=(854, 480), duration=0.5))
case("export-preset-4k")(partial(export_preset, size_steps=4, expected_size=(3840, 2160), duration=0.125))


@case("bf18-gif-trim-strip")
def gif_trim_strip(ui):
    ident = ui.video()["items"][0]["id"]
    ui.seed({"op": "patch", "item": ident, "set": {"end": 2 * TICKS}})
    ui.click("title_export")
    ui.click("export_destination_gif")
    ui.wait(lambda: {"export_gif_start", "export_gif_end"} <= ui.targets().keys())
    ui.capture("gif-before-trim")
    start = ui.targets()["export_gif_start"][0]
    end, y = ui.targets()["export_gif_end"]
    width = end - start
    ui.ed.drive("drag", end, y, end - width * 0.5, y)
    ui.wait(lambda: ui.targets()["export_gif_end"][0] < end - width * 0.4)
    ui.capture("gif-after-trim")
    dest = ui.proof.OUT / "trimmed.gif"
    ui.click("export_path")
    ui.ed.dialog_text(str(dest))
    ui.click("export_go")
    expect_export_finished(ui, dest)
    probe = json.loads(ui.proof.run("ffprobe", "-v", "error", "-select_streams", "v:0",
                                   "-show_entries", "stream=codec_name,duration", "-of", "json", dest))["streams"][0]
    assert probe["codec_name"] == "gif" and 0.8 <= float(probe["duration"]) <= 1.2, probe
    return probe


@case("export-quality-bitrate")
def export_quality(ui):
    ident = ui.video()["items"][0]["id"]
    ui.seed({"op": "patch", "item": ident, "set": {"end": TICKS}})
    before = ui.project()
    ui.click("title_export")
    for _ in range(3):
        ui.click("export_size")
    ui.click("export_quality")  # Very High
    high = (ui.proof.OUT / ui.proof.PROJECT_NAME).with_suffix(".mp4")

    def encoded_bitrate(dest):
        ui.click("export_go")
        expect_export_finished(ui, dest)
        stream = json.loads(ui.proof.run(
            "ffprobe", "-v", "error", "-select_streams", "v:0", "-of", "json",
            "-show_entries", "stream=codec_name,width,height,bit_rate,nb_frames", dest,
        ))["streams"][0]
        assert (stream["codec_name"], stream["width"], stream["height"]) == ("h264", 854, 480), stream
        assert int(stream["nb_frames"]) == 24, stream
        ui.ed.close_export_result()
        return int(stream["bit_rate"])

    high_rate = encoded_bitrate(high)
    low = high.with_suffix(".low.mp4")
    ui.click("title_export")
    ui.click("export_quality")  # Very Low; keep the same resolution and codec
    ui.click("export_path")
    ui.ed.dialog_text(str(low))
    low_rate = encoded_bitrate(low)
    assert high_rate > 2 * low_rate > 0, (high_rate, low_rate)
    assert ui.project() == before and not ui.app()["dirty"]
    return {"very_high_bps": high_rate, "very_low_bps": low_rate}


@case("viewer-dark-outline")
def dark_outline(ui):
    ui.seek(5)
    ui.wait(lambda: ui.app()["shown_frame"] == ui.app()["frame"])
    x, y, w, h = ui.geometry()["picture"]
    frame = ui.capture("dark-outline")
    contrasts = []
    for row in (y + h / 4, y + h / 2, y + h * 3 / 4):
        dark = max(frame.rgb(x + w / 8, row))
        stage = max(frame.rgb(x - 4, row))
        edge = max(min(frame.rgb(x + offset, row)) for offset in (-1.25, -1, -0.75, -0.5))
        assert dark <= 12 and edge - max(dark, stage) >= 24, (dark, edge, stage)
        contrasts.append({"picture": dark, "edge": edge, "stage": stage})
    return contrasts


def write_solid_graphic(path, color):
    path.write_text(
        "export default function Graphic({width, height}) { "
        f"return <div style={{{{width, height, backgroundColor: {json.dumps(color)}}}}} />; "
        "}\n"
    )


@case("graphics-jsx-window-render")
def jsx_window(ui):
    code = ui.proof.OUT / "solid.tsx"
    write_solid_graphic(code, "#18e848")
    ui.proof.run(ui.proof.BIN / "plastic", "graphic", ui.proof.OUT / ui.proof.PROJECT_NAME,
                 code, "--at", "6", "--duration", "2")
    ui.wait(lambda: ui.app()["status"] == "reloaded external edits")
    item = next(i for t in ui.project()["tracks"] for i in t["items"] if i["type"] == "code")

    def sample(at, label):
        ui.seek(at)
        ui.wait(lambda: ui.app()["shown_frame"] == ui.app()["frame"])
        x, y, w, h = ui.geometry()["picture"]
        frame = ui.capture(label)
        return [frame.rgb(x + w * p, y + h / 2) for p in (0.3, 0.5, 0.7)]

    before = sample(5, "before-graphic")
    drawn = sample(7, "graphic")
    # Video conversion and window capture can shift RGB values. Check the
    # saturated green signature and uniform fill, not exact source bytes.
    def green(rgb):
        r, g, b = rgb
        return g >= 190 and g - max(r, b) >= 100

    assert all(map(green, drawn)), (before, drawn)
    assert len(set(drawn)) == 1, drawn
    assert all(max(abs(a - b) for a, b in zip(old, new)) >= 24
               for old, new in zip(before, drawn)), (before, drawn)
    return {"item": item["id"], "before": before, "graphic": drawn}


@case("viewer-remove-failed-clip")
def remove_failed_clip(ui):
    out = ui.proof.OUT
    source = out / "missing-preview.mp4"
    source.write_bytes((out / "ui-fixture.mp4").read_bytes())
    project = out / ui.proof.PROJECT_NAME
    ui.proof.run(ui.proof.BIN / "plastic", "media", "add", project, source,
                 "--id", "broken-preview", "--copy", "--no-proxy")
    ui.managed_fixture("broken-preview").rename(out / "moved-preview.mp4")
    ui.seed({"op": "add_track", "id": "broken-top", "name": "Missing source", "kind": "video", "index": 0},
            {"op": "insert", "track": "broken-top", "item": {
                "id": "broken-clip", "name": "Failed clip", "type": "video", "media": "broken-preview",
                "start": 6 * TICKS, "end": 8 * TICKS, "src_in": 0,
                "look": ui.video()["items"][0]["look"],
            }})
    before = ui.project()
    ui.seek(7)
    ui.wait(lambda: {"viewer_preview_error", "viewer_remove_failed_clip"} <= ui.targets().keys())
    ui.click("viewer_remove_failed_clip")
    ui.ed.save()
    after = ui.project()
    assert all(item["id"] != "broken-clip" for track in after["tracks"] for item in track["items"])
    reference = ui.viewer_samples("failed-clip-removed")
    assert any(max(rgb) > 154 for rgb in reference)

    def observe(label):
        if label == "undo":
            ui.wait(lambda: "viewer_preview_error" in ui.targets())
        else:
            assert ui.viewer_samples("failed-clip-redone") == reference

    ui.check_history(before, after, observe=observe)
    return {"removed": "broken-clip", "retained": ui.video()["items"][0]["id"]}


@case("graphics-jsx-preview-retry")
def jsx_preview_retry(ui):
    out = ui.proof.OUT
    cache = out / "code-cache" / "editor"
    saved_cache = cache.with_name("editor-before-retry")
    cache.rename(saved_cache)
    cache.write_text("occupied preview cache path")
    code = out / "retry.tsx"
    write_solid_graphic(code, "#18e848")
    ui.proof.run(ui.proof.BIN / "plastic", "graphic", out / ui.proof.PROJECT_NAME,
                 code, "--at", "6", "--duration", "2")
    ui.wait(lambda: ui.app()["status"] == "reloaded external edits")
    before = ui.project()
    ui.seek(7)
    ui.wait(lambda: {"viewer_preview_error", "viewer_retry_preview"} <= ui.targets().keys(), seconds=40)
    failed = ui.capture("jsx-preview-failed")
    x, y, w, h = ui.geometry()["picture"]

    def green(rgb):
        r, g, b = rgb
        return g >= 190 and g - max(r, b) >= 100

    assert not green(failed.rgb(x + w / 3, y + h / 2))
    cache.rename(cache.with_name("editor-blocked-path"))
    saved_cache.rename(cache)
    # Repairing the cache alone does not retry the failed frame.
    assert "viewer_retry_preview" in ui.targets()
    ui.click("viewer_retry_preview")
    ui.wait(lambda: (state := ui.app())["shown_frame"] == state["frame"]
            and "viewer_preview_error" not in state["geometry"]["targets"], seconds=40)
    restored = ui.capture("jsx-preview-retried")
    pixels = [restored.rgb(x + w * p, y + h / 2) for p in (.3, .5, .7)]
    assert all(map(green, pixels)), pixels
    assert ui.project() == before and not ui.app()["dirty"]
    return {"recovered_rgb": pixels, "recovered_frame": ui.app()["shown_frame"]}


@case("chat-focus-draft")
def chat_focus(ui):
    ui.key("t")
    selected = ui.app()["selection"]
    assert ui.app()["selections"] == [selected] and selected is not None
    frame = ui.app()["frame"]
    ui.click("toggle_chat")
    ui.wait(lambda: "chat_input" in ui.targets())
    ui.key("escape")
    ui.ed.drive("text", "f")
    assert ui.geometry()["chat_draft_len"] == 0
    ui.click("chat_input")
    ui.ed.drive("text", "Draft")
    ui.wait(lambda: ui.geometry()["chat_draft_len"] == 5)
    ui.ed.drive("key", "a", "cmd")
    ui.ed.drive("text", "ove the title\nOne second late")
    ui.ed.drive("key", "home")
    ui.ed.drive("text", "M")
    ui.ed.drive("key", "end")
    ui.ed.drive("text", "r")
    assert ui.app()["selections"] == [selected] and ui.app()["frame"] == frame
    folder = ui.proof.OUT / ui.proof.PROJECT_NAME / ".plastic"
    (folder / "chat-proof-args-only").touch()
    ui.key("return")
    ui.wait(lambda: (folder / "chat-proof-args").is_file() and "chat_assistant" in ui.targets())
    assert "chat_input" in ui.targets() and ui.app()["dirty"]
    return {"chat_open": True, "fake_agent_accepted_draft": True, "timeline_unchanged": True}


@case("chat-prompt-examples")
def chat_examples(ui):
    ui.click("toggle_chat")
    expectations = ("Find long pauses in this cut", "Draft captions for the opening",
                    "Add a marker at the playhead")
    lengths = []
    for n, example in enumerate(expectations):
        ui.click(f"chat_example_{n}")
        ui.wait(lambda: ui.geometry()["chat_draft_len"] == len(example))
        assert "chat_input" in ui.targets() and "chat_assistant" not in ui.targets()
        lengths.append(len(example))
    return {"draft_lengths": lengths, "submitted": False}


@case("chat-example-submits-exact-prompt")
def chat_example_submits(ui):
    folder = ui.proof.OUT / ui.proof.PROJECT_NAME / ".plastic"
    (folder / "chat-proof-args-only").touch()
    (folder / "chat-proof-preset").touch()
    capture = folder / "chat-proof-prompt"
    examples = ("Find long pauses in this cut", "Draft captions for the opening",
                "Add a marker at the playhead")
    ui.click("toggle_chat")
    for n, example in enumerate(examples):
        ui.click(f"chat_example_{n}")
        try:
            ui.wait(lambda: ui.geometry()["chat_draft_len"] == len(example), seconds=5)
        except AssertionError as error:
            raise AssertionError("clicking an example did not leave the example in the draft") from error
        assert not capture.exists(), "clicking an example sent it without confirmation"
        ui.key("return")
        ui.wait(lambda: capture.is_file() and "chat_assistant" in ui.targets()
                and "chat_send" in ui.targets())
        prompt = json.loads(capture.read_text())
        assert prompt["message"]["content"] == [{"type": "text", "text": example}], prompt
        capture.unlink()
        ui.click("chat_new")
        ui.wait(lambda: "chat_example_0" in ui.targets())
    return {"submitted": examples}


@case("chat-jump-to-latest")
def chat_jump_latest(ui):
    folder = ui.proof.OUT / ui.proof.PROJECT_NAME / ".plastic"
    (folder / "chat-proof-args-only").touch()
    capture = folder / "chat-proof-args"
    ui.click("toggle_chat")
    for _ in range(5):
        ui.proof.chat_submit(ui.ed)
        ui.wait(lambda: capture.is_file() and "chat_assistant" in ui.targets()
                and "chat_send" in ui.targets())
        capture.unlink()

    def at_bottom():
        offset, maximum = ui.geometry()["chat_scroll"]
        return (offset, maximum) if maximum > 100 and abs(offset - maximum) < 2 else None

    ui.wait(at_bottom)
    x, y = ui.targets()["chat_assistant"]
    ui.ed.drive("scroll", x, y, -150)
    offset, before_bottom = ui.wait(
        lambda: pos if (pos := ui.geometry()["chat_scroll"])[1] - pos[0] > 50 else None
    )
    ui.click("chat_latest")
    try:
        latest, after_bottom = ui.wait(lambda: pos if (pos := at_bottom()) and pos[0] > offset + 2 else None)
    except AssertionError as error:
        observed = ui.geometry()["chat_scroll"]
        raise AssertionError(f"Jump to latest did not scroll to the bottom: from {offset, before_bottom} to {observed}") from error
    return {"before_jump": [offset, before_bottom], "after_jump": [latest, after_bottom]}


@case("editor-quit-shortcut")
def editor_quit(ui):
    assert ui.ed.proc.poll() is None and not ui.app()["dirty"]
    # The window goes away on key-down, so do not wait for a further draw.
    ui.key("q", "cmd")
    assert ui.ed.proc.wait(timeout=10) == 0
    return {"exit": 0}


@case("keyboard-help-overlay")
def keyboard_help(ui):
    assert "shortcuts_body" not in ui.targets()
    ui.click("shortcut_help")
    ui.wait(lambda: "shortcuts_body" in ui.targets())
    ui.key("escape")
    ui.wait(lambda: "shortcuts_body" not in ui.targets())
    ui.key("/", "shift")
    ui.wait(lambda: "shortcuts_body" in ui.targets())
    return {"button_and_shortcut_opened_help": True}


@case("project-save-and-reopen")
def save_and_reopen(ui):
    initial = ui.project()
    ui.key("t")
    assert ui.app()["dirty"] and ui.project() == initial
    ui.ed.save()
    saved = ui.project()
    title = next(i for t in saved["tracks"] for i in t["items"] if i["type"] == "text")
    assert title["start"] == 4 * TICKS and saved != initial
    ui.ed.quit()
    ui.ed = ui.proof.Editor()
    ui.wait(lambda: ui.app()["shown_frame"] == ui.app()["frame"])
    assert ui.project() == saved and not ui.app()["dirty"]
    row = next(n for n, t in enumerate(saved["tracks"]) if t["name"] == "Titles")
    ui.ed.select_clip(5, row, title["id"])
    return {"saved_title": title["id"], "reopened_revision": ui.app()["revision"]}


def _open_media_menu(ui):
    tooltip = "tooltip:Media actions"
    ui.ed.hover_target("library_menu_0", "Media actions")
    ui.click("library_menu_0")
    targets = ui.wait(lambda: state if (state := ui.targets()).get("library_insert_0") else None)
    assert tooltip not in targets, "Media actions tooltip covered the open menu"
    ui.ed.drive("move", 8, 8)
    width = int(ui.geometry()["viewport"][0])
    clear = ui.capture(f"library-menu-clear-{width}")
    ui.ed.drive("move", *targets["library_menu_0"])
    try:
        ui.wait(lambda: tooltip in ui.targets(), seconds=1.5)
    except AssertionError:
        hovered = ui.capture(f"library-menu-rehover-{width}")
        x, y = map(round, targets["library_insert_0"])
        masked = changed_pixels(clear, hovered, range(x - 75, x + 76, 2),
                                range(y - 10, y + 11, 2))
        assert masked == 0, f"Rehovering the card changed {masked} pixels on the first menu command"
        return ui.targets()
    raise AssertionError("Media actions tooltip returned while the menu was open")


@case("library-insert-controls")
def library_insert(ui):
    original = ui.video()["items"][0]
    ui.seek(6)
    ui.select_library_media(original["media"])
    _open_media_menu(ui)
    ui.capture("library-menu-first-command")
    ui.click("library_insert_0")
    ui.wait(lambda: ui.app()["dirty"] and "library_insert_0" not in ui.targets())
    # The editor must regain keyboard focus after the menu row disappears.
    ui.ed.save()
    new = [i for t in ui.project()["tracks"] for i in t["items"] if i["id"] != original["id"]]
    assert len(new) == 1 and new[0]["media"] == original["media"] and new[0]["start"] == 6 * TICKS, new
    assert ui.item(original["id"]) == original and ui.app()["selection"] == new[0]["id"]
    return {"media": original["media"], "inserted_start": new[0]["start"] / TICKS}


@case("library-menu-keyboard-both-widths")
def library_menu_keyboard_both_widths(ui):
    original = ui.video()["items"][0]
    initial_size = ui.geometry()["viewport"]
    ui.select_library_media(original["media"])
    results = []
    for index, size in enumerate(((1280, 901), (840, 560))):
        ui.ed.drive("resize", *size)
        ui.wait(lambda: ui.geometry()["viewport"] == list(size))
        if "library_menu_0" not in ui.targets():
            ui.click("rail_0")
        ui.seek(5 + index)
        targets = _open_media_menu(ui)
        ring = 0
        for tab_number in range(32):
            ui.key("tab")
            focused = ui.capture(f"library-menu-keyboard-{size[0]}-{tab_number}")
            ring = focused.focus_ring_samples(targets["library_insert_0"], 212, 28)
            if ring >= 6:
                break
        assert ring >= 6, (size, ring)
        ui.key("return")
        ui.wait(lambda: ui.app()["dirty"] and "library_insert_0" not in ui.targets())
        ui.ed.save()
        new_items = [item for track in ui.project()["tracks"] for item in track["items"]
                     if item["id"] != original["id"]]
        assert len(new_items) == index + 1, (size, new_items)
        results.append({"viewport": list(size), "focus_ring_samples": ring,
                        "selected_start": new_items[-1]["start"] / TICKS})
    ui.ed.drive("resize", *initial_size)
    ui.wait(lambda: ui.geometry()["viewport"] == initial_size)
    return {"keyboard_selected_first_command": results}


@case("dock-active-pixels")
def dock_pixels(ui):
    def inspect(name, witnesses):
        x, y = ui.targets()[name]
        ui.ed.drive("move", 12, 120)
        shot = ui.capture(f"{name}-{witnesses}")
        # Mid-edges avoid rounded corners. The interior scan avoids the icon.
        fill = [shot.rgb(x + dx, y + dy) for dx in (-8, -7, 7, 8) for dy in (-9, 9)]
        interior = sorted(max(rgb) for rgb in fill)[len(fill) // 2]
        border = sum(min(shot.rgb(x + dx, y + dy)) >= interior + 24
                     for dx in range(-5, 6)
                     for dy in (-13.5, -13, -12.5, 12.5, 13, 13.5))
        return {"contrasting_border_samples": border, "interior": interior}

    results = {}
    for name, active in (("toggle_library", True), ("toggle_inspector", True), ("toggle_chat", False)):
        first = inspect(name, "before")
        ui.click(name)
        second = inspect(name, "after")
        on, off = (first, second) if active else (second, first)
        assert on["contrasting_border_samples"] >= 6 > off["contrasting_border_samples"], (name, on, off)
        assert on["interior"] >= off["interior"] + 10, (name, on, off)
        results[name] = {"on": on, "off": off}
        ui.click(name)
    return results


def export_large(ui):
    ui.click("title_export")
    ui.click("export_size")
    ui.ed.drive("key", "f")
    ui.ed.drive("key", "f")
    return (ui.proof.OUT / ui.proof.PROJECT_NAME).with_suffix(".mp4")


def start_encoding(ui, target="export_go"):
    ui.click(target)
    return ui.wait(lambda: (state := ui.app())["exporting"] and state["exporting"]["stage"] == "video"
                   and state["exporting"]["progress"] > 0
                   and {"export_cancel", "export_progress"} <= state["geometry"]["targets"].keys()
                   and state, seconds=90)


def stop_encoding(ui, encoding):
    ui.ed.drive("click", *encoding["geometry"]["targets"]["export_cancel"], prime=False)
    click_export_confirmation(ui.proof, ui.ed, "export_confirm_cancel")
    ui.wait(lambda: ui.app()["exporting"] is None and ui.app()["status"] == "export cancelled", seconds=30)
    ui.wait(lambda: {"export_outcome", "export_done"} <= ui.targets().keys())
    assert not list(ui.proof.OUT.glob(".plastic-export-*"))
    ui.ed.close_export_result()
    return encoding["exporting"]["percent"]


def click_export_confirmation(proof, editor, target):
    def pending():
        state = proof.app()
        assert state["exporting"] and not state["exporting"]["cancelling"], state["status"]
        return state["geometry"]["targets"].get(target)

    editor.drive("click", *proof.wait_for(pending, seconds=5), prime=False)


@case("export-encoding")
def export_progress(ui):
    dest = export_large(ui)
    assert not dest.exists()
    progress = start_encoding(ui)["exporting"]
    assert progress["percent"] >= 15 and progress["elapsed"] > 0, progress
    expect_export_finished(ui, dest)
    return {"encoding": progress, "published": dest.name}


@case("export-keep-encoding")
def export_keep_encoding(ui):
    dest = export_large(ui)
    encoding = start_encoding(ui)
    ui.ed.drive("click", *encoding["geometry"]["targets"]["export_cancel"], prime=False)
    click_export_confirmation(ui.proof, ui.ed, "export_keep")
    ui.wait(lambda: "export_keep" not in ui.targets())
    expect_export_finished(ui, dest)
    probe = json.loads(ui.proof.run("ffprobe", "-v", "error", "-show_streams", "-of", "json", dest))
    video = next(stream for stream in probe["streams"] if stream["codec_type"] == "video")
    assert video["height"] == 1080 and float(video["duration"]) >= 9.9, video
    return {"during_progress": encoding["exporting"]["percent"], "duration": video["duration"]}


@case("export-status-warning-log")
def export_warning_and_log(ui):
    clip = ui.video()["items"][0]
    ui.seed({"op": "patch", "item": clip["id"],
             "set": {"end": TICKS, "audio": {"volume": 1600}}})
    before = ui.project()
    dest = (ui.proof.OUT / ui.proof.PROJECT_NAME).with_suffix(".mp4")
    ui.click("title_export")
    ui.click("export_go")
    if ui.wait(lambda: "warnings" if "export_anyway" in ui.targets() else
               "started" if ui.app()["exporting"] or "export_outcome" in ui.targets() else None) == "warnings":
        ui.click("export_anyway")
        ui.wait(lambda: "export_anyway" not in ui.targets())
    expect_export_finished(ui, dest)
    assert {"export_warnings", "export_log"} <= ui.targets().keys()
    logs = list((ui.proof.OUT / ui.proof.PROJECT_NAME / ".plastic").glob("export-*.log"))
    assert len(logs) == 1, logs
    log = logs[0].read_text()
    for required in (f"Output: {dest}", "Stage: Encoding video", "Frames: 24",
                     "Warning: Audio exceeded full scale", "Export complete"):
        assert required in log, log
    assert audio_rms(dest) > 0.35
    assert ui.project() == before and not ui.app()["dirty"]
    return {"warning": "audio exceeded full scale", "log": str(logs[0]), "frames": 24}


@case("export-failure-in-popover")
def export_failure(ui):
    dest = export_large(ui)
    start_encoding(ui)
    with dest.open("xb") as writer:
        writer.write(b"unrelated file")
    ui.wait(lambda: ui.app()["exporting"] is None and {"export_outcome", "export_done"} <= ui.targets().keys(),
            seconds=120)
    assert "export failed" in ui.app()["status"] and "export_reveal" not in ui.targets()
    assert dest.read_bytes() == b"unrelated file" and not list(ui.proof.OUT.glob(".plastic-export-*"))
    return {"status": ui.app()["status"], "colliding_file_preserved": True}


@case("export-cancel")
@case("export-cancel-preserves-destination")
def export_cancel(ui):
    dest = export_large(ui)
    fresh = stop_encoding(ui, start_encoding(ui))
    assert not dest.exists()
    dest.write_bytes(b"previous export")
    ui.click("title_export")
    ui.click("export_go")
    replacement = stop_encoding(ui, start_encoding(ui, "export_replace"))
    assert dest.read_bytes() == b"previous export"
    return {"fresh_progress": fresh, "replacement_progress": replacement, "original_preserved": True}


def conflicting_save(ui, resolution):
    ui.key("t")
    ui.ed.save()
    title = ui.app()["selection"]
    ui.click("scale_increase")
    ui.key("m")
    ui.seed({"op": "patch", "item": title, "set": {"text": "Outside title"}},
            {"op": "patch", "item": "clip", "set": {"name": "Outside clip"}})
    ui.wait(lambda: "changed outside plastic" in (ui.app()["status"] or ""))
    on_disk = ui.project()
    assert ui.item(title)["text"] == "Outside title" and ui.item("clip")["name"] == "Outside clip"
    ui.ed.save(wait=False)
    assert ui.app()["dirty"] and "⌘R takes theirs" in ui.app()["status"] and ui.project() == on_disk
    if resolution is None:
        return {"edit_on_disk": ui.item(title)["text"], "dirty": ui.app()["dirty"]}
    if resolution == "ours":
        ui.key("s", "cmd", "shift")
    else:
        ui.click("take_theirs")
        ui.wait(lambda: (ui.app()["status"] or "").startswith("took theirs"))
        assert ui.app()["dirty"]
        ui.ed.save()
    ui.wait(lambda: not ui.app()["dirty"])
    result = ui.item(title)
    assert result["text"] == ("Outside title" if resolution == "theirs" else "Title")
    scale = result["look"]["transform"]["scale"]
    assert math.isclose(scale, 1 if resolution == "theirs" else 1.05, abs_tol=1e-6), scale
    assert ui.item("clip")["name"] == "Outside clip" and [m["at"] for m in ui.project()["markers"]] == [4 * TICKS]
    return {"resolution": resolution, "text": result["text"], "scale": scale, "unrelated_edits_preserved": True}


case("conflicting-save-refused")(partial(conflicting_save, resolution=None))
case("conflict-keep-yours")(partial(conflicting_save, resolution="ours"))
case("take-theirs-keeps-unrelated-edits")(partial(conflicting_save, resolution="theirs"))


def enter_number(ui, target, number):
    value = f"{target}_value"
    ui.inspector_scroll(value)
    ui.click(value)
    ui.ed.drive("key", "a", "cmd")
    ui.ed.drive("text", str(number))
    ui.key("return")


def expect_playhead(ui, seconds):
    try:
        return ui.wait(lambda: (state := ui.app())["playhead"] == seconds and state, seconds=5)
    except AssertionError as error:
        raise AssertionError(f"expected playhead at {seconds}s, got {ui.app()['playhead']}s") from error


def audio_fades(kind, ui):
    if kind == "audio":
        source = ui.proof.OUT / "fade-audio.wav"
        ui.proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                     "sine=frequency=440:sample_rate=48000:duration=10", source)
        ui.proof.run(ui.proof.BIN / "plastic", "media", "add",
                     ui.proof.OUT / ui.proof.PROJECT_NAME, source, "--id", "fade-source")
        item = {"id": "fade-clip", "name": "Fades", "type": "audio", "media": "fade-source",
                "src_in": 0, "start": 0, "end": 10 * TICKS, "gain": {"volume": 65}}
        ui.seed({"op": "add_track", "id": "fade-track", "name": "Fades", "kind": "audio", "index": 0},
                {"op": "insert", "track": "fade-track", "item": item})
        row = next(n for n, t in enumerate(ui.project()["tracks"]) if t["id"] == "fade-track")
        identifier, gain = item["id"], "gain"
        ui.ed.select_clip(5, row, identifier)
    else:
        identifier, gain = ui.select_video(), "audio"
    project = ui.project()
    before = ui.item(identifier)
    assert "fade_in" not in before[gain] and "fade_out" not in before[gain]
    starts = (0.125, 5, 9.625)
    baseline = [audio_rms(ui.render(f"dry-{n}", at, 0.125)) for n, at in enumerate(starts)]
    assert min(baseline) > 0.02, baseline
    enter_number(ui, "fade_in", "0.625")
    ui.ed.save()
    fade_in_only = ui.project()
    assert ui.item(identifier) == dict(before, **{gain: dict(before[gain], fade_in=441_000_000)})
    ui.check_history(project, fade_in_only)
    enter_number(ui, "fade_out", "1.25")
    ui.ed.save()
    expected = dict(before[gain], fade_in=441_000_000, fade_out=882_000_000)
    assert ui.item(identifier) == dict(before, **{gain: expected}), ui.item(identifier)
    faded = [audio_rms(ui.render(f"faded-{n}", at, 0.125)) for n, at in enumerate(starts)]
    ratios = [edited / dry for edited, dry in zip(faded, baseline)]
    assert 0.15 < ratios[0] < 0.55 and 0.9 < ratios[1] < 1.1 and 0.1 < ratios[2] < 0.5, ratios
    ui.check_history(fade_in_only, ui.project())
    ui.seed({"op": "patch", "item": identifier, "set": {gain: {
        "fade_in_easing": "linear", "fade_out_easing": "ease-out",
    }}})
    with_fades = ui.project()
    enter_number(ui, "fade_in", "0")
    ui.ed.save()
    assert ui.item(identifier) == dict(before, **{gain: dict(before[gain], fade_out=882_000_000,
                                                            fade_out_easing="ease-out")}), ui.item(identifier)
    assert math.isclose(audio_rms(ui.render("clear-fade", starts[0], 0.125)), baseline[0], rel_tol=0.1)
    ui.check_history(with_fades, ui.project())
    without_fade_in = ui.project()
    enter_number(ui, "fade_in", "12")
    ui.ed.save()
    capped = ui.item(identifier)[gain]
    assert capped["fade_in"] == 8.75 * TICKS and capped["fade_out"] == expected["fade_out"], capped
    assert "fade_in_easing" not in capped and capped["fade_out_easing"] == "ease-out", capped
    ui.check_history(without_fade_in, ui.project())
    ui.seed({"op": "patch", "item": identifier, "set": {"end": TICKS // 20, gain: {
        "fade_in": None, "fade_out": None,
    }}})
    short_clip = ui.project()
    enter_number(ui, "fade_in", "1")
    ui.ed.save()
    assert ui.item(identifier)[gain]["fade_in"] == TICKS // 10, "a short clip has a 100 ms fade control"
    ui.check_history(short_clip, ui.project())
    return {"kind": kind, "both": expected, "cleared": "fade_in", "rms_ratios": ratios, "max_fade_in": 8.75}


for audio_kind in ("video", "audio"):
    case(f"inspector-{audio_kind}-fades")(partial(audio_fades, audio_kind))


@case("inspector-reverse-playback")
def reverse_playback(ui):
    ident = ui.video()["items"][0]["id"]
    speed = {"rate": 0.75, "source_end": 8 * TICKS, "reverse": False}
    ui.seed({"op": "patch", "item": ident, "set": {"src_in": TICKS // 2, "speed": speed}})
    ui.select_video()
    project = ui.project()
    before = ui.item(ident)
    assert before["speed"] == speed
    forward = ui.frame("forward", 1).rgb(160, 90)
    assert forward[0] > 200 and forward[2] < 30, forward
    ui.inspector_scroll("clip_reverse")
    ui.click("clip_reverse")
    ui.ed.save()
    assert ui.item(ident) == dict(before, speed=dict(speed, reverse=True)), ui.item(ident)
    backward = ui.frame("reverse", 1).rgb(160, 90)
    assert backward[2] > 200 and backward[0] < 30, backward
    ui.check_history(project, ui.project())
    reversed_project = ui.project()
    ui.inspector_scroll("clip_reverse")
    ui.click("clip_reverse")
    ui.ed.save()
    assert ui.item(ident) == before, ui.item(ident)
    assert ui.frame("forward-restored", 1).rgb(160, 90) == forward
    ui.check_history(reversed_project, project)
    return {"rate": speed["rate"], "source_end": speed["source_end"], "pixels": [forward, backward]}


@case("inspector-selection-visibility")
def selection_visibility(ui):
    title, caption = select_title_and_caption(ui, title_at=2.5)
    selection = {title["id"], caption["id"]}
    row = next(i for i, t in enumerate(ui.project()["tracks"]) if title in t["items"])
    ui.ed.drive("click", ui.ed.x(3), ui.ed.row_y(row))
    ui.ed.settle()
    assert ui.app()["selection"] == title["id"], "Mouse-up changed the focused clip without a drag"
    assert set(ui.app()["selections"]) == selection
    before = ui.project()
    at = max(title["start"] / TICKS, caption["start"] / TICKS) + 0.25
    visible = ui.frame("visible", at)
    ui.inspector_scroll("clip_visibility")
    ui.click("clip_visibility")
    ui.ed.save()
    assert set(ui.app()["selections"]) == selection and ui.app()["selection"] == title["id"]
    for track in before["tracks"]:
        for item in track["items"]:
            wanted = dict(item, hidden=True) if item["id"] in selection else item
            assert ui.item(item["id"]) == wanted, ui.item(item["id"])
    hidden = ui.frame("hidden", at)
    assert changed_pixels(visible, hidden, y_range=range(0, 50, 2)) > 8, "caption still paints"
    assert changed_pixels(visible, hidden, y_range=range(55, 125, 2)) > 8, "title still paints"
    ui.check_history(before, ui.project())
    hidden_project = ui.project()
    ui.inspector_scroll("clip_visibility")
    ui.click("clip_visibility")
    ui.ed.save()
    assert ui.project() == before
    assert ui.app()["selection"] == title["id"]
    assert ui.frame("shown-again", at).pixels == visible.pixels
    ui.check_history(hidden_project, before)
    return {"hidden_and_restored": sorted(selection)}


@case("inspector-reset-colour")
def reset_colour(ui):
    ident = ui.video()["items"][0]["id"]
    rgb = {"r": 0.125, "g": 0, "b": 0}
    grade = {"offset": rgb, "lift": rgb, "gamma": rgb, "gain": rgb, "saturation": 0.5}
    ui.seed({"op": "patch", "item": ident, "set": {"look": {
        "transform": {"x": 25}, "opacity": 0.75,
    }}})
    neutral = ui.frame("before-grade", 5)
    ui.seed({"op": "patch", "item": ident, "set": {"look": {
        "color": {"sliders": {"exposure": -1.25, "contrast": 20}, "wheels": grade},
        "grade": grade,
    }}})
    ui.select_video()
    project = ui.project()
    before = ui.item(ident)
    assert before["look"]["color"]["sliders"]["exposure"] == -1.25
    graded = ui.frame("graded", 5)
    ui.key("g")
    ui.click("colour_actions")
    ui.click("colour_reset")
    ui.ed.save()
    look = {key: value for key, value in before["look"].items() if key not in ("color", "grade")}
    assert ui.item(ident) == dict(before, look=look), ui.item(ident)
    cleared = ui.frame("neutral", 5)
    assert changed_pixels(graded, cleared) > 2000
    assert cleared.pixels == neutral.pixels, "reset did not restore the ungraded frame"
    ui.check_history(project, ui.project())
    return {"cleared": ["sliders", "wheels", "legacy grade"], "opacity": look["opacity"]}


@case("inspector-corner-radius")
def corner_radius(ui):
    ident = ui.select_video()
    project = ui.project()
    before = ui.item(ident)
    assert before["look"]["radius_px"] == 0
    size = (640, 360)
    square = ui.frame("square", 5, size=size)
    enter_number(ui, "corner_radius", "125")
    ui.ed.save()
    rounded = ui.frame("rounded", 5, size=size)
    # At this diagonal point, a 100 px radius still leaves the source visible.
    assert square.rgb(33, 326)[1] > 180 and max(rounded.rgb(33, 326)) < 30, rounded.rgb(33, 326)
    assert rounded.rgb(320, 180) == square.rgb(320, 180)
    assert ui.item(ident) == dict(before, look=dict(before["look"], radius_px=125)), ui.item(ident)
    radius_125 = ui.project()
    ui.check_history(project, radius_125)
    enter_number(ui, "corner_radius", "600")
    ui.ed.save()
    assert ui.item(ident) == dict(before, look=dict(before["look"], radius_px=500)), ui.item(ident)
    capped = ui.frame("capped-radius", 5, size=size)
    assert rounded.rgb(45, 314)[1] > 180 and max(capped.rgb(45, 314)) < 30, capped.rgb(45, 314)
    ui.check_history(radius_125, ui.project())
    ui.key("t")
    ui.ed.save()
    title = ui.app()["selection"]
    ui.seed({"op": "patch", "item": title, "set": {"style": {"background_color": "#101010",
                                                           "background_padding": 24}}})
    project = ui.project()
    at = ui.item(title)["start"] / TICKS + 0.25
    square = ui.frame("square-title", at)
    enter_number(ui, "corner_radius", "125")
    ui.ed.save()
    assert ui.item(title)["look"]["radius_px"] == 50, ui.item(title)
    assert changed_pixels(square, ui.frame("rounded-title", at)) > 20
    ui.check_history(project, ui.project())
    return {"video_radius_px": [125, 500], "title_radius_px": 50}


@case("inspector-graphic-has-no-corner-radius")
def graphic_corner_radius(ui):
    ui.select_video()
    assert "corner_radius_value" in ui.targets(), "The video Clip inspector must have a radius control"
    code = ui.proof.OUT / "solid.tsx"
    write_solid_graphic(code, "lime")
    ui.proof.run(ui.proof.BIN / "plastic", "graphic", ui.proof.OUT / ui.proof.PROJECT_NAME,
                 code, "--at", "6", "--duration", "2")
    ui.wait(lambda: ui.app()["status"] == "reloaded external edits")
    row, ident = next((row, item["id"]) for row, track in enumerate(ui.project()["tracks"])
                      for item in track["items"] if item["type"] == "code")
    ui.ed.select_clip(7, row, ident)
    ui.wait(lambda: "opacity_value" in ui.targets() and "graphics_editor" in ui.targets())
    assert "corner_radius_value" not in ui.targets(), "The Graphic inspector offers a radius the renderer ignores"
    original = ui.frame("graphic-default", 7)
    ui.seed({"op": "patch", "item": ident, "set": {"look": {"radius_px": 100}}})
    assert original.rgb(3, 176)[1] > 180, "The solid graphic must reach the corner"
    assert ui.frame("graphic-with-radius", 7).pixels == original.pixels
    return {"graphic_radius_control": False, "corner_pixel": original.rgb(3, 176)}


@case("inspector-opacity-and-blend")
def opacity_and_blend(ui):
    front = ui.video()["items"][0]
    ident = front["id"]
    ui.seed({"op": "add_track", "id": "blend-backdrop", "name": "Backdrop", "kind": "video",
             "index": ui.proof.video_row() + 1},
            {"op": "insert", "track": "blend-backdrop", "item": dict(front, id="other-image",
             src_in=TICKS, end=9 * TICKS)})
    ui.select_video()
    original = ui.project()
    before = ui.item(ident)
    full = ui.frame("opaque", 4)
    enter_number(ui, "opacity", "60")
    ui.ed.save()
    translucent = ui.frame("translucent", 4)
    assert changed_pixels(full, translucent) > 100
    ui.check_history(original, ui.project())
    previous_project = ui.project()
    previous_frame = translucent
    modes = ("multiply", "screen", "overlay", "darken", "lighten", "color-dodge", "color-burn", "normal")
    for mode in modes:
        ui.inspector_scroll("clip_blend")
        ui.click("clip_blend")
        ui.click("clip_blend:" + mode.replace("-", " ").title())
        ui.ed.save()
        result = ui.item(ident)
        assert math.isclose(result["look"]["opacity"], 0.6, abs_tol=1e-6), result
        look = dict(before["look"], opacity=result["look"]["opacity"])
        if mode != "normal":
            look["blend"] = mode
        assert result == dict(before, look=look), result
        frame = ui.frame(f"blend-{mode}", 4)
        assert changed_pixels(previous_frame, frame) > 100, mode
        previous_frame = frame
        current_project = ui.project()
        ui.check_history(previous_project, current_project)
        previous_project = current_project
    assert previous_frame.pixels == translucent.pixels
    return {"opacity": 0.6, "blend_modes": modes}


@case("inspector-title-spacing")
def title_spacing(ui):
    ui.key("t")
    ui.ed.save()
    ident = ui.app()["selection"]
    ui.seed({"op": "patch", "item": ident, "set": {"text": "Wide letters\nSecond row"}})
    original = ui.project()
    before = ui.item(ident)
    at = before["start"] / TICKS + 0.25
    baseline = ui.frame("default-spacing", at)
    enter_number(ui, "line_height", "1.75")
    ui.ed.save()
    spaced_lines = ui.frame("line-height", at)
    assert changed_pixels(baseline, spaced_lines) > 30, "line height did not change the multiline title"
    ui.check_history(original, ui.project())
    line_height_only = ui.project()
    enter_number(ui, "letter_spacing", "-3.5")
    ui.ed.save()
    expected = dict(before["style"], line_height=1.75, letter_spacing=-3.5)
    assert ui.item(ident) == dict(before, style=expected), ui.item(ident)
    assert changed_pixels(spaced_lines, ui.frame("letter-spacing", at)) > 10
    ui.check_history(line_height_only, ui.project())
    for target, low, high in (("line_height", 0.5, 3), ("letter_spacing", -10, 50)):
        for typed, limit in ((-100, low), (100, high)):
            previous = ui.project()
            enter_number(ui, target, typed)
            ui.ed.save()
            assert ui.item(ident)["style"][target] == limit, (target, limit, ui.item(ident))
            ui.check_history(previous, ui.project())
    return {"line_height": 1.75, "letter_spacing": -3.5}


@case("inspector-selected-title-style")
def selected_title_style(ui):
    ui.key("t")
    ui.ed.save()
    first = ui.item(ui.app()["selection"])
    track = next(t for t in ui.project()["tracks"] if first in t["items"])
    second = dict(first, id="early-title", start=TICKS, end=3 * TICKS)
    locked = dict(first, id="locked-title", start=7 * TICKS, end=9 * TICKS)
    ui.seed({"op": "insert", "track": track["id"], "item": second},
            {"op": "add_track", "id": "locked-titles", "name": "Locked titles", "kind": "video", "index": 1},
            {"op": "insert", "track": "locked-titles", "item": locked},
            {"op": "set_track", "track": "locked-titles", "locked": True})
    rows = {t["id"]: n for n, t in enumerate(ui.project()["tracks"])}
    ui.ed.select_clip(8, rows["locked-titles"], locked["id"], extend=True)
    ui.ed.select_clip(2, rows[track["id"]], second["id"], extend=True)
    ui.ed.settle()
    ids = (first["id"], second["id"])
    all_ids = set(ids) | {locked["id"]}
    primary = second["id"]
    assert ui.app()["selection"] == primary and set(ui.app()["selections"]) == all_ids, "fixture selection"
    locked_before = ui.item(locked["id"])
    original = ui.project()
    times = tuple(item["start"] / TICKS + 0.5 for item in (first, second))
    unspaced = [ui.frame(f"title-before-{n}", at) for n, at in enumerate(times)]
    enter_number(ui, "letter_spacing", "16")
    ui.ed.save()
    for n, (ident, at, frame) in enumerate(zip(ids, times, unspaced)):
        assert ui.item(ident)["style"]["letter_spacing"] == 16, ident
        assert changed_pixels(frame, ui.frame(f"title-after-{n}", at)) > 30, ident
    assert set(ui.app()["selections"]) == all_ids and ui.app()["selection"] == primary, "spacing changed selection"
    assert ui.item(locked["id"]) == locked_before
    spaced = ui.project()
    ui.check_history(original, spaced)
    enter_colour(ui, "shadow_colour", "#FF00CC")
    ui.ed.save()
    assert all(ui.item(ident)["style"]["shadow_color"] == "#FF00CC" for ident in ids), "shadow edit missed a title"
    assert ui.item(locked["id"]) == locked_before
    shadowed = ui.project()
    ui.check_history(spaced, shadowed)
    before_blur = [ui.frame(f"before-batch-shadow-{n}", at) for n, at in enumerate(times)]
    enter_number(ui, "shadow_blur", "75")
    ui.ed.save()
    blurred = ui.project()
    after_blur = [ui.frame(f"after-batch-shadow-{n}", at) for n, at in enumerate(times)]
    for ident, before, after in zip(ids, before_blur, after_blur):
        assert ui.item(ident)["style"]["shadow_blur"] == 50, ("batch shadow limit", ident)
        assert changed_pixels(before, after, threshold=7) > 30, ("batch shadow render", ident)
    assert ui.item(locked["id"]) == locked_before

    def observe_blur(phase):
        expected = before_blur if phase == "undo" else after_blur
        for n, (at, frame) in enumerate(zip(times, expected)):
            expect_same_frame(ui.frame(f"batch-shadow-{phase}-{n}", at), frame)

    ui.check_history(shadowed, blurred, observe=observe_blur)
    ui.seek(times[0])
    ui.inspector_scroll("opacity_slider", delta=-60)
    # A wheel event can leave the pointer on a numeric tooltip over the viewer.
    # Keep transient hover chrome out of both pixel baselines.
    neutral_pointer = (10, ui.geometry()["viewport"][1] / 2)
    ui.ed.drive("move", *neutral_pointer)
    opaque_viewer = ui.viewer_samples("before-opacity-drag", grid=40)
    x, y = ui.targets()["opacity_slider"]
    try:
        ui.ed.drive("drag-hold", x, y, x - 18, y)
        draft_viewer = ui.viewer_samples("during-opacity-drag", grid=40)
        changed = sum(max(abs(a - b) for a, b in zip(before, after)) > 25
                      for before, after in zip(opaque_viewer, draft_viewer))
        assert changed > 5, f"opacity draft missed the other title: {changed} changed samples"
        assert not ui.app()["dirty"] and ui.project() == blurred
    finally:
        try:
            ui.key("escape")
        finally:
            ui.ed.drive("release", x - 18, y)
    ui.ed.drive("move", *neutral_pointer)
    assert ui.viewer_samples("after-opacity-cancel", grid=40) == opaque_viewer
    assert not ui.app()["dirty"] and ui.project() == blurred

    ui.inspector_scroll("opacity_value", delta=-60)
    for target, key, expected in (("opacity", "opacity", 0.5), ("clip_blend", "blend", "multiply")):
        previous = ui.project()
        before = [ui.frame(f"before-{key}-{n}", at) for n, at in enumerate(times)]
        if key == "opacity":
            enter_number(ui, target, "50")
        else:
            ui.inspector_scroll(target)
            ui.click(target)
            ui.click(f"{target}:{expected.title()}")
        ui.ed.save()
        for n, (ident, at, frame) in enumerate(zip(ids, times, before)):
            assert ui.item(ident)["look"][key] == expected, (ident, key)
            assert changed_pixels(frame, ui.frame(f"after-{key}-{n}", at)) > 30, (ident, key)
        assert ui.item(locked["id"]) == locked_before
        assert set(ui.app()["selections"]) == all_ids and ui.app()["selection"] == primary
        ui.check_history(previous, ui.project())
    remaining = {primary, locked["id"]}
    ui.ed.drive("click", ui.ed.x(times[0]), ui.ed.row_y(rows[track["id"]]), "cmd")
    ui.wait(lambda: set(ui.app()["selections"]) == remaining)
    focus_x = ui.ed.x(second["end"] / TICKS - 0.25)
    assert focus_x >= ui.geometry()["timeline"]["label_width"]
    ui.ed.drive("click", focus_x, ui.ed.row_y(rows[track["id"]]))
    ui.wait(lambda: ui.app()["selection"] == primary)
    assert not ui.app()["dirty"]
    previous = ui.project()
    enter_number(ui, "opacity", "-20")
    ui.ed.save()
    assert ui.item(primary)["look"]["opacity"] == 0
    assert ui.item(locked["id"]) == locked_before
    assert set(ui.app()["selections"]) == remaining, "opacity dropped the locked title from the selection"
    ui.check_history(previous, ui.project())
    assert set(ui.app()["selections"]) == remaining
    return {"styled": ids, "locked_unchanged": locked["id"], "shared_look": ["opacity", "blend"],
            "previewed_before_release": True}


def enter_colour(ui, target, colour):
    ui.inspector_scroll(target)
    ui.click(target)
    if colour:
        ui.ed.dialog_text(colour)
    else:
        ui.wait(lambda: ui.app().get("prompt"))
        ui.key("a", "cmd")
        ui.key("backspace")
        ui.key("return")
        ui.wait(lambda: ui.app().get("prompt") is None)


@case("inspector-title-background")
def title_background(ui):
    ui.key("t")
    ui.ed.save()
    ident = ui.app()["selection"]
    ui.seed({"op": "patch", "item": ident, "set": {"style": {"font_size": 120, "background_padding": 18}}})
    at = ui.item(ident)["start"] / TICKS + 0.25
    before, frame = ui.project(), ui.frame("title-default", at)

    def edit(name, change):
        nonlocal before, frame
        change()
        ui.ed.save()
        previous, after = frame, ui.frame(name, at)
        saved = ui.project()
        ui.check_history(before, saved, observe=lambda phase:
                         expect_same_frame(ui.frame(f"{name}-{phase}", at), previous if phase == "undo" else after))
        before, frame = saved, after
        return after

    def pixels_with(image, match):
        return [(x, y) for x in range(90, 230) for y in range(40, 140) if match(*image.rgb(x, y))]

    filled = edit("title-fill", lambda: enter_colour(ui, "title_fill_colour", "#FF00FF"))
    assert len(pixels_with(filled, lambda r, g, b: r > 180 and g < 65 and b > 180)) > 20
    green = edit("title-background", lambda: enter_colour(ui, "title_background_colour", "#00FF00"))
    green_pixels = pixels_with(green, lambda r, g, b: g > 220 and r < 30 and b < 30)
    assert len(green_pixels) > 400, "background colour did not paint a green box"
    faded = edit("title-background-opacity", lambda: enter_number(ui, "title_background_opacity", 50))
    faded_pixels = [(x, y) for x, y in green_pixels if 105 < faded.rgb(x, y)[1] < 150]
    assert len(faded_pixels) > 0.9 * len(green_pixels), "50% opacity did not dim the green box"
    ui.inspector_scroll("corner_radius_value", delta=-60)
    rounded = edit("title-background-radius", lambda: enter_number(ui, "corner_radius", 36))
    clipped = sum(rounded.rgb(x, y)[1] < 40 for x, y in faded_pixels)
    assert 20 < clipped < len(faded_pixels) // 2, ("radius must cut only the corners", clipped)
    return {"green_pixels": len(green_pixels), "half_opacity_pixels": len(faded_pixels), "rounded_pixels": clipped}


def title_paint(group, values, ui):
    ui.key("t")
    ui.ed.save()
    ident = ui.app()["selection"]
    style = {"font_size": 48, **({"stroke_width": 4} if group == "outline" else {"shadow_x": 12, "shadow_y": 12})}
    ui.seed({"op": "patch", "item": ident, "set": {"style": style}})
    original = ui.project()
    before = ui.item(ident)
    at = before["start"] / TICKS + 0.25
    baseline = ui.frame("default-paint", at)
    colour = "#FF00CC80"
    enter_colour(ui, f"{group}_colour", colour)
    ui.ed.save()
    previous = ui.project()
    assert previous != original, f"{group} color was not saved"
    frame = ui.frame("paint-colour", at)
    assert changed_pixels(baseline, frame, threshold=10) > 15, group
    ui.check_history(original, previous)
    for n, (target, prop, entered, value) in enumerate(values):
        enter_number(ui, target, entered)
        ui.ed.save()
        assert ui.item(ident)["style"][prop] == value, (f"single-title {group} value", target, ui.item(ident))
        painted = ui.frame(f"{target}-{n}", at)
        threshold = 6 if prop == "shadow_blur" else 10
        assert changed_pixels(frame, painted, threshold=threshold) > 15, target
        edited = ui.project()
        observe = None
        if prop == "shadow_blur":
            def observe(phase):
                expect_same_frame(ui.frame(f"{target}-{n}-{phase}", at), frame if phase == "undo" else painted)
        ui.check_history(previous, edited, observe=observe)
        previous, frame = edited, painted
    expected = dict(before["style"], **{prop: value for _, prop, _, value in values})
    expected["stroke_color" if group == "outline" else "shadow_color"] = colour
    assert ui.item(ident) == dict(before, style=expected), ui.item(ident)
    return {"colour": colour, **{prop: value for _, prop, _, value in values}}


case("inspector-title-outline")(partial(title_paint, "outline", (("outline_width", "stroke_width", 35, 20),)))
case("inspector-title-shadow")(partial(title_paint, "shadow", (
    ("shadow_x", "shadow_x", -75, -75), ("shadow_y", "shadow_y", 75, 75),
    ("shadow_blur", "shadow_blur", 17.6, 18),
    ("shadow_blur", "shadow_blur", 75, 40),
)))


def select_shader(ui, with_matte=False):
    shader = {"id": "proof-mix", "name": "Shader mix", "type": "shader",
              "start": 0, "end": 10 * TICKS, "source": "void main(){fragColor=vec4(1.,0.,1.,1.);}"}
    ops = [{"op": "add_track", "id": "mix-track", "name": "Effects", "kind": "video", "index": 0},
           {"op": "insert", "track": "mix-track", "item": shader}]
    if with_matte:
        path = ui.proof.OUT / "half-matte.mp4"
        ui.proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                     "color=black:s=320x180:r=24:d=10,drawbox=x=0:y=0:w=160:h=180:color=white:t=fill",
                     "-c:v", "libx264", "-threads", "2", path)
        ui.proof.run(ui.proof.BIN / "plastic", "media", "add", ui.proof.OUT / ui.proof.PROJECT_NAME,
                     path, "--id", "half-matte")
        source = ui.video()["items"][0]
        cutout = dict(source, id="subject-cutout",
                      look=dict(source["look"], matte={"media": "half-matte", "first": 0}))
        ops.extend([{"op": "add_track", "id": "subject-track", "name": "Subject", "kind": "video", "index": 1},
                    {"op": "insert", "track": "subject-track", "item": cutout}])
    ui.seed(*ops)
    row = next(n for n, track in enumerate(ui.project()["tracks"]) if track["id"] == "mix-track")
    ui.ed.select_clip(5, row, shader["id"])
    ui.click("graphics_editor")
    return shader["id"]


def reset_shader_parameters(ui):
    target = "shader_reset_parameters"
    try:
        ui.inspector_scroll(target, delta=-60)
    except AssertionError as error:
        raise AssertionError(f"{target} did not appear for edited parameters") from error
    ui.click(target)
    ui.wait(lambda: ui.app()["dirty"], seconds=35)
    ui.ed.save()


@case("shader-reset-authored-defaults")
def shader_reset_authored_defaults(ui):
    ident = "authored-shader"
    composition = {
        "source": "void main(){fragColor=vec4(v_uv.x < 0.75 ? vec3(tint.r,strength,tint.b) : vec3(keep,untouched,keep),1.);}",
        "params": {"keep": 1, "strength": 0, "tint": [1, 0, 0], "untouched": 0.5},
        "defaults": {"strength": 1, "tint": [0, 0, 1]},
        "controls": {"strength": {"min": 0, "max": 1, "step": 0.25}},
        "fadeIn": 1,
        "fadeOut": 1,
    }
    track = (f'<track id="authored-effects" name="Authored effects" kind="video">\n'
             f'<shader id="{ident}" name="Authored shader" start={{0}} end={{10}} '
             f'shaderComposition={{{json.dumps(composition)}}} />\n</track>\n')
    source = ui.source_tsx()
    assert "<track " in source
    ui.apply_tsx(source.replace("<track ", track + "<track ", 1))
    # TSX rejects malformed defaults; an older saved project can still contain one.
    ui.seed({"op": "patch", "item": ident, "set": {
        "unsupported": {"shaderComposition": {"defaults": {"untouched": [1, 0]}}},
    }})
    row = next(i for i, t in enumerate(ui.project()["tracks"]) if t["id"] == "authored-effects")
    ui.ed.select_clip(5, row, ident)
    ui.click("graphics_editor")

    def painted(name, expected):
        frame = ui.frame(name, 5)
        rgb, unchanged = frame.rgb(80, 90), frame.rgb(280, 90)
        for actual, wanted in ((rgb, expected), (unchanged, (255, 128, 255))):
            assert max(abs(a - b) for a, b in zip(actual, wanted)) < 20, (name, actual, wanted)
        return rgb

    original = ui.project()
    before = ui.item(ident)
    painted("authored-current", (255, 0, 0))
    ui.inspector_scroll("shader_param_4_1")
    ui.click("shader_param_4_1")
    ui.wait(lambda: ui.app()["dirty"], seconds=35)
    ui.ed.save()
    adjusted = ui.project()
    assert ui.item(ident)["params"]["strength"] == [0.25]
    painted("authored-adjusted", (255, 64, 0))
    ui.check_history(original, adjusted, observe=lambda phase: painted(
        "adjust-" + phase, (255, 0 if phase == "undo" else 64, 0)))

    reset_shader_parameters(ui)
    reset = ui.project()
    expected = dict(before["params"], strength=[1], tint=[0, 0, 1])
    pixels = painted("authored-reset", (0, 255, 255))
    assert ui.item(ident) == dict(before, params=expected), ui.item(ident)
    assert "shader_reset_parameters" not in ui.targets(), "Reset stays enabled at the defaults"
    ui.check_history(adjusted, reset, observe=lambda phase: painted(
        "reset-" + phase, (255, 64, 0) if phase == "undo" else (0, 255, 255)))
    return {"defaults": expected, "reset_pixel": pixels}


@case("shader-reset-preset-defaults")
def shader_reset_preset_defaults(ui):
    ident = select_shader(ui)
    ui.seed({"op": "patch", "item": ident, "set": {
        "params": {"balance": [0.75]},
        "unsupported": {"shaderComposition": {"defaults": {"balance": 1}}},
    }})
    original = ui.project()
    before = ui.frame("before-preset", 5)
    ui.click("shader_presets")
    ui.wait(lambda: "shader_preset_duotone" in ui.targets())
    ui.click("shader_preset_duotone")
    ui.wait(lambda: ui.app()["dirty"], seconds=35)
    ui.ed.save()
    preset = ui.project()
    initial = ui.frame("preset", 5)
    assert changed_pixels(before, initial) > 500, "Duotone did not replace the inherited shader"
    ui.check_history(original, preset)
    assert "shader_reset_parameters" not in ui.targets(), "Previous shader defaults leaked into Duotone"

    def type_value(value):
        ui.inspector_scroll("shader_param_3_value")
        ui.click("shader_param_3_value")
        ui.ed.dialog_text(value)
        ui.ed.save()

    type_value("90")
    edited = ui.project()
    tinted = ui.frame("preset-adjusted", 5)
    assert changed_pixels(initial, tinted) > 500, "The balance edit did not change Duotone"
    ui.check_history(preset, edited)
    reset_shader_parameters(ui)
    reset = ui.project()
    assert ui.item(ident)["params"]["balance"] == [0.5]
    assert ui.frame("preset-restored", 5).pixels == initial.pixels
    ui.check_history(edited, reset, observe=lambda phase:
                     expect_same_frame(ui.frame("preset-" + phase, 5), tinted if phase == "undo" else initial))
    return {"balance": [0.5, 0.9, 0.5]}


def expect_same_frame(actual, expected):
    assert actual.pixels == expected.pixels, "Rendered pixels do not match the reference frame"


@case("inspector-effect-amount")
def effect_amount(ui):
    dry = ui.frame("no-effect", 5)
    ident = select_shader(ui)
    original = ui.project()
    before = ui.item(ident)
    assert before["amount"] == 1
    full = ui.frame("full-effect", 5)
    assert full.rgb(160, 90)[0] > 220 and full.rgb(160, 90)[2] > 220
    ui.inspector_scroll("shader_param_0_value")
    ui.click("shader_param_0_value")
    ui.ed.dialog_text("37")
    ui.ed.save()
    after = ui.item(ident)
    assert math.isclose(after["amount"], 0.37, abs_tol=1e-6), after
    assert after == dict(before, amount=after["amount"]), after
    mixed = ui.frame("partial-effect", 5)
    assert changed_pixels(full, mixed) > 3000, "the shader must no longer cover the entire source"
    for x, y in ((80, 45), (240, 45), (80, 135), (240, 135)):
        rgb = mixed.rgb(x, y)
        expected = [0.63 * a + 0.37 * b for a, b in zip(dry.rgb(x, y), full.rgb(x, y))]
        assert max(abs(a - b) for a, b in zip(rgb, expected)) < 25, (x, y, rgb, expected)
    ui.check_history(original, ui.project())
    partial_amount = ui.project()
    for entered, capped in (("150", 1), ("-10", 0)):
        ui.click("shader_param_0_value")
        ui.ed.dialog_text(entered)
        ui.ed.save()
        assert ui.item(ident)["amount"] == capped
        ui.check_history(partial_amount, ui.project())
        partial_amount = ui.project()
    return {"amount": after["amount"], "bounds": [0, 1]}


@case("inspector-effect-region")
def effect_region(ui):
    ident = select_shader(ui, with_matte=True)
    before = ui.item(ident)
    assert before["region"] == "all"
    previous = ui.project()
    regions = ("subject", "background", "all")
    painted = []
    for region in regions:
        ui.inspector_scroll("shader_region")
        ui.click("shader_region")
        ui.ed.save()
        assert ui.item(ident) == dict(before, region=region), ui.item(ident)
        frame = ui.frame(f"region-{region}", 5)
        def is_magenta(rgb):
            r, g, b = rgb
            return r > 220 and g < 30 and b > 220
        halves = tuple(is_magenta(frame.rgb(x, 90)) for x in (80, 240))
        assert halves == (region != "background", region != "subject"), (region, halves)
        painted.append(halves)
        edited = ui.project()
        ui.check_history(previous, edited)
        previous = edited
    return {"regions": dict(zip(regions, painted))}


@case("caption-seek-to-start")
def caption_seek(ui):
    caption = select_caption(ui)
    before = ui.project()
    hidden = ui.prepare_navigation_history()
    ui.seek(5)
    ui.click("caption_words_editor")
    before_frame = ui.viewer_samples("caption-before-seek")
    ui.click("caption_seek")
    expect_playhead(ui, 2)
    state = ui.wait(lambda: (s := ui.app())["shown_frame"] == s["frame"] and s)
    assert state["selection"] == caption["id"] and not state["dirty"] and ui.project() == before
    assert ui.viewer_samples("caption-at-start") != before_frame
    ui.check_navigation_history(before, hidden)
    return {"playhead": state["playhead"], "caption": caption["id"]}


@case("caption-style-colours")
def caption_colours(ui):
    ident = select_caption(ui)["id"]
    ui.seed({"op": "patch", "item": ident, "set": {"style": {"preset": "subtitle"}}})
    before = ui.item(ident)
    ui.click("caption_style")
    frame = ui.frame("default-caption", 2.5)
    for target, colour in (("caption_text_colour", "#BBCDEF"), ("caption_spoken_colour", "#34DE56")):
        previous = ui.project()
        enter_colour(ui, target, colour)
        ui.ed.save()
        painted = ui.frame(target, 2.5)
        assert changed_pixels(frame, painted, y_range=range(0, 65), threshold=12) > 5, target
        ui.check_history(previous, ui.project())
        frame = painted
    foreground_coloured = ui.project()
    expected = dict(before["style"], highlight="#34DE56")
    expected["overrides"] = dict(ui.item(ident)["style"]["overrides"], text_color="#BBCDEF")
    enter_colour(ui, "caption_background_colour", "#135790")
    ui.ed.save()
    opaque = ui.frame("background-opaque", 2.5)
    assert changed_pixels(frame, opaque, y_range=range(0, 65)) > 20, "No box on an unboxed caption preset"
    expected["overrides"].update(background_color="#135790", background_opacity=1.0)
    assert ui.item(ident) == dict(before, style=expected), ui.item(ident)
    full_background = ui.project()
    ui.check_history(foreground_coloured, full_background)
    enter_colour(ui, "caption_background_colour", "#13579080")
    ui.ed.save()
    translucent = ui.frame("background-half-alpha", 2.5)
    expected["overrides"]["background_opacity"] = ui.item(ident)["style"]["overrides"]["background_opacity"]
    assert math.isclose(expected["overrides"]["background_opacity"], 128 / 255, abs_tol=1e-6), expected
    assert ui.item(ident) == dict(before, style=expected), ui.item(ident)
    source = ui.source_tsx()
    assert 'captionBackgroundColor="#135790"' in source, source
    opacity, _ = json.JSONDecoder().raw_decode(source.split("captionBackgroundOpacity={", 1)[1])
    assert math.isclose(opacity, 128 / 255, abs_tol=1e-6), opacity
    samples = [(frame.rgb(x, y), opaque.rgb(x, y), translucent.rgb(x, y))
               for x in range(320) for y in range(65)]
    box = [(dry, full, half) for dry, full, half in samples
           if max(abs(a - b) for a, b in zip(dry, full)) > 70]
    half_blended = sum(max(abs(c - (a + b) / 2) for a, b, c in zip(dry, full, half)) < 20
                       for dry, full, half in box)
    assert len(box) > 20 and half_blended >= 0.8 * len(box), (len(box), half_blended)
    half_background = ui.project()
    ui.check_history(full_background, half_background)
    enter_colour(ui, "caption_background_colour", "")
    ui.ed.save()
    assert ui.project() == foreground_coloured, ui.item(ident)
    assert ui.frame("background-cleared", 2.5).pixels == frame.pixels
    ui.check_history(half_background, foreground_coloured)
    return {"text_color": "#BBCDEF", "highlight": "#34DE56", "background_color": ["#135790", None],
            "half_blended_pixels": half_blended}


@case("caption-style-apply-all")
def caption_apply_all(ui):
    caption = caption_fixture(ui)
    ident = caption["id"]
    style = {"preset": "subtitle", "position": "top", "highlight": "#12AB34",
             "overrides": {"font_size": 53, "text_color": "#ABBCCD", "source_segment_ids": ["source-segment"],
                           "blend": "screen", "crop": {"right": 0.5}}}
    other_words = [{"text": "different", "start": 0, "end": TICKS // 2}]
    other_style = dict(caption["style"], position="center",
                       overrides={"font_size": 25, "italic": True, "blend": "multiply", "crop": {"left": 0.25},
                                  "source_segment_ids": ["destination-segment"]},
                       segments=[{"text": "different", "start": 0, "end": TICKS // 2, "words": other_words}])
    other = dict(caption, id="other-caption", text="different", start=6 * TICKS, end=9 * TICKS,
                 words=other_words, style=other_style)
    locked = dict(other, id="locked-caption", style=dict(other_style, overrides=dict(
        other_style["overrides"], source_segment_ids=["locked-segment"])))
    ui.seed({"op": "patch", "item": ident, "set": {"style": style}},
            {"op": "insert", "track": "ui-captions", "item": other},
            {"op": "add_track", "id": "locked-captions", "name": "Locked captions", "kind": "caption", "index": 1},
            {"op": "insert", "track": "locked-captions", "item": locked},
            {"op": "set_track", "track": "locked-captions", "locked": True})
    rows = {track["id"]: n for n, track in enumerate(ui.project()["tracks"])}
    ui.ed.select_clip(7, rows["locked-captions"], locked["id"])
    ui.ed.select_clip(3, rows["ui-captions"], ident, extend=True)
    selection = {ident, locked["id"]}
    assert set(ui.app()["selections"]) == selection, "fixture selection"
    chosen, before, locked_before = (ui.item(key) for key in (ident, other["id"], locked["id"]))
    assert chosen["style"]["preset"] == "subtitle" and before["style"]["preset"] == "classic"
    assert before["style"]["overrides"]["blend"] == "multiply"
    assert before["style"]["overrides"]["crop"]["left"] == 0.25
    original = ui.project()
    baseline = ui.frame("before-style-copy", 6.25)
    ui.click("caption_style")
    ui.inspector_scroll("caption_style_all")
    ui.click("caption_style_all")
    ui.ed.save()
    assert ui.app()["selection"] == ident and set(ui.app()["selections"]) == selection, ui.app()["selection"]
    expected = dict(chosen["style"], segments=before["style"]["segments"])
    expected["overrides"] = dict(expected["overrides"], **{
        key: before["style"]["overrides"][key] for key in ("blend", "crop", "source_segment_ids")
    })
    assert ui.item(other["id"]) == dict(before, style=expected), ui.item(other["id"])
    assert ui.item(ident) == chosen and ui.item(locked["id"]) == locked_before
    painted = ui.frame("after-style-copy", 6.25)
    assert changed_pixels(baseline, painted, y_range=range(120, 180)) > 12, "copied caption did not move to the top"

    def observe(phase):
        undone = phase == "undo"
        reference = baseline if undone else painted
        assert ui.frame("style-copy-" + phase, 6.25).pixels == reference.pixels
        ui.wait(lambda: ("caption_style_all" in ui.targets()) == undone)

    ui.check_history(original, ui.project(), observe=observe)
    return {"copied_preset": expected["preset"], "words": other_words, "locked_unchanged": locked["id"]}


def keyframe_navigation(direction, times, ui):
    ident = ui.video()["items"][0]["id"]
    keys = [{"property": "x", "keyframes": [{"time": TICKS, "value": 10}, {"time": 7 * TICKS, "value": 20}]},
            {"property": "opacity", "keyframes": [{"time": 3 * TICKS, "value": 1},
                                                  {"time": 5 * TICKS, "value": 0.5}]}]
    ui.seed({"op": "patch", "item": ident, "set": {"start": TICKS, "look": {"keyframes": keys}}})
    ui.select_video()
    before = ui.project()
    hidden = ui.prepare_navigation_history()
    ui.seek(5)
    ui.click("keys_editor")
    frame = ui.viewer_samples("before-keyframe")
    for time in times:
        ui.click(f"key_{direction}")
        expect_playhead(ui, time)
        shown = ui.viewer_samples(f"keyframe-{time}")
        assert shown != frame, f"viewer did not change at {time}s"
        frame = shown
    assert ui.app()["selection"] == ident and not ui.app()["dirty"] and ui.project() == before
    ui.check_navigation_history(before, hidden)
    return {"direction": direction, "from_seconds": 5, "to_seconds": times}


for direction, times in (("previous", (4, 2)), ("next", (6, 8))):
    case(f"keyframe-jump-{direction}")(partial(keyframe_navigation, direction, times))


app_steps.register(case)
caption_steps.register(case, changed_pixels, TICKS)
caption_layer_steps.register(case, changed_pixels, TICKS)
relink_steps.register(case, expect_export_finished, inspector_steps.decode_export_sample, TICKS)
critical_gui_steps.register(case, expect_export_finished, inspector_steps.decode_export_sample,
                            export_large, start_encoding, file_export_frame, TICKS)
source_steps.register(case, TICKS)
case("timeline-context-clip-visibility")(
    partial(inspector_steps.timeline_clip_visibility, select_caption, changed_pixels))
inspector_steps.register(
    case, select_shader=select_shader, changed_pixels=changed_pixels,
    select_caption=select_caption, caption_fixture=caption_fixture, ticks=TICKS,
    expect_export_finished=expect_export_finished,
)
