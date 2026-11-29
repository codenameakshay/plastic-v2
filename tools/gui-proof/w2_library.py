"""Capture-only checks for Library card actions and unused-media relinking."""

import hashlib
from pathlib import Path

import app_steps
import gui3_steps
import r5_gui_steps as r5
import u3_media_timeline as u3


def start(proof):
    bundle = proof.OUT / proof.PROJECT_NAME
    bundle.mkdir()
    src = bundle / "alpha-timeline.mp4"
    r5.fixture(proof, src)
    ui = u3.owned_clip(proof, src)
    for ident, color in [("bravo", "blue"), ("charlie", "red")]:
        path = bundle / f"{ident}.mp4"
        r5.fixture(proof, path, video=f"color={color}:s=320x180:r=24:d=3")
        r5.cli(ui, "media", "add", bundle, path, "--id", ident)
    ui.wait(lambda: "library_menu_2" in ui.targets())
    return ui, bundle, src


def cards(proof):
    ui, bundle, source = start(proof)
    before = ui.project()
    preview = ui.app()["browser_selection"]
    select = lambda: ui.app()["library_selection"]
    gui3_steps.control(ui, "library_menu_1")
    gui3_steps.control(ui, "library_choose_menu_1")
    ui.wait(lambda: select() == ["bravo"])
    assert ui.app()["browser_selection"] == preview
    gui3_steps.control(ui, "library_select_all")
    ui.wait(lambda: select() == ["bravo", "charlie", "source"])
    gui3_steps.control(ui, "library_delete_batch")
    ui.wait(lambda: "Cannot delete media" in (ui.app()["status"] or ""))
    assert not ui.app()["dirty"] and ui.project() == before
    gui3_steps.control(ui, "library_clear")
    ui.wait(lambda: select() == [])
    assert ui.app()["browser_selection"] == preview

    gui3_steps.control(ui, "library_menu_1")
    gui3_steps.control(ui, "library_download")
    gui3_steps.control(ui, "media_save_confirm")
    out = bundle / "proof-bravo.mp4"
    ui.wait(out.is_file)
    bravo = bundle / "bravo.mp4"
    assert out.read_bytes() == bravo.read_bytes()

    early = ui.proof.command("editor_action", action="activate_control", control="library_delete_confirm")
    assert early["command_error"] and not ui.app()["dirty"] and ui.project() == before
    for confirm in (False, True):
        gui3_steps.control(ui, "library_menu_1")
        gui3_steps.control(ui, "library_delete_card")
        ui.wait(lambda: "library_delete_confirm" in ui.targets())
        response = ui.proof.command("editor_action", action="add_title")
        assert response["command_error"], "mailbox edited behind deletion confirmation"
        r5.capture(ui, f"library-remove-confirm-{confirm}")
        assert not ui.app()["dirty"] and ui.project() == before
        gui3_steps.control(ui, "library_delete_confirm" if confirm else "library_delete_cancel")
        ui.wait(lambda: "library_delete_confirm" not in ui.targets())
    after = u3.save_edit(ui, "Delete library media")
    assert after["media"] == {key: value for key, value in before["media"].items() if key != "bravo"}
    assert after["tracks"] == before["tracks"]
    assert source.is_file() and bravo.is_file()
    r5.history(ui, before, after, lambda phase: ui.wait(
        lambda: len([name for name in ui.targets() if name.startswith("library_menu_")])
        == (3 if phase == "undo" else 2)))
    r5.close(ui)
    return {"download_sha256": hashlib.sha256(out.read_bytes()).hexdigest(),
            "used_asset_deletion_refused": True, "cancel_preserved_assets": True,
            "source_files_kept": True, "preview_selection_independent": True}


def relink(proof):
    ui, bundle, _ = start(proof)
    replacement = bundle / "replacement-media"
    replacement.mkdir()
    outside = proof.OUT / "charlie.mp4"
    (bundle / "bravo.mp4").rename(replacement / "bravo.mp4")
    (bundle / "charlie.mp4").rename(outside)
    (replacement / "charlie.mp4").symlink_to(outside)
    # Refresh cache paths after physically moving the sources.
    r5.cli(ui, "app", "reload", app_steps.project_path(ui))
    before = ui.project()
    ui.wait(lambda: "library_locate_folder" in ui.targets())
    gui3_steps.control(ui, "library_locate_folder")
    r5.action(ui, "submit_prompt", text="replacement-media")
    after = u3.save_edit(ui, "Locate folder")
    assert after["media"]["bravo"]["path"].endswith("/replacement-media/bravo.mp4")
    assert after["media"]["charlie"] == before["media"]["charlie"]
    assert after["tracks"] == before["tracks"]
    (replacement / "charlie.mp4").rename(replacement / "outside-link.mp4")
    outside.rename(replacement / "charlie.mp4")
    gui3_steps.control(ui, "library_menu_2")
    gui3_steps.control(ui, "library_relink")
    r5.action(ui, "submit_prompt", text="replacement-media/charlie.mp4")
    fixed = u3.save_edit(ui, "Locate file")
    assert fixed["media"]["charlie"]["path"].endswith("/replacement-media/charlie.mp4")
    assert fixed["tracks"] == before["tracks"]
    r5.action(ui, "undo")
    assert r5.save(ui) == after
    r5.action(ui, "undo")
    assert r5.save(ui) == before
    r5.action(ui, "redo")
    assert r5.save(ui) == after
    r5.action(ui, "redo")
    assert r5.save(ui) == fixed
    r5.capture(ui, "library-relinked")
    r5.close(ui)
    return {"relinked_unused_assets": 2, "symlink_escape_refused": True, "timeline_unchanged": True}


def conversion(proof):
    bundle = proof.OUT / proof.PROJECT_NAME
    bundle.mkdir()
    source = bundle / "timeline.mp4"
    r5.fixture(proof, source)
    ui = u3.owned_clip(proof, source)
    image = bundle / "convert-me.tiff"
    proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
              "color=lime:s=320x180:d=1", "-threads", "1", "-frames:v", "1", image)
    original = image.read_bytes()
    u3.timeline_action(ui, "ingest_media", file=image.name)
    after = u3.save_edit(ui, "Convert TIFF")
    ident, = [id for id in after["media"] if id != "source"]
    result = after["media"][ident]
    out = bundle / result["path"]
    assert out.suffix == ".png" and out.read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
    assert result["type"] == "image" and (result["width"], result["height"]) == (320, 180)
    assert image.read_bytes() == original
    bad = bundle / "broken.tiff"
    bad.write_bytes(b"not an image")
    u3.timeline_action(ui, "ingest_media", file=bad.name)
    ui.wait(lambda: "library_conversion_error_0" in ui.targets())
    assert ui.project() == after and not ui.app()["dirty"]
    r5.capture(ui, "library-conversion-result")
    r5.close(ui)
    return {"converted_asset": "png", "broken_input_left_project_unchanged": True}


def mixed_analyzer_error(proof):
    """GUI regression fixture: filtered Visual hits survive Speech failure and jump in-source."""
    whisper_model = (Path.home() / "Library/Application Support/plastic/models/"
                     / "ggml-large-v3-turbo-q5_0.bin")
    assert not whisper_model.exists(), "proof HOME must not inherit a Whisper model"
    whisper_model.parent.mkdir(parents=True)
    whisper_model.touch()
    wrapper = proof.OUT / "chat-bin" / "whisper-cli"
    wrapper.write_text("""#!/bin/sh
scratch=${0%/chat-bin/whisper-cli}
touch "$scratch/insight-retry-started"
i=0
while [ ! -e "$scratch/insight-retry-release" ] && [ "$i" -lt 200 ]; do
    /bin/sleep 0.05
    i=$((i + 1))
done
printf '%s\n' 'Deliberate Speech analysis failure' >&2
exit 1
""")
    wrapper.chmod(0o700)
    ui, bundle, _ = start(proof)
    source = bundle / "insights-with-audio.mp4"
    r5.fixture(proof, source, tone=True)
    r5.cli(ui, "media", "add", bundle, source, "--id", "insights-with-audio", "--copy")
    state = r5.action(ui, "activate_control", control="insights-fixture:insights-with-audio")
    assert not state.get("command_error"), state
    before = ui.app()
    assert before["source_preview"] is None
    retry = "insight-retry-insights-with-audio-speech"
    ui.wait(lambda: {retry, "insight-segment_0", "insight-segment_1", "insight-segment_2"}
            <= ui.targets().keys())
    r5.capture(ui, "insight-clip-results-with-speech-failure")
    gui3_steps.control(ui, "library_insights_back")

    gui3_steps.control(ui, "library_toolbar_more")
    gui3_steps.control(ui, "library_insight_search")
    r5.action(ui, "submit_prompt", text="amber")
    ui.wait(lambda: "insight-segment_0" in ui.targets()
            and "insight-segment_1" in ui.targets()
            and "insight-retry-insights-with-audio-speech" in ui.targets())
    targets = ui.targets()
    assert "insight-segment_2" not in targets, targets
    assert "insight-retry-insights-with-audio-visual" not in targets, targets

    gui3_steps.control(ui, retry)
    try:
        ui.wait((proof.OUT / "insight-retry-started").is_file, seconds=12)
        ui.wait(lambda: retry not in ui.targets()
                and "insight-segment_0" in ui.targets()
                and "insight-segment_1" in ui.targets())
        r5.capture(ui, "insight-results-during-speech-retry")
    finally:
        (proof.OUT / "insight-retry-release").touch()
    ui.wait(lambda: retry in ui.targets()
            and "insight-segment_0" in ui.targets()
            and "insight-segment_1" in ui.targets(), seconds=15)
    r5.capture(ui, "insight-results-after-speech-failure")
    gui3_steps.control(ui, "insight-segment_0")
    sought = ui.wait(lambda: state if (state := ui.app()).get("source_preview")
                     and abs(state["source_preview"]["time"] - 1.) < 0.05 else None)
    assert sought["playhead"] == before["playhead"] and sought["frame"] == before["frame"], sought
    assert sought["source_preview"]["media"] == "insights-with-audio", sought["source_preview"]
    r5.close(ui)
    return {"search": "amber", "matching_visual_rows": 2,
            "failed_speech_retry_target": "insight-retry-insights-with-audio-speech",
            "successful_visual_retry_absent": True,
            "source_preview_seek_seconds": sought["source_preview"]["time"],
            "editor_playhead_unchanged": sought["playhead"]}


CASES = {"w2-library-cards": cards, "w2-library-relink": relink, "w2-library-conversion": conversion,
         "w2-library-insights-partial": mixed_analyzer_error}
