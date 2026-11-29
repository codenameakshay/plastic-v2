"""Exact-phrase search and caption consistency proof for long transcripts."""

import json

import r5_gui_steps as r5
from ui_steps import UI, changed_pixels


STEP = "r18-transcript-search"
ROW_COUNT = 360
MATCH_PHRASE = "violet harbor lantern"
MATCH_ROWS = (49, 177, ROW_COUNT - 1)
MATCH_IDS = tuple(f"speech-{index}" for index in MATCH_ROWS)
DECOYS = {
    0: "violet blue harbor lantern",
    1: "violet harbor, lantern",
    2: "violet harbor",
}


def _caption(project, item_id):
    return next(item for track in project["tracks"] for item in track["items"]
                if item["id"] == item_id)


def exercise(proof):
    old_name, old_at = proof.PROJECT_NAME, proof.AT
    proof.PROJECT_NAME, proof.AT = "r18-transcript-long.plastic", 4
    source = proof.OUT / "r18-transcript-source.mp4"
    bundle = proof.OUT / proof.PROJECT_NAME
    r5.fixture(proof, source, video="color=0x304860:s=640x360:r=30:d=8")
    proof.run(proof.BIN / "plastic", "new", source, "-o", bundle)

    ticks = 705600000
    ops = [{
        "op": "insert", "track": "Captions", "item": {
            "id": f"speech-{index}", "type": "caption", "name": f"Speech {index}",
            "text": (DECOYS[index] if index in DECOYS else
                     f"A quiet {MATCH_PHRASE} appears in result {index}"
                     if index in MATCH_ROWS else f"Background transcript row {index}"),
            "words": ([{"text": word, "start": word_index * ticks // 8,
                        "end": (word_index + 1) * ticks // 8}
                       for word_index, word in enumerate(
                           f"A quiet {MATCH_PHRASE} appears in result {index}".split())]
                      if index in MATCH_ROWS else []),
            "start": index * 2 * ticks,
            "end": (index * 2 + 2) * ticks,
            "style": {"preset": "classic", "highlight": "#FFFFFF"},
        },
    } for index in range(ROW_COUNT)]
    seed = proof.OUT / "r18-transcript-seed.json"
    seed.write_text(json.dumps(ops))
    proof.run(proof.BIN / "plastic", "edit", bundle, "--ops", seed)

    editor = None
    try:
        editor = proof.Editor(startup_timeout=90)
        ui = UI(proof, editor)
        ui.wait(lambda: ui.app()["shown_frame"] == ui.app()["frame"])
        ui.click("rail_captions")
        ui.wait(lambda: "transcript_search" in ui.targets())
        before = ui.project()
        original = _caption(before, MATCH_IDS[-1])
        timing_by_text = {word["text"]: (word["start"], word["end"])
                          for word in original["words"]}

        ui.click("transcript_search")
        editor.drive("key", "a", "cmd")
        editor.drive("text", MATCH_PHRASE.upper())
        ui.wait(lambda: all(f"transcript_caption_{index}" in ui.targets() for index in range(len(MATCH_ROWS)))
                and f"transcript_caption_{len(MATCH_ROWS)}" not in ui.targets())
        matches = ui.project()
        assert len([item for track in matches["tracks"] for item in track["items"]
                    if item.get("type") == "caption"]) == ROW_COUNT, "search mutated the saved transcript"
        jumps = []
        for result_index, item_id in enumerate(MATCH_IDS):
            ui.click(f"transcript_caption_{result_index}")
            ui.wait(lambda item_id=item_id: ui.app()["selection"] == item_id)
            ui.wait(lambda: ui.app()["shown_frame"] == ui.app()["frame"])
            assert abs(ui.app()["playhead"] - _caption(before, item_id)["start"] / ticks) < 0.05
            jumps.append(item_id)
        ui.click("transcript_search")
        editor.key("m")
        ui.wait(lambda: "transcript_caption_0" not in ui.targets())
        editor.key("backspace")
        ui.wait(lambda: f"transcript_caption_{len(MATCH_IDS) - 1}" in ui.targets())
        assert ui.app()["selection"] == MATCH_IDS[-1] and not ui.app()["dirty"], (
            "search typing ran a timeline shortcut")
        baseline = ui.capture("transcript-search-before-edit")

        edit_index = len(MATCH_ROWS) - 1
        ui.wait(lambda: f"transcript_caption_text_{edit_index}" in ui.targets())
        ui.click(f"transcript_caption_text_{edit_index}")
        editor.drive("key", "right", "cmd")
        for _ in range(5):
            editor.drive("key", "left", "alt")
        editor.drive("key", "right", "alt", "shift")
        editor.drive("text", "beacon")
        editor.settle()
        live = ui.capture("transcript-search-live")
        x, y, width, height = ui.geometry()["picture"]
        live_changes = changed_pixels(
            baseline, live,
            range(round(x + width * 0.08), round(x + width * 0.92), 3),
            range(round(y + height * 0.08), round(y + height * 0.92), 3),
        )
        assert live_changes > 0, "inline caption draft did not update the viewer"
        assert f"transcript_caption_{edit_index}" in ui.targets(), "the query hid the active edit"
        editor.key("enter")
        ui.wait(lambda: f"transcript_caption_{edit_index}" not in ui.targets())
        editor.save()
        saved_capture = ui.capture("transcript-search-saved")
        x, y, width, height = ui.geometry()["picture"]
        saved_viewer_delta = changed_pixels(
            live, saved_capture,
            range(round(x + width * 0.08), round(x + width * 0.92), 3),
            range(round(y + height * 0.08), round(y + height * 0.92), 3),
        )
        assert saved_viewer_delta == 0, "saved caption rendered differently from the inline draft"
        edited = _caption(ui.project(), MATCH_IDS[-1])
        assert edited["text"] == f"A quiet violet harbor beacon appears in result {ROW_COUNT - 1}", edited["text"]
        for word in edited["words"]:
            if word["text"] != "beacon":
                assert (word["start"], word["end"]) == timing_by_text[word["text"]], (
                    "caption text correction changed an unchanged word timing", word)
        corrected_word = next(word for word in edited["words"] if word["text"] == "beacon")
        replaced_word = "lantern"
        assert (corrected_word["start"], corrected_word["end"]) == timing_by_text[replaced_word], (
            "one-to-one caption correction did not retain the replaced word's timing", corrected_word)
        after = ui.project()
        unchanged = lambda project: {item["id"]: item for track in project["tracks"] for item in track["items"]
                                    if item["id"] != MATCH_IDS[-1]}
        assert unchanged(after) == unchanged(before), "editing one hit changed a neighboring transcript row"

        editor.key("z", "cmd")
        editor.save()
        assert ui.project() == before, "caption edit undo did not restore the complete saved transcript"
        ui.wait(lambda: "transcript_search_clear" in ui.targets())
        ui.click("transcript_search_clear")
        ui.wait(lambda: "transcript_caption_0" in ui.targets()
                and "transcript_caption_3" in ui.targets())
        return {"caption_rows": ROW_COUNT, "searched_phrase": MATCH_PHRASE,
                "match_items": MATCH_IDS, "jumps": jumps, "exact_phrase_only": True,
                "search_preserved_saved_rows": True, "selected_match": True,
                "inline_viewer_updated": live_changes, "saved_viewer_delta": saved_viewer_delta,
                "saved_text_matches_edit": True,
                "unchanged_word_timing_preserved": True, "corrected_word_timing_preserved": True,
                "neighboring_word_timings_unchanged": True, "undo_restored_transcript": True,
                "clear_restored_unfiltered_rows": True}
    finally:
        if editor is not None:
            editor.quit()
        proof.PROJECT_NAME, proof.AT = old_name, old_at
