"""Direct transcript-row editing, live preview, delete, seek and undo proof."""

import json

import r5_gui_steps as r5
from ui_steps import UI, changed_pixels


STEP = "r17-transcript-editing"


def _caption(project):
    return next(item for track in project["tracks"] for item in track["items"]
                if item["id"] == "speech")


def exercise(proof):
    old_name, old_at = proof.PROJECT_NAME, proof.AT
    proof.PROJECT_NAME, proof.AT = "r17-transcript-edit.plastic", 2
    source = proof.OUT / "r17-transcript-source.mp4"
    bundle = proof.OUT / proof.PROJECT_NAME
    r5.fixture(proof, source, video="color=0x304860:s=640x360:r=30:d=8")
    proof.run(proof.BIN / "plastic", "new", source, "-o", bundle)
    ticks = 705600000
    ops = proof.OUT / "r17-transcript-seed.json"
    ops.write_text(json.dumps([{
        "op": "insert", "track": "Captions", "item": {
            "id": "speech", "type": "caption", "name": "Speech",
            "text": "Keep my edits",
            "words": [
                {"text": "Keep", "start": 6 * ticks // 5, "end": 3 * ticks // 2},
                {"text": "my", "start": 17 * ticks // 10, "end": 2 * ticks},
                {"text": "edits", "start": 12 * ticks // 5, "end": 14 * ticks // 5},
            ],
            "start": ticks, "end": 4 * ticks,
            "style": {"preset": "classic", "highlight": "#FFFFFF"},
        },
    }]))
    proof.run(proof.BIN / "plastic", "edit", bundle, "--ops", ops)

    editor = None
    try:
        editor = proof.Editor(startup_timeout=90)
        ui = UI(proof, editor)
        ui.wait(lambda: ui.app()["shown_frame"] == ui.app()["frame"])
        ui.click("rail_captions")
        ui.wait(lambda: "transcript_caption_0" in ui.targets()
                and "transcript_caption_text_0" in ui.targets())
        before = ui.project()
        original = _caption(before)
        timing_by_text = {word["text"]: (word["start"], word["end"])
                          for word in original["words"]}
        baseline = ui.capture("transcript-viewer-before")

        ui.click("transcript_caption_text_0")
        editor.drive("key", "right", "cmd")
        editor.drive("key", "left", "alt")
        editor.drive("key", "left", "alt")
        editor.drive("key", "right", "alt", "shift")
        editor.drive("text", "your")
        editor.settle()
        draft = ui.capture("transcript-viewer-draft")
        x, y, width, height = ui.geometry()["picture"]
        changed = changed_pixels(
            baseline, draft,
            range(round(x + width * 0.08), round(x + width * 0.92), 3),
            range(round(y + height * 0.08), round(y + height * 0.92), 3),
        )
        assert changed > 0, "typing a transcript edit did not update the viewer live"

        ui.click("transcript_caption_0")
        editor.save()
        edited = ui.project()
        corrected = _caption(edited)
        assert corrected["text"] == "Keep your edits", corrected
        assert [word["text"] for word in corrected["words"]] == ["Keep", "your", "edits"], corrected["words"]
        assert (corrected["words"][0]["start"], corrected["words"][0]["end"]) == timing_by_text["Keep"]
        assert (corrected["words"][2]["start"], corrected["words"][2]["end"]) == timing_by_text["edits"]

        editor.key("z", "cmd")
        editor.save()
        assert ui.project() == before, "caption-text undo did not restore the original project"

        ui.wait(lambda: "transcript_caption_0" in ui.targets()
                and "transcript_caption_delete_0" in ui.targets())
        proof.command("seek", at=2)
        r5.ready(ui)
        editor.settle()
        before_delete = ui.capture("transcript-viewer-before-delete")
        ui.click("transcript_caption_delete_0")
        editor.save()
        assert not any(item["id"] == "speech" for track in ui.project()["tracks"]
                       for item in track["items"]), "transcript-row delete did not remove its caption"
        editor.settle()
        deleted = ui.capture("transcript-viewer-deleted")
        x, y, width, height = ui.geometry()["picture"]
        sample = (range(round(x + width * 0.08), round(x + width * 0.92), 3),
                  range(round(y + height * 0.08), round(y + height * 0.92), 3))
        delete_pixels = changed_pixels(before_delete, deleted, *sample)
        assert delete_pixels > 0, "deleting the caption did not change the viewer"

        editor.key("z", "cmd")
        editor.save()
        assert ui.project() == before, "caption-row delete undo did not restore the original project"
        editor.settle()
        restored = ui.capture("transcript-viewer-restored")
        assert changed_pixels(before_delete, restored, *sample) < delete_pixels, (
            "undo did not restore the caption in the viewer")
        ui.wait(lambda: "transcript_caption_0" in ui.targets())
        ui.click("transcript_caption_0")
        ui.wait(lambda: ui.app()["selection"] == "speech"
                and ui.app()["shown_frame"] == ui.app()["frame"])
        return {"live_viewer_pixels_changed": changed,
                "edited_text": corrected["text"],
                "unchanged_word_timings_preserved": True,
                "saved_on_leaving_field": True,
                "deleted_viewer_pixels_changed": delete_pixels,
                "caption_edit_undo": True, "row_delete_undo": True,
                "transcript_caption_seek_target": "transcript_caption_0"}
    finally:
        if editor is not None:
            editor.quit()
        proof.PROJECT_NAME, proof.AT = old_name, old_at
