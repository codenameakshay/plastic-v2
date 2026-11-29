"""Inspector cases for the background GUI harness."""

from functools import partial

import app_steps
import gui3_steps
import r5_gui_steps as r5
from ui_steps import audio_rms


SOCKET_STEPS = {"u1-inspector-title-fonts"}


def select(ui, item):
    state = r5.cli(ui, "app", "select", app_steps.project_path(ui), item)
    assert state["selection"] == item


def save_edit(ui):
    ui.wait(lambda: ui.app()["dirty"])
    return r5.save(ui)


def expand_inspector_space(ui):
    assert ui.geometry()["timeline"]["visible"]
    gui3_steps.control(ui, "toggle_timeline")
    ui.wait(lambda: not ui.geometry()["timeline"]["visible"])


def grade_clipboard(proof):
    ui = gui3_steps.start(proof)
    source = ui.video()["items"][0]["id"]
    ui.seed({"op": "split", "item": source, "at": 2 * r5.TICKS})
    target = next(item["id"] for item in ui.video()["items"] if item["id"] != source)
    ui.seed({"op": "patch", "item": source, "set": {
        "look": {"color": {"sliders": {"exposure": -1.75}}}
    }}, {"op": "patch", "item": target, "set": {
        "look": {"color": {"sliders": {"exposure": .25},
                           "curves": {"red": [[0.0, 0.0], [1.0, .8]]}}}
    }})
    before = ui.project()
    control = lambda name: gui3_steps.control(ui, name)
    ui.proof.command("select", item=None)
    ui.wait(lambda: ui.app()["selection"] is None and "colour_copy" not in ui.targets())
    select(ui, source)
    control("colour_panel")
    control("colour_actions")
    control("colour_copy")
    assert not ui.app()["dirty"]
    r5.seek(ui, 1)
    graded = ui.frame("copied-grade", 1).pixels
    select(ui, target)
    r5.seek(ui, 3)
    old = ui.frame("destination-before", 3).pixels
    assert graded != old
    control("colour_actions")
    control("colour_paste")
    after = save_edit(ui)
    assert ui.item(target)["look"]["color"] == ui.item(source)["look"]["color"]
    assert ui.frame("pasted-grade", 3).pixels == graded
    r5.capture(ui, "inspector-pasted-grade")

    def observe(phase):
        assert ui.frame(phase + "-grade", 3).pixels == (old if phase == "undo" else graded)

    r5.history(ui, before, after, observe)
    control("colour_actions")
    control("colour_reset")
    reset = save_edit(ui)
    assert "color" not in ui.item(target)["look"]
    assert "color" in ui.item(source)["look"]
    plain = ui.frame("reset-grade", 3).pixels
    assert plain != graded and plain != old
    def observe_reset(phase):
        assert ui.frame(phase + "-reset-grade", 3).pixels == (graded if phase == "undo" else plain)

    r5.history(ui, after, reset, observe_reset)
    r5.close(ui)
    return {"source": source, "target": target, "undo_redo_rendered": True}


def all_cuts(proof):
    ui = gui3_steps.start(proof)
    original = ui.video()["items"][0]["id"]
    ui.seed({"op": "split", "item": original, "at": 2 * r5.TICKS})
    middle = ui.video()["items"][1]["id"]
    ui.seed({"op": "split", "item": middle, "at": 4 * r5.TICKS})
    tail = ui.video()["items"][2]["id"]
    preset = {"preset": "fade", "duration": r5.TICKS // 2, "easing": "linear"}
    ui.seed({"op": "patch", "item": original, "set": {"look": {"transition_out": preset}}},
            {"op": "patch", "item": middle, "set": {"look": {"transition_in": preset}}})
    select(ui, middle)
    gui3_steps.control(ui, "motion_panel")
    before = ui.project()
    r5.seek(ui, 3.875)
    old = ui.frame("untouched-cut", 3.875).pixels
    gui3_steps.control(ui, "transition_in_apply_all")
    after = save_edit(ui)
    assert ui.item(middle)["look"]["transition_out"] == preset
    assert ui.item(tail)["look"]["transition_in"] == preset
    changed = ui.frame("copied-cut", 3.875).pixels
    assert changed != old
    r5.capture(ui, "inspector-use-on-all")

    def observe(phase):
        assert ui.frame(phase + "-cut", 3.875).pixels == (old if phase == "undo" else changed)

    r5.history(ui, before, after, observe)
    r5.close(ui)
    return {"paired_cuts": 2, "undo_redo_rendered": True}


def cut_controls(proof):
    ui = gui3_steps.start(proof)
    first = ui.video()["items"][0]["id"]
    ui.seed({"op": "split", "item": first, "at": 4 * r5.TICKS})
    middle = ui.video()["items"][1]["id"]
    ui.seed({"op": "split", "item": middle, "at": 11 * r5.TICKS // 2})
    second = ui.video()["items"][2]["id"]
    ui.seed({"op": "delete", "item": middle}, {"op": "move", "item": second, "start": 4 * r5.TICKS})
    transition = {"preset": "wipe", "direction": "left", "duration": r5.TICKS // 2, "easing": "linear"}
    ui.seed({"op": "patch", "item": first, "set": {"look": {"transition_out": transition}}},
            {"op": "patch", "item": second, "set": {"look": {"transition_in": transition}}})
    select(ui, second)
    gui3_steps.control(ui, "motion_panel")
    r5.seek(ui, 3.875)
    before = ui.project()
    old = ui.frame("cut-settings-before", 3.875).pixels
    for control, key, value in (("direction", "direction", "right"), ("easing", "easing", "ease-in"),
                                ("longer", "duration", 3 * r5.TICKS // 5)):
        gui3_steps.control(ui, "transition_" + control + "_0")
        after = save_edit(ui)
        transition[key] = value
        assert ui.item(first)["look"]["transition_out"] == transition
        assert ui.item(second)["look"]["transition_in"] == transition
        painted = ui.frame("cut-settings-" + control, 3.875).pixels
        assert painted != old, control

        def observe(phase):
            expected = old if phase == "undo" else painted
            assert ui.frame(f"{phase}-cut-{control}", 3.875).pixels == expected

        r5.history(ui, before, after, observe)
        before, old = after, painted

    r5.close(ui)
    return {"paired_properties": ["direction", "easing", "duration"], "undo_redo_rendered": True}


def title_fonts(proof):
    ui = gui3_steps.start(proof)
    ui.seed({"op": "add_track", "id": "titles", "name": "Titles", "kind": "video", "index": 0},
            {"op": "insert", "track": "titles", "item": {
        "id": "font-title", "type": "text", "name": "Font title", "text": "Mimi wide",
        "start": 0, "end": 3 * r5.TICKS,
        "look": {"transform": {"x": 0.0, "y": 0.0, "scale": 1.0, "rotation": 0.0}},
        "style": {"font_family": "Inter", "font_size": 160},
    }})
    select(ui, "font-title")
    r5.seek(ui, 1)
    before = ui.project()
    original = ui.frame("original-font", 1).pixels
    ui.inspector_scroll("title_font")
    ui.click("title_font")
    ui.wait(lambda: ui.app()["prompt"] == "Search fonts…")
    r5.capture(ui, "font-search-prompt")
    ui.ed.dialog_text("courier ne")
    ui.wait(lambda: ui.app()["dirty"])
    ui.ed.save()
    after = ui.project()
    assert ui.item("font-title")["style"]["font_family"] == "Courier New"
    painted = ui.frame("selected-font", 1).pixels
    assert original != painted
    r5.capture(ui, "selected-font-in-inspector")

    def observe(phase):
        assert ui.frame(phase + "-font", 1).pixels == (original if phase == "undo" else painted)

    ui.check_history(before, after, observe=observe)
    ui.ed.quit()
    return {"partial_query": "courier ne", "family": "Courier New", "undo_redo_rendered": True}


def lut_order(proof):
    ui = gui3_steps.start(proof)
    item = ui.video()["items"][0]["id"]
    cube = proof.OUT / "swap.cube"
    cube.write_text("LUT_3D_SIZE 2\n0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n1 1 1\n")
    wheel = {"r": 0, "g": 0, "b": 0}
    ui.seed({"op": "patch", "item": item, "set": {"look": {"grade": {
        "lift": wheel, "gamma": wheel, "gain": wheel, "offset": dict(wheel, b=.72), "saturation": 1,
    }}}})
    select(ui, item)
    gui3_steps.control(ui, "colour_panel")
    r5.seek(ui, 2)
    before = ui.project()
    original = ui.frame("without-lut", 2).pixels
    gui3_steps.control(ui, "lut_import")
    ui.wait(lambda: ui.app()["prompt"] == "Path to a .cube file")
    source_bytes = cube.read_bytes()
    r5.action(ui, "submit_prompt", text=str(cube))
    assert ui.project() == before, "import must wait for an editor save"
    after_import = save_edit(ui)
    lut = ui.item(item)["look"]["color"]["lut"]
    assert lut["stage"] == "look" and "file" not in lut["source"]
    assert cube.read_bytes() == source_bytes
    cube.rename(proof.OUT / "original-swap.cube")
    last = ui.frame("lut-last", 2).pixels
    assert original != last

    def observe_import(phase):
        assert ui.frame(phase + "-import", 2).pixels == (original if phase == "undo" else last)

    r5.history(ui, before, after_import, observe_import)
    gui3_steps.control(ui, "lut_first")
    after = save_edit(ui)
    assert ui.item(item)["look"]["color"]["lut"]["stage"] == "input"
    first = ui.frame("lut-first", 2).pixels
    assert first != last and first != original
    r5.capture(ui, "lut-order-inspector")

    def observe(phase):
        assert ui.frame(phase + "-lut-order", 2).pixels == (last if phase == "undo" else first)

    r5.history(ui, after_import, after, observe)
    gui3_steps.control(ui, "lut_intensity_decrease")
    save_edit(ui)
    assert abs(ui.item(item)["look"]["color"]["lut"]["intensity"] - .99) < .0001
    assert ui.frame("reduced-lut-intensity", 2).pixels != first
    gui3_steps.control(ui, "lut_remove")
    assert save_edit(ui) == before
    assert ui.frame("removed-lut", 2).pixels == original
    r5.close(ui)
    return {"embedded_cube": True, "rendered_both_orders": True, "undo_redo_rendered": True}


def built_in_effect(proof, kind):
    out = proof.OUT
    plate = "color=gray:s=320x180:r=24:d=8,drawbox=x=120:y=60:w=80:h=60:color=white:t=fill"
    r5.fixture(proof, out / "source.mp4", video=plate)
    proof.run(proof.BIN / "plastic", "new", out / "source.mp4", "-o", out / proof.PROJECT_NAME)
    ui = gui3_steps.UI(proof, proof.Editor())
    source = ui.video()["items"][0]["id"]
    select(ui, source)
    r5.seek(ui, 2)
    before = ui.project()
    original = ui.frame("without-effect", 2).pixels
    gui3_steps.inspector_control(ui, kind)
    after = save_edit(ui)
    state = ui.app()
    selected = state["selection"]
    assert state["selections"] == [selected], "the source clip stayed selected after inserting its adjustment"
    assert ui.item(selected)["effects"][0]["type"] == kind
    changed = ui.frame(kind + "-applied", 2).pixels
    assert changed != original, kind
    r5.capture(ui, kind + "-controls")
    parameter, action, expected = {
        "grain": ("size", "grain_size_increase", 1.6),
        "vignette": ("radius", "vignette_radius_decrease", .49),
        "halation": ("radius", "halation_radius_increase", 9),
    }[kind]
    gui3_steps.inspector_control(ui, action)
    tuned = save_edit(ui)
    assert abs(ui.item(selected)["effects"][0][parameter] - expected) < .0001
    assert ui.frame(kind + "-tuned", 2).pixels != changed
    r5.action(ui, "undo")
    assert save_edit(ui) == after and tuned != after
    if kind == "grain":
        gui3_steps.control(ui, "grain_color")
        colored = save_edit(ui)
        assert not ui.item(selected)["effects"][0]["monochrome"]
        assert ui.frame("grain-colored", 2).pixels != changed
        r5.action(ui, "undo")
        assert save_edit(ui) == after and colored != after

    def observe(phase):
        expected = original if phase == "undo" else changed
        assert ui.frame(f"{phase}-{kind}", 2).pixels == expected

    r5.history(ui, before, after, observe)
    r5.close(ui)
    return {"effect": kind, "undo_redo_rendered": True}


def scopes(proof):
    ui = gui3_steps.start(proof)
    select(ui, ui.video()["items"][0]["id"])
    gui3_steps.control(ui, "colour_panel")
    gui3_steps.control(ui, "colour_scope_toggle")
    r5.seek(ui, 2)

    def plot(kind, name):
        x, y = ui.wait(lambda: ui.targets().get("scope_plot_" + kind))
        left, _ = ui.targets()["scope_plot_left"]
        shot = r5.capture(ui, name)
        return [shot.rgb(left + dx, y + dy)
                for dx in range(int(2 * (x - left))) for dy in range(-55, 56)]

    images = set()
    for name in ("waveform", "parade", "vector", "histogram"):
        gui3_steps.control(ui, "scope_" + name)
        pixels = plot(name, name)
        assert max(max(pixel) for pixel in pixels) > 150, f"{name} did not display any trace"
        images.add(tuple(pixels))
    assert len(images) == 4
    red = pixels
    r5.seek(ui, 6)
    blue = plot("histogram", "histogram-after-seek")
    assert red != blue
    r5.seek(ui, 3)
    ui.proof.command("play")
    ui.wait(lambda: (state := ui.app())["playing"] and state["displayed_playhead"] >= 5)
    during_playback = plot("histogram", "histogram-while-playing")
    ui.proof.command("pause")
    assert during_playback != red, "the scope must receive new frames during silent playback"
    assert not ui.app()["dirty"]
    gui3_steps.control(ui, "colour_scope_toggle")
    ui.wait(lambda: "colour_scope_plot" not in ui.targets())
    r5.close(ui)
    return {"distinct_scope_plots": len(images), "seek_repainted": True, "playback_repainted": True}


def audio_fades(proof, kind):
    ui = gui3_steps.start(proof, tone=kind == "video")
    gain = {"volume": 100, "fade_in": 9 * r5.TICKS // 10, "fade_out": 9 * r5.TICKS // 10,
            "fade_in_easing": "linear", "fade_out_easing": "linear"}
    if kind == "audio":
        tone = proof.OUT / "tone.wav"
        proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                  "sine=frequency=440:sample_rate=48000:duration=8", tone)
        proof.run(proof.BIN / "plastic", "media", "add", app_steps.project_path(ui), tone, "--id", "tone")
        item, field = "fade-tone", "gain"
        ui.seed({"op": "add_track", "id": "audio", "name": "Audio", "kind": "audio", "index": 0},
                {"op": "insert", "track": "audio", "item": {"id": item, "name": "Tone", "type": "audio",
                 "media": "tone", "src_in": 0, "start": 0, "end": 8 * r5.TICKS, field: gain}})
    else:
        item, field = ui.video()["items"][0]["id"], "audio"
        ui.seed({"op": "patch", "item": item, "set": {field: gain}})
    select(ui, item)
    expand_inspector_space(ui)
    before = ui.project()

    def measure(label):
        return [audio_rms(ui.render(f"{label}-{part}", at, 0.125))
                for part, at in (("in", 0.25), ("middle", 4), ("out", 7.625))]

    old = measure("linear")
    assert min(old) > 0.015, old
    for edge, index in (("in", 0), ("out", 2)):
        gui3_steps.inspector_control(ui, f"fade_{edge}_increase")
        after = save_edit(ui)
        assert ui.item(item)[field][f"fade_{edge}"] == r5.TICKS
        new = measure(f"longer-{edge}")
        assert 0.84 < new[index] / old[index] < 0.96, (old, new)
        assert all(abs(new[i] / old[i] - 1.0) < 0.02 for i in range(3) if i != index), (old, new)
        before, old = after, new
        choice = f"fade_{edge}_ease_in"
        assert choice not in ui.targets(), "A closed fade curve menu must not expose its options"
        gui3_steps.inspector_control(ui, f"fade_{edge}_curve")
        gui3_steps.inspector_control(ui, choice)
        after = save_edit(ui)
        assert ui.item(item)[field][f"fade_{edge}_easing"] == "ease-in"
        new = measure(f"ease-{edge}")
        assert 0.15 < new[index] / old[index] < 0.60, (old, new)
        assert all(abs(new[i] / old[i] - 1.0) < 0.02 for i in range(3) if i != index), (old, new)

        def observe(phase):
            expected = old if phase == "undo" else new
            assert all(abs(a - b) < 1e-4 for a, b in zip(measure(f"{edge}-{phase}"), expected))

        r5.history(ui, before, after, observe)
        before, old = after, new
    r5.capture(ui, "audio-fade-controls")
    r5.close(ui)
    return {"kind": kind, "lengthened_and_eased_both_edges": True, "undo_redo_rendered": True}


def shader_fades(proof):
    ui = gui3_steps.start(proof)
    ui.seed({"op": "add_track", "id": "shader", "name": "Shader", "kind": "video", "index": 0},
            {"op": "insert", "track": "shader", "item": {"id": "magenta", "name": "Magenta", "type": "shader",
             "start": 0, "end": 3 * r5.TICKS, "source": "void main() { fragColor = vec4(1., 0., 1., 1.); }"}})
    select(ui, "magenta")
    gui3_steps.control(ui, "graphics_editor")
    before = ui.project()
    for n, edge, at, opposite in ((1, "in", 0.25, 2.75), (2, "out", 2.75, 1.5)):
        old = ui.frame(f"{edge}-before", at).pixels
        unchanged = ui.frame(f"{edge}-opposite-before", opposite).pixels
        gui3_steps.control(ui, f"shader_param_{n}_value")
        ui.wait(lambda: ui.app()["prompt"] == "Shader value")
        r5.action(ui, "submit_prompt", text="0.76")
        after = save_edit(ui)
        assert abs(ui.item("magenta")[f"fade_{edge}"] - 0.8) < 1e-6
        new = ui.frame(f"{edge}-after", at).pixels
        assert old != new and ui.frame(f"{edge}-opposite-after", opposite).pixels == unchanged

        def observe(phase):
            assert ui.frame(f"{edge}-{phase}", at).pixels == (old if phase == "undo" else new)

        r5.history(ui, before, after, observe)
        before = after
    r5.capture(ui, "shader-fade-controls")
    r5.close(ui)
    return {"shader_step_seconds": 0.1, "both_rendered_edges": True, "undo_redo_rendered": True}


CASES = {
    "u1-inspector-grade-clipboard": grade_clipboard,
    "u1-inspector-all-cuts": all_cuts,
    "u1-inspector-cut-controls": cut_controls,
    "u1-inspector-scopes": scopes,
    "u1-inspector-title-fonts": title_fonts,
    "u1-inspector-lut-order": lut_order,
    **{f"u1-inspector-{kind}": partial(built_in_effect, kind=kind)
       for kind in ("grain", "halation", "vignette")},
    "u1-inspector-video-fades": partial(audio_fades, kind="video"),
    "u1-inspector-audio-fades": partial(audio_fades, kind="audio"),
    "u1-inspector-shader-fades": shader_fades,
}


def run(proof, name):
    assert name in proof.IDLE_WORKFLOW_STEPS
    assert proof.CAPTURE_ONLY == (name not in SOCKET_STEPS)
    proof.step(name, None, lambda: (True, CASES[name](proof)), suite="u1-inspector")
