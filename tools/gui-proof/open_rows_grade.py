"""Rendered Effects-rail proof for adding a color-grade adjustment layer."""

import gui3_steps
import r5_gui_steps as r5
from ui_steps import changed_pixels


STEP = "open-rows-grade-layer"


def run(proof):
    ui = gui3_steps.start(proof)

    def save():
        ui.ed.save()
        return ui.project()

    r5.seek(ui, 2)
    before = ui.project()
    before_frame = ui.frame("grade-layer-before", 2)

    # Open the actual Effects rail drawer and activate its rendered control.
    ui.ed.click_target("rail_6")
    ui.ed.edit_target("library_effects_color_grade")
    inserted = save()
    grade = next((item for track in inserted["tracks"] for item in track["items"]
                  if item["name"] == "Color grade"), None)
    assert grade and grade["type"] == "adjustment", inserted["tracks"]
    assert grade["start"] == 2 * r5.TICKS and grade["end"] == ui.video()["items"][0]["end"]
    assert "colour_panel" in ui.targets(), "new grade layer did not reveal editable color controls"
    neutral_frame = ui.frame("grade-layer-neutral", 2)
    assert neutral_frame.pixels == before_frame.pixels, "a newly added neutral grade changed the picture"

    ui.ed.click_target("colour_0_value")
    ui.ed.drive("key", "2")
    ui.ed.drive("key", "return")
    graded = save()
    grade = next(item for track in graded["tracks"] for item in track["items"]
                 if item["id"] == grade["id"])
    assert grade["grade"]["sliders"]["exposure"] == 2, grade
    graded_frame = ui.frame("grade-layer-exposure", 2)
    assert changed_pixels(neutral_frame, graded_frame) > 100, "the grade did not change rendered pixels"

    for step, redo, expected_project, expected_frame in (
        ("grade-edit-undone", False, inserted, neutral_frame),
        ("grade-layer-undone", False, before, before_frame),
        ("grade-layer-redone", True, inserted, neutral_frame),
        ("grade-edit-redone", True, graded, graded_frame),
    ):
        ui.key("z", "cmd", *(["shift"] if redo else []))
        assert save() == expected_project, step
        assert ui.frame(step, 2).pixels == expected_frame.pixels, step
    r5.capture(ui, "open-rows-grade-layer")
    ui.ed.quit()
    return {"control": "rendered Effects rail", "grade_layer": grade["id"],
            "neutral_is_unchanged": True, "exposure_changed_pixels": changed_pixels(neutral_frame, graded_frame),
            "separate_insert_and_grade_undo_redo": True}
