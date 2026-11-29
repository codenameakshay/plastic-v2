"""Pro source edit proof: source marks and append, insert and overwrite edits."""

import gui3_steps
from ui_steps import TICKS


def _source(ui):
    return ui.app()["pro"]["source"]


def _items(ui):
    if ui.app()["dirty"]:
        ui.ed.save()
    track = ui.video()
    return sorted(((i["start"], i["end"]) for i in track["items"]))


def _src_in(ui, start):
    return next(i["src_in"] for i in ui.video()["items"] if i["start"] == start)


def exercise(proof):
    ui = gui3_steps.start(proof)
    ui.key("e")
    assert _source(ui)["in"] is None, _source(ui)
    before = _items(ui)
    assert len(before) == 1, before
    clip_end = before[0][1]

    ui.select_library_media("source")
    ui.click("library_source_open")
    ui.wait(lambda: ui.app().get("source_preview"))
    ui.click("library_source_forward")
    ui.wait(lambda: ui.app()["source_preview"]["time"] >= 1)
    ui.key("i")
    ui.wait(lambda: _source(ui)["in"] is not None)
    ui.click("library_source_forward")
    ui.click("library_source_forward")
    ui.wait(lambda: ui.app()["source_preview"]["time"] >= 3)
    ui.key("o")
    marks = ui.wait(lambda: s if (s := _source(ui))["out"] is not None else None)
    length = round((marks["out"] - marks["in"]) * TICKS)
    assert 1.9 < marks["out"] - marks["in"] < 2.1, marks
    first = round(marks["in"] * TICKS)

    ui.seek(2)
    ui.key("w")
    ui.wait(lambda: len(_items(ui)) == 3)
    after = _items(ui)
    assert after[-1][1] == clip_end + length, (after, clip_end, length)
    assert after[1][1] - after[1][0] == length, after
    assert _src_in(ui, after[1][0]) == first, after

    ui.key("z", "cmd")
    ui.wait(lambda: _items(ui) == before)

    ui.key("d")
    ui.wait(lambda: len(_items(ui)) == 3)
    over = _items(ui)
    assert over[-1][1] == clip_end, (over, clip_end)

    ui.key("z", "cmd")
    ui.wait(lambda: _items(ui) == before)

    ui.key("e")
    ui.wait(lambda: len(_items(ui)) == 2)
    assert _items(ui)[1] == (clip_end, clip_end + length), _items(ui)
