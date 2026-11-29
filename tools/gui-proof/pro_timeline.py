"""Pro timeline proof: clip colour labels, fade handles, track heights and the selected-gap pill."""

import gui3_steps
import r5_gui_steps as r5


def _open_clip_menu(ui, x, y):
    # A real right-click: the mailbox commands (`proof_timeline`) cannot be used while the proof sends input.
    ui.ed.drive("right-click", x, y)
    ui.wait(lambda: "clip_label_red" in ui.targets() or None)


def _label(ui):
    return ui.video()["items"][0].get("unsupported", {}).get("colorLabel")


def exercise(proof):
    ui = gui3_steps.start(proof, tone=True)
    ed = ui.ed
    row = proof.video_row()
    clip = ui.video()["items"][0]["id"]

    # Label: the clip menu sets a colour, saving writes it to timeline.tsx, None clears it.
    y = ed.row_y(row)
    _open_clip_menu(ui, ed.x(3), y)
    ui.click("clip_label_red")
    ed.save()
    assert _label(ui) == "red", ui.video()["items"][0]
    source = (proof.OUT / proof.PROJECT_NAME / "timeline.tsx").read_text()
    assert 'colorLabel="red"' in source, "the label did not reach timeline.tsx"
    _open_clip_menu(ui, ed.x(3), y)
    ui.click("clip_label_none")
    ed.save()
    assert _label(ui) is None
    assert "colorLabel" not in (proof.OUT / proof.PROJECT_NAME / "timeline.tsx").read_text()

    # Fade: select the clip, drag the fade-in dot to the right, and the saved fade_in is positive.
    ed.drive("click", ed.x(3), y)
    ui.wait(lambda: ui.app()["selection"] == clip)
    ui.wait(lambda: "timeline_fade_in" in ui.targets())
    x, dot_y = ui.targets()["timeline_fade_in"]
    ed.drive("drag", x, dot_y, x + 90, dot_y)
    ed.save()
    gain = ui.video()["items"][0]["audio"]
    assert gain["fade_in"] > 0, gain
    ed.key("z", "cmd")
    ed.save()
    assert not ui.video()["items"][0]["audio"].get("fade_in"), "one undo must remove the fade"

    # Track heights: L grows the row, M restores it.
    medium = ed.row_y(row)
    ui.click("timeline_tracks_large")
    ui.wait(lambda: ed.row_y(row) != medium)
    ui.click("timeline_tracks_medium")
    ui.wait(lambda: ed.row_y(row) == medium)

    # Gap pill: absent until the user selects a gap.
    ui.seed({"op": "split", "item": clip, "at": 4 * r5.TICKS})
    latter = ui.video()["items"][1]["id"]
    ui.seed({"op": "trim_end", "item": clip, "end": 2 * r5.TICKS},
            {"op": "move", "item": latter, "start": 6 * r5.TICKS})
    r5.seek(ui, 3)
    ed.settle()
    assert "timeline_delete_gap" not in ui.targets(), "the gap pill must not show unless the gap is selected"
    ed.drive("click", ed.x(4), y)
    ui.wait(lambda: "timeline_delete_gap" in ui.targets())
    return {"label": "red", "fade_in": gain["fade_in"]}
