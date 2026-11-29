"""Pro tool palette proof: tool switching and the select, ripple, roll, slip, hand and zoom edits."""

import gui3_steps
import r5_gui_steps as r5

TICKS = 705600000
ACTIVE_BG = (0x40, 0x40, 0x40)
IDLE_BG = (0x16, 0x16, 0x16)


def _near(pixel, want, tolerance=8):
    return all(abs(a - b) <= tolerance for a, b in zip(pixel, want))


def _blue(pixel):
    # Thin line icons never reach full INTERACTION blue at 1x: a covered pixel blends to about (122, 148, 199) over ACCENT.
    return pixel[2] > 170 and pixel[0] < 190 and pixel[2] - pixel[0] > 50


def _tool(ui):
    return ui.app()["pro"]["tool"]["tool"]


def _press(ui, key, name):
    ui.key(key)
    ui.wait(lambda: _tool(ui) == name)


def _times(ui):
    return {i["id"]: (i["start"] / TICKS, i["end"] / TICKS) for i in ui.video()["items"]}


def _settle_edit(ui):
    ui.ed.save()
    return _times(ui)


def _undo(ui):
    ui.ed.key("z", "cmd")
    ui.ed.save()


def _palette_shows(ui, active, idle):
    x, y = ui.targets()[active]
    ix, iy = ui.targets()[idle]
    shot = ui.capture("pro-tools-palette")
    ring = [shot.rgb(x + dx, y + dy) for dx in (-9, 9) for dy in (-9, 9)]
    icon = [shot.rgb(x + dx, y + dy) for dx in range(-6, 7, 2) for dy in range(-6, 7, 2)]
    quiet = [shot.rgb(ix + dx, iy + dy) for dx in (-9, 9) for dy in (-9, 9)]
    assert any(_near(p, ACTIVE_BG) for p in ring), f"{active} has no ACCENT background: {ring}"
    assert any(_blue(p) for p in icon), f"{active} icon is not INTERACTION blue"
    assert any(_near(p, IDLE_BG) for p in quiet), f"{idle} is not idle: {quiet}"


def exercise(proof):
    ui = gui3_steps.start(proof)
    ed = ui.ed
    row = proof.video_row()
    clip = ui.video()["items"][0]["id"]
    ui.seed({"op": "split", "item": clip, "at": 4 * TICKS})
    first, second = (i["id"] for i in ui.video()["items"])
    zoom = ui.geometry()["timeline"]["zoom"]
    y = ed.row_y(row)

    ui.wait(lambda: _tool(ui) == "Select")
    _palette_shows(ui, "tool_select", "tool_ripple")

    # Ripple: dragging the end of the first clip moves the next clip by the same amount.
    _press(ui, "r", "Ripple")
    _palette_shows(ui, "tool_ripple", "tool_select")
    before = _times(ui)
    ed.drive("drag", ed.x(4) - 3, y, ed.x(4) - 3 - 60, y)
    after = _settle_edit(ui)
    moved = after[first][1] - before[first][1]
    assert -60 / zoom - 0.05 < moved < -60 / zoom + 0.05, (moved, 60 / zoom)
    assert abs((after[second][0] - before[second][0]) - moved) < 0.02, (before, after)
    assert abs((after[second][1] - before[second][1]) - moved) < 0.02, (before, after)
    _undo(ui)
    assert _times(ui) == before, "one undo must restore the ripple"

    # Roll: the shared cut moves and both clips follow it.
    _press(ui, "n", "Roll")
    ed.drive("drag", ed.x(4), y, ed.x(4) - 40, y)
    after = _settle_edit(ui)
    assert abs(after[first][1] - after[second][0]) < 0.02, after
    assert abs(after[first][1] - (4 - 40 / zoom)) < 0.05, (after, 40 / zoom)
    assert abs(after[second][1] - before[second][1]) < 0.02, (before, after)
    _undo(ui)

    # Slip: the clip stays put and its source in-point moves.
    _press(ui, "y", "Slip")
    ed.drive("drag", ed.x(6), y, ed.x(6) + 50, y)
    ed.save()
    moved = {i["id"]: i for i in ui.video()["items"]}[second]
    assert moved["start"] / TICKS == before[second][0] and moved["end"] / TICKS == before[second][1]
    assert abs(moved["src_in"] / TICKS - (4 - 50 / zoom)) < 0.05, moved
    _undo(ui)

    # Locked track: no edit.
    ui.seed({"op": "set_track", "track": ui.video()["id"], "locked": True})
    _press(ui, "r", "Ripple")
    ed.drive("drag", ed.x(4) - 3, y, ed.x(4) - 3 - 60, y)
    ed.settle()
    assert not ui.app()["dirty"], "a ripple on a locked track must not edit"
    assert _times(ui) == before
    ui.seed({"op": "set_track", "track": ui.video()["id"], "locked": False})

    # Zoom: a click zooms in 1.5x and alt-click zooms back out.
    _press(ui, "z", "Zoom")
    ed.drive("click", ed.x(2), y)
    ui.wait(lambda: abs(ui.geometry()["timeline"]["zoom"] / zoom - 1.5) < 0.02)
    ed.drive("click", ed.x(2), y, "alt")
    ui.wait(lambda: abs(ui.geometry()["timeline"]["zoom"] / zoom - 1.0) < 0.02)
    ed.drive("click", ed.x(2), y)
    ui.wait(lambda: ui.geometry()["timeline"]["zoom"] > zoom * 1.4)

    # Hand: dragging the lanes scrolls the timeline.
    _press(ui, "h", "Hand")
    scroll = ui.geometry()["timeline"]["scroll"]
    ed.drive("drag", ed.x(6), y, ed.x(6) - 120, y)
    ui.wait(lambda: ui.geometry()["timeline"]["scroll"] > scroll + 0.1)

    # Select: a drag from empty lane space is a marquee, a click still seeks.
    # The gap must lie inside the project: a playhead cannot seek past the last clip.
    ui.seed({"op": "delete", "item": first})
    _press(ui, "a", "Select")
    r5.seek(ui, 1)  # the reload scrolls the view to the playhead's clip; bring the gap into view
    ui.wait(lambda: ui.geometry()["timeline"]["scroll"] < 1)
    ed.drive("click", ed.x(3), y)
    ui.wait(lambda: abs(ui.app()["playhead"] - 3) < 0.1 and not ui.app()["selections"])
    ed.drive("drag", ed.x(3), y, ed.x(6), y)
    ui.wait(lambda: second in ui.app()["selections"])
    assert not ui.app()["dirty"], "a marquee must not edit"
    return {"ripple_zoom": zoom}
