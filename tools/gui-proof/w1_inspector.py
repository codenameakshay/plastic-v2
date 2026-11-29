"""Prove the inspector handoffs with the capture-only app mailbox."""

import signal

import gui3_steps as gui
import r5_gui_steps as r5
from u1_inspector_actions import select


def compare(proof):
    ui = gui.start(proof)
    item = ui.video()["items"][0]["id"]
    r5.seek(ui, 1)
    original = r5.samples(ui, "original", background_channel=0)
    ui.seed({"op": "patch", "item": item, "set": {"look": {
        "color": {"sliders": {"exposure": -3.0}},
    }}})
    select(ui, item)
    gui.control(ui, "colour_panel")
    saved = ui.project()
    revision = ui.app()["revision"]

    def pixels(label, match):
        def changed():
            observed = r5.samples(ui, label)
            return observed if (r5.changed_samples(original, observed) == 0) == match else None
        return ui.wait(changed)

    graded = pixels("graded-before-compare", False)
    gui.control(ui, "colour_compare_hold")
    pixels("held-original", True)
    r5.action(ui, "save")
    assert not ui.app()["dirty"] and ui.app()["revision"] == revision and ui.project() == saved
    gui.control(ui, "colour_compare_release")
    assert pixels("released-grade", False) == graded
    gui.control(ui, "colour_compare_hold")
    pixels("held-before-selection-change", True)
    proof.command("select", item=None)
    assert pixels("selection-restored-grade", False) == graded
    assert not ui.app()["dirty"] and ui.project() == saved

    select(ui, item)
    gui.control(ui, "colour_panel")
    gui.control(ui, "colour_compare_hold")
    pixels("held-before-undo", True)
    r5.action(ui, "undo")  # No history: the hold must still end.
    assert pixels("undo-restored-grade", False) == graded

    gui.control(ui, "colour_compare_hold")
    pixels("held-before-close", True)
    r5.close(ui)
    assert ui.project() == saved
    ui = gui.UI(proof, proof.Editor())
    r5.seek(ui, 1)
    assert pixels("close-restored-grade", False) == graded

    select(ui, item)
    gui.control(ui, "colour_panel")
    gui.control(ui, "colour_compare_hold")
    pixels("held-before-crash", True)
    proc = ui.ed.proc
    with proof.stable_desktop(proof.DRIVE, "crash owned compare editor", proc.pid):
        assert proc.signal_group(signal.SIGKILL)
        assert proc.wait(timeout=5) == -signal.SIGKILL
    assert ui.project() == saved
    ui = gui.UI(proof, proof.Editor())
    r5.seek(ui, 1)
    assert pixels("crash-restored-grade", False) == graded
    r5.close(ui)
    return {"hold_bypasses_grade": True, "restored_after": ["release", "selection", "undo", "close", "crash"],
            "saved_grade_unchanged": True}


def style_batch(proof):
    ui = gui.start(proof)

    def title(track, name, start, color):
        return {"op": "insert", "track": track, "item": {
            "id": name, "name": name, "type": "text", "text": f"{name} title",
            "start": start * r5.TICKS, "end": (start + 1) * r5.TICKS,
            "look": {"transform": {"x": 0.0, "y": 0.0, "scale": 1.0, "rotation": 0.0}},
            "style": {"font_family": "Inter", "font_size": 120, "color": color},
        }}

    ui.seed(*[{"op": "add_track", "id": name, "name": name, "kind": "video", "index": n}
              for n, name in enumerate(("titles-a", "titles-b", "titles-other", "titles-locked"))],
            title("titles-a", "primary", 0, "#FFDC12"),
            title("titles-a", "peer-a", 1, "#FFFFFF"),
            title("titles-b", "anchor-b", 2, "#FFFFFF"),
            title("titles-b", "peer-b", 4, "#FFFFFF"),
            title("titles-other", "other", 5, "#FFFFFF"),
            title("titles-locked", "anchor-locked", 6, "#FFFFFF"),
            title("titles-locked", "peer-locked", 7, "#FFFFFF"),
            {"op": "set_track", "track": "titles-locked", "locked": True})
    selected = ["primary", "anchor-b", "anchor-locked"]
    state = proof.command("proof_select_many", items=selected)
    assert state["command_error"] is None and state["selection"] == "primary"
    assert set(state["selections"]) == set(selected)
    rejected = proof.command("proof_select_many", items=["primary", "missing"])
    assert rejected["command_error"] and rejected["selections"] == state["selections"]
    r5.seek(ui, 4.5)
    before = ui.project()
    baseline = ui.frame("batch-style-before", 4.5).pixels
    unchanged = {name: ui.item(name) for name in ("primary", "other", "anchor-locked", "peer-locked")}
    peers = {name: ui.item(name) for name in ("peer-a", "peer-b", "anchor-b")}
    gui.control(ui, "title_style_all")
    after = r5.save(ui)
    for name, old in peers.items():
        item = ui.item(name)
        assert item["style"]["color"] == "#FFDC12"
        assert [item[k] for k in ("text", "start", "end")] == [old[k] for k in ("text", "start", "end")]
    assert all(ui.item(name) == old for name, old in unchanged.items())
    styled = ui.frame("batch-style-applied", 4.5).pixels
    assert styled != baseline
    r5.capture(ui, "batch-style-inspector")

    def observe(phase):
        assert ui.frame(phase + "-batch-style", 4.5).pixels == (baseline if phase == "undo" else styled)

    r5.history(ui, before, after, observe)
    r5.close(ui)
    return {"changed": sorted(peers), "unchanged": sorted(unchanged), "undo_redo_rendered": True}


def handles(proof):
    ui = gui.start(proof)
    first = ui.video()["items"][0]["id"]
    ui.seed({"op": "split", "item": first, "at": 2 * r5.TICKS})
    second = ui.video()["items"][1]["id"]
    tr = {"preset": "fade", "duration": r5.TICKS // 2}
    ui.seed({"op": "patch", "item": first, "set": {
                "src_in": r5.TICKS * 3, "speed": {"rate": 1.0, "source_end": r5.TICKS * 5},
                "look": {"transition_out": tr},
            }},
            {"op": "patch", "item": second, "set": {
                "end": 4 * r5.TICKS, "src_in": r5.TICKS * 3, "speed": {"rate": 1.0, "source_end": r5.TICKS * 5},
                "look": {"transition_in": tr},
            }})
    select(ui, second)
    gui.control(ui, "motion_panel")

    def thumb_pair(label, channels):
        def sample():
            targets = ui.targets()
            names = ["transition_thumb_0_out", "transition_thumb_0_in"]
            if not all(name in targets for name in names):
                return None
            window = r5.capture(ui, label)
            pixels = [window.rgb(*targets[name]) for name in names]
            return pixels if all(pixel[channel] > 130 and
                                 all(pixel[channel] - value > 80 for i, value in enumerate(pixel) if i != channel)
                                 for pixel, channel in zip(pixels, channels)) else None
        return ui.wait(sample, seconds=30)

    forward = thumb_pair("trimmed-cut-thumbnails", (2, 0))
    ui.seed({"op": "patch", "item": second, "set": {
        "speed": {"rate": 1.0, "source_end": r5.TICKS * 5, "reverse": True},
    }})
    reverse = thumb_pair("reversed-cut-thumbnails", (2, 2))
    assert forward[0] == reverse[0] and forward[1] != reverse[1]
    assert not ui.app()["dirty"]
    r5.close(ui)
    return {"trimmed_outgoing": forward[0], "forward_incoming": forward[1], "reversed_incoming": reverse[1]}


CASES = {
    "w1-inspector-compare": compare,
    "w1-inspector-style-batch": style_batch,
    "w1-inspector-handles": handles,
}
