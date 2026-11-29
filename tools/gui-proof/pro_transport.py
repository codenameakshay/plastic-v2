"""Pro transport proof: J/K/L, In/Out marks, range play, loop, edit jumps and the timecode prompt."""

import gui3_steps
import r5_gui_steps as r5
from ui_steps import TICKS

CUT = 6


def _transport(ui):
    return ui.app()["pro"]["transport"]


def _frame(ui):
    return ui.app()["frame"]


def _settled(ui, playing=False):
    return ui.wait(lambda: s if (s := ui.app())["playing"] == playing else None)


def _pixel(ui, name, at):
    return ui.capture(name).rgb(*at)


def exercise(proof):
    ui = gui3_steps.start(proof)
    fps = ui.project()["canvas"]["fps"]
    video = ui.video()["items"][0]["id"]
    ui.seed({"op": "split", "item": video, "at": CUT * TICKS})
    assert _transport(ui)["range"] is None, _transport(ui)

    ui.seek(2)
    ui.key("i")
    ui.seek(4)
    ui.key("o")
    first, last = ui.wait(lambda: r if (r := _transport(ui)["range"]) else None)
    assert (first, last) == (2 * fps, 4 * fps), (first, last)
    spot = ui.targets()["transport_range"]
    marked = _pixel(ui, "pro-range", spot)

    r5.seek(ui, 0)  # the view follows the playhead from 4 s, so 0 s is left of the lane: use the app command
    ui.key("/")
    _settled(ui, playing=True)
    _settled(ui, playing=False)
    assert abs(_frame(ui) - last) <= 1, (_frame(ui), last)

    ui.key("l", "cmd")
    assert ui.wait(lambda: _transport(ui)["looping"])
    ui.key("/")
    ui.wait(lambda: _frame(ui) >= last - 3 and ui.app()["playing"])
    ui.wait(lambda: ui.app()["playing"] and first <= _frame(ui) < last - fps // 2)
    ui.key("k")
    _settled(ui, playing=False)
    ui.key("l", "cmd")
    ui.wait(lambda: not _transport(ui)["looping"])

    ui.seek(5)
    ui.key("down")
    ui.wait(lambda: abs(_frame(ui) - CUT * fps) <= 1)
    ui.key("up")
    ui.wait(lambda: _frame(ui) == 0)

    ui.seek(5)
    ui.key("j")
    ui.wait(lambda: _transport(ui)["reverse"] == 1 and _frame(ui) < 5 * fps)
    ui.key("j")
    ui.wait(lambda: _transport(ui)["reverse"] == 2)
    ui.key("k")
    ui.wait(lambda: _transport(ui)["reverse"] is None)
    still = _frame(ui)
    ui.ed.settle()
    assert _frame(ui) == still and not ui.app()["playing"]
    ui.key("l")
    _settled(ui, playing=True)
    ui.key("k")
    _settled(ui, playing=False)

    ui.key("p", "ctrl")
    ui.wait(lambda: ui.app()["prompt"])
    ui.key("a", "cmd")
    ui.ed.drive("text", "00:00:03:00")
    ui.key("return")
    ui.wait(lambda: abs(ui.app()["playhead"] - 3.0) < 0.05)

    ui.key("x", "alt")
    ui.wait(lambda: _transport(ui)["range"] is None)
    cleared = _pixel(ui, "pro-range-cleared", spot)
    assert cleared != marked and marked[2] > marked[0], (marked, cleared)
