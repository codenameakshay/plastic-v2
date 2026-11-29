"""Mailbox-only cases for the media and timeline batch."""

import app_steps
import gui3_steps
import r5_gui_steps as r5
import source_steps
from ui_steps import UI, audio_rms


def select(ui, item):
    assert r5.cli(ui, "app", "select", app_steps.project_path(ui), item)["selection"] == item


def save_edit(ui, action):
    try:
        ui.wait(lambda: ui.app()["dirty"])
    except AssertionError as error:
        raise AssertionError(f"{action} did not change the timeline") from error
    return r5.save(ui)


def timeline_action(ui, action, **fields):
    state = ui.proof.command("proof_timeline", action=action, **fields)
    assert state["command_error"] is None, state["command_error"]
    return state


def measure(ui, label, at):
    path = ui.render(label, at, 0.25)
    stream = ui.proof.run("ffprobe", "-v", "error", "-select_streams", "a:0",
                          "-show_entries", "stream=index", "-of", "csv=p=0", path)
    return audio_rms(path) if stream.strip() else 0.0


def clip_audio(proof, detach):
    ui = gui3_steps.start(proof, tone=True)
    item = ui.video()["items"][0]["id"]
    gain = {"volume": 70, "fade_in": r5.TICKS // 2}
    ui.seed({"op": "trim_start", "item": item, "start": 2 * r5.TICKS},
            {"op": "patch", "item": item, "set": {"audio": gain}})
    select(ui, item)
    r5.seek(ui, 3)
    before = ui.project()
    picture = ui.frame("original-picture", 3).pixels
    rms = measure(ui, "original-sound", 3)
    assert rms > 0.02, rms
    button = "timeline_detach_audio" if detach else "timeline_mute_selected"
    gui3_steps.control(ui, button)
    after = save_edit(ui, button)
    if detach:
        assert ui.item(item)["audio"] is None
        old = next(clip for track in before["tracks"] for clip in track["items"] if clip["id"] == item)
        tracks = [track for track in after["tracks"] if track["id"] not in {t["id"] for t in before["tracks"]}]
        assert len(tracks) == 1 and tracks[0]["kind"] == "audio"
        clip, = tracks[0]["items"]
        for field in ("start", "end", "src_in", "media"):
            assert clip[field] == old[field], field
        assert clip["gain"] == old["audio"]
        expected = rms
    else:
        assert ui.item(item)["audio"] == dict(gain, muted=True)
        expected = 0.0
    assert abs(measure(ui, "changed-sound", 3) - expected) < 0.001
    assert ui.frame("unchanged-picture", 3).pixels == picture
    r5.capture(ui, "after-clip-audio-action")

    def observe(phase):
        assert abs(measure(ui, phase + "-sound", 3) - (rms if phase == "undo" else expected)) < 0.001
        assert ui.frame(phase + "-picture", 3).pixels == picture

    r5.history(ui, before, after, observe)
    if not detach:
        timeline_action(ui, "shortcut", key="m")
        save_edit(ui, "M")
        assert abs(measure(ui, "unmuted-sound", 3) - rms) < 0.001
    r5.close(ui)
    return {"action": button, "before_rms": rms, "after_rms": expected, "undo_redo_rendered": True}


def close_gap(proof):
    ui = gui3_steps.start(proof)
    first = ui.video()["items"][0]["id"]
    ui.seed({"op": "split", "item": first, "at": 4 * r5.TICKS})
    latter = ui.video()["items"][1]["id"]
    ui.seed({"op": "trim_end", "item": first, "end": 2 * r5.TICKS},
            {"op": "move", "item": latter, "start": 6 * r5.TICKS},
            {"op": "add_track", "id": "other", "name": "Other", "kind": "video", "index": 1},
            {"op": "insert", "track": "other", "item": {
                "id": "other-title", "type": "text", "name": "Other", "text": "Other",
                "start": r5.TICKS, "end": 7 * r5.TICKS // 4,
                "style": {}, "look": {"transform": {"x": 0.0, "y": 0.0, "scale": 1.0, "rotation": 0.0}},
            }},
            {"op": "set_track", "track": "other", "locked": True})
    r5.seek(ui, 3)
    before = ui.project()
    gap = ui.frame("before-gap-close", 3).pixels
    following = ui.frame("source-before-gap-close", 7.5).pixels
    other = ui.frame("other-track-before-gap-close", 1.25).pixels
    assert other != ui.frame("before-other-title", 0.5).pixels
    timeline_action(ui, "select_gap", track=ui.video()["id"], at=3, menu=False)
    r5.capture(ui, "gap-control")
    gui3_steps.control(ui, "timeline_delete_gap")
    after = save_edit(ui, "timeline_delete_gap")
    assert ui.item(latter)["start"] == 2 * r5.TICKS
    assert ui.item(latter)["src_in"] == 4 * r5.TICKS
    assert next(t for t in after["tracks"] if t["id"] == "other") == next(
        t for t in before["tracks"] if t["id"] == "other"
    )
    closed = ui.frame("after-gap-close", 3.5).pixels
    assert closed == following and closed != gap
    assert ui.frame("other-track-after-gap-close", 1.25).pixels == other

    def observe(phase):
        actual = ui.frame(phase + "-gap", 3.5).pixels
        assert actual == (gap if phase == "undo" else closed)

    r5.history(ui, before, after, observe)
    track = ui.video()["id"]
    for menu in (False, True):
        r5.action(ui, "undo")
        assert r5.save(ui) == before
        timeline_action(ui, "select_gap", track=track, at=3, menu=menu)
        assert not ui.app()["dirty"] and ui.app()["selection"] is None
        r5.seek(ui, 1)
        if menu:
            r5.capture(ui, "selected-gap-menu")
            gui3_steps.control(ui, "timeline_gap_menu_delete")
        else:
            timeline_action(ui, "shortcut", key="delete")
        assert save_edit(ui, "Delete selected gap") == after
        assert ui.frame(f"selected-gap-closed-menu-{menu}", 3.5).pixels == closed
    r5.close(ui)
    return {"closed_seconds": 4, "other_track_unchanged": True, "undo_redo_rendered": True,
            "selected_gap_deleted_away_from_playhead": True, "context_menu": True}


def delete_track(proof):
    ui = gui3_steps.start(proof)
    original = ui.frame("picture-without-title", 2).pixels
    ui.seed({"op": "add_track", "id": "titles", "name": "Titles", "kind": "video", "index": 0},
            {"op": "insert", "track": "titles", "item": {
                "id": "title", "type": "text", "name": "Proof title", "text": "Delete this track",
                "start": 0, "end": 3 * r5.TICKS, "style": {"font_size": 110.0, "font_family": "Inter"},
                "look": {"transform": {"x": 0.0, "y": 0.0, "scale": 1.0, "rotation": 0.0}},
            }})
    select(ui, "title")
    r5.seek(ui, 2)
    before = ui.project()
    title = ui.frame("picture-with-title", 2).pixels
    assert title != original
    r5.capture(ui, "track-controls")
    for confirm in (False, True):
        gui3_steps.control(ui, "timeline_delete_track")
        gui3_steps.control(ui, "timeline_track_menu_delete")
        ui.wait(lambda: "timeline_track_delete_confirm" in ui.targets())
        assert not ui.app()["dirty"] and ui.project() == before
        if not confirm:
            r5.capture(ui, "track-delete-confirmation")
            gui3_steps.control(ui, "timeline_track_delete_cancel")
            ui.wait(lambda: "timeline_track_delete_confirm" not in ui.targets())
            assert not ui.app()["dirty"] and ui.project() == before
        else:
            gui3_steps.control(ui, "timeline_track_delete_confirm")
    after = save_edit(ui, "Confirm track deletion")
    assert after["tracks"] == [t for t in before["tracks"] if t["id"] != "titles"]
    assert after["media"] == before["media"]
    assert ui.app()["selection"] is None
    assert ui.frame("picture-after-delete", 2).pixels == original

    def observe(phase):
        assert ui.frame(phase + "-track", 2).pixels == (title if phase == "undo" else original)

    r5.history(ui, before, after, observe)
    r5.close(ui)
    return {"other_tracks_and_media_unchanged": True, "undo_redo_rendered": True,
            "cancel_preserves_project": True, "confirmed_delete": True}


def transition_at_playhead(proof, *, paired=False):
    ui = gui3_steps.start(proof)
    first = ui.video()["items"][0]["id"]
    ui.seed({"op": "split", "item": first, "at": 4 * r5.TICKS})
    middle = ui.video()["items"][1]["id"]
    ui.seed({"op": "split", "item": middle, "at": 11 * r5.TICKS // 2})
    second = ui.video()["items"][2]["id"]
    ui.seed({"op": "delete", "item": middle}, {"op": "move", "item": second, "start": 4 * r5.TICKS})
    r5.seek(ui, 3.875)
    before = ui.project()
    sharp = ui.frame("before-dissolve", 3.875).pixels
    r5.seek(ui, 4)
    gui3_steps.control(ui, "timeline_transition_at_playhead")
    after = save_edit(ui, "timeline_transition_at_playhead")
    assert ui.item(first)["look"]["transition_out"] == ui.item(second)["look"]["transition_in"]
    assert ui.item(second)["look"]["transition_in"]["preset"] == "dissolve"
    ui.wait(lambda: "active_motion_panel" in ui.targets())
    r5.capture(ui, "cut-motion-controls")
    blended = ui.frame("after-dissolve", 3.875).pixels
    assert blended != sharp
    gui3_steps.control(ui, "clip_properties")
    ui.wait(lambda: "active_clip_properties" in ui.targets() and "active_motion_panel" not in ui.targets())
    timeline_action(ui, "shortcut", key="t")
    ui.wait(lambda: "active_motion_panel" in ui.targets())
    assert not ui.app()["dirty"] and ui.project() == after

    def observe(phase):
        assert ui.frame(phase + "-dissolve", 3.875).pixels == (sharp if phase == "undo" else blended)

    r5.history(ui, before, after, observe)
    if paired:
        r5.seek(ui, 4)
        timeline_action(ui, "shortcut", key="t")
        ui.wait(lambda: "active_motion_panel" in ui.targets())
        gui3_steps.control(ui, "transition_longer_0")
        longer = save_edit(ui, "Lengthen paired transition")
        outgoing = ui.item(first)["look"]["transition_out"]
        incoming = ui.item(second)["look"]["transition_in"]
        assert outgoing == incoming
        old = next(item for track in after["tracks"] for item in track["items"] if item["id"] == second)
        assert incoming["duration"] == old["look"]["transition_in"]["duration"] + r5.TICKS // 10
        expanded_blend = ui.frame("lengthened-dissolve", 3.875).pixels
        assert expanded_blend != blended

        def observe_duration(phase):
            assert ui.frame(phase + "-paired-duration", 3.875).pixels == (
                blended if phase == "undo" else expanded_blend)

        r5.history(ui, after, longer, observe_duration)
    r5.close(ui)
    return {"paired_dissolve": True, "reopen_preserves_preset": True, "undo_redo_rendered": True,
            "paired_duration_control": paired}


def keyframe_lanes(proof):
    ui = gui3_steps.start(proof)
    item = ui.video()["items"][0]["id"]
    ui.seed({"op": "patch", "item": item, "set": {"look": {
        "keyframes": [
            {"property": "x", "keyframes": [{"time": r5.TICKS, "value": 0.0},
                                            {"time": 4 * r5.TICKS, "value": 80.0}]},
            {"property": "opacity", "keyframes": [{"time": 2 * r5.TICKS, "value": 0.5}]},
        ],
    }}})
    r5.seek(ui, 0)
    before = ui.project()
    row = proof.video_row()
    first = f"timeline_keyframe_{row}_0"
    other = f"timeline_keyframe_{row}_1"
    assert f"{first}_next" not in ui.targets()
    collapsed = r5.capture(ui, "keyframe-lanes-collapsed")
    timeline_action(ui, "shortcut", key="u")
    ui.wait(lambda: f"{first}_next" in ui.targets() and f"{other}_next" in ui.targets())
    expanded = r5.capture(ui, "keyframe-lanes-expanded")
    assert expanded.pixels != collapsed.pixels
    for button, seconds in [(f"{first}_next", 1), (f"{first}_next", 4),
                            (f"{first}_prev", 1), (f"{other}_next", 2)]:
        gui3_steps.control(ui, button)
        app_steps.displayed(ui, seconds * before["canvas"]["fps"])
    gui3_steps.control(ui, f"timeline_keyframe_track_{row}")
    ui.wait(lambda: not any(name.startswith(f"timeline_keyframe_{row}_") for name in ui.targets()))
    assert not ui.app()["dirty"] and ui.project() == before
    r5.close(ui)
    return {"scope": "per-property", "visited_seconds": [1, 4, 1, 2], "project_unchanged": True}


def replace_clip(proof):
    ui = gui3_steps.start(proof)
    item = ui.video()["items"][0]["id"]
    second = proof.OUT / "zz-replacement.mp4"
    r5.fixture(proof, second, video="color=blue:s=320x180:r=24:d=7,"
               "drawbox=color=lime:t=fill:enable='gte(t,1.5)'")
    r5.cli(ui, "media", "add", app_steps.project_path(ui), second, "--id", "replacement", "--copy")
    ui.wait(lambda: "replacement" in ui.project()["media"])
    ui.seed({"op": "trim_end", "item": item, "end": 3 * r5.TICKS},
            {"op": "move", "item": item, "start": r5.TICKS})
    r5.seek(ui, 2)
    before = ui.project()
    original_pixel = ui.frame("original-clip", 2).pixels
    original_item = ui.item(item)
    for confirm in (False, True):
        timeline_action(ui, "clip_menu", item=item)
        gui3_steps.control(ui, "timeline_replace_clip")
        gui3_steps.control(ui, "replace_asset_1")
        ui.wait(lambda: (ui.app()["source_preview"] or {}).get("media") == "replacement")
        timeline_action(ui, "replacement_seek", at=2)
        ui.wait(lambda: (ui.app()["source_preview"] or {}).get("shown") == 2)
        x, y = ui.targets()["library_source_picture"]
        rgb = r5.capture(ui, f"replacement-source-confirm-{confirm}").rgb(x, y)
        assert source_steps.saturated(rgb, 1), rgb
        gui3_steps.control(ui, "replace_use_position")
        gui3_steps.control(ui, "replace_preview_range")
        ui.wait(lambda: (state := ui.app()["source_preview"]) and state["playing"] and state["time"] >= 2)
        ui.wait(lambda: (state := ui.app()["source_preview"]) and not state["playing"] and state["time"] == 5)
        assert not ui.app()["dirty"] and ui.project() == before
        gui3_steps.control(ui, "replace_confirm" if confirm else "replace_cancel")
        ui.wait(lambda: "replace_cancel" not in ui.targets())
        if not confirm:
            assert not ui.app()["dirty"] and ui.project() == before
    after = save_edit(ui, "Replace clip")
    replaced = ui.item(item)
    assert replaced["media"] == "replacement" and replaced["src_in"] == 2 * r5.TICKS
    assert (replaced["start"], replaced["end"]) == (original_item["start"], original_item["end"])
    assert replaced["speed"]["source_end"] == 5 * r5.TICKS
    changed = ui.frame("replaced-clip", 2).pixels
    assert changed != original_pixel
    def observe(phase):
        assert ui.frame(f"{phase}-replacement", 2).pixels == (original_pixel if phase == "undo" else changed)

    r5.history(ui, before, after, observe)
    r5.close(ui)
    return {"cancel_preserved_project": True, "source_in_seconds": 2, "undo_redo_rendered": True}


def owned_clip(proof, source):
    bundle = proof.OUT / proof.PROJECT_NAME
    assert source.parent == bundle
    proof.run(proof.BIN / "plastic", "new", source, "-o", bundle)
    return UI(proof, proof.Editor())


def download_clip(proof):
    bundle = proof.OUT / proof.PROJECT_NAME
    bundle.mkdir()
    source = bundle / "three-colors.mp4"
    r5.fixture(proof, source, video="color=red:s=320x180:r=24:d=5,"
               "drawbox=color=blue:t=fill:enable='between(t,1,3)',"
               "drawbox=color=lime:t=fill:enable='gte(t,3)'")
    ui = owned_clip(proof, source)
    item = ui.video()["items"][0]["id"]
    ui.seed({"op": "trim_start", "item": item, "start": r5.TICKS},
            {"op": "trim_end", "item": item, "end": 3 * r5.TICKS})
    before = ui.project()
    path = bundle / "proof-three-colors-clip.mp4"
    for confirm in (False, True):
        timeline_action(ui, "clip_menu", item=item)
        gui3_steps.control(ui, "timeline_download_clip")
        ui.wait(lambda: "media_save_confirm" in ui.targets())
        assert not path.exists()
        gui3_steps.control(ui, "media_save_confirm" if confirm else "media_save_cancel")
        ui.wait(lambda: "media_save_confirm" not in ui.targets())
        if not confirm:
            assert not path.exists()
    ui.wait(path.is_file)
    duration = proof.run("ffprobe", "-v", "error", "-show_entries", "format=duration",
                         "-of", "csv=p=0", path)
    assert float(duration) == 2.0, duration
    output = proof.run("ffmpeg", "-nostdin", "-v", "error", "-ss", "0.5", "-i", path,
                       "-vf", "scale=1:1", "-frames:v", "1", "-pix_fmt", "rgb24",
                       "-threads", "1", "-f", "rawvideo", proof.OUT / "clip-color.rgb")
    assert not output
    rgb = tuple((proof.OUT / "clip-color.rgb").read_bytes())
    assert source_steps.saturated(rgb, 2), rgb
    assert not ui.app()["dirty"] and ui.project() == before
    r5.close(ui)
    return {"cancel_did_not_write": True, "duration_seconds": 2, "source_rgb": rgb}


def remove_silences(proof):
    bundle = proof.OUT / proof.PROJECT_NAME
    bundle.mkdir()
    source = bundle / "pause-between-tones.mp4"
    proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
              "color=blue:s=320x180:r=24:d=6,drawbox=color=lime:t=fill:enable='gte(t,4)'",
              "-f", "lavfi", "-i",
              r"aevalsrc=if(between(t\,2\,4)\,0\,0.5*sin(2*PI*440*t)):s=48000:d=6",
              "-c:v", "libx264", "-threads", "2", "-pix_fmt", "yuv420p", "-c:a", "aac", source)
    ui = owned_clip(proof, source)
    item = ui.video()["items"][0]["id"]
    ui.seed({"op": "add_track", "id": "untouched", "name": "Untouched", "kind": "audio", "index": 1})
    select(ui, item)
    r5.seek(ui, 1)
    before = ui.project()
    silent = measure(ui, "original-pause", 3)
    assert silent < 0.002, silent
    timeline_action(ui, "shortcut", key="shift-s")
    after = save_edit(ui, "Shift+S")
    left, right = ui.video()["items"]
    assert abs(left["end"] / r5.TICKS - 2.1) < 0.05, (left, right)
    assert right["start"] == left["end"]
    assert abs(right["src_in"] / r5.TICKS - 3.9) < 0.05, right
    others = lambda project: [track for track in project["tracks"] if track["id"] != ui.video()["id"]]
    assert others(after) == others(before)
    joined = measure(ui, "shortened-pause", 3)
    assert joined > 0.05, joined
    r5.capture(ui, "silence-removed")

    def observe(phase):
        expect = silent if phase == "undo" else joined
        assert abs(measure(ui, f"{phase}-pause", 3) - expect) < 0.002

    r5.history(ui, before, after, observe)
    r5.close(ui)
    return {"kept_source_trim": True, "removed_seconds": 1.8, "undo_redo_rendered": True}


def clean_voice(proof):
    bundle = proof.OUT / proof.PROJECT_NAME
    bundle.mkdir()
    source = bundle / "speech-and-rumble.mp4"
    proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
              "color=red:s=320x180:r=24:d=5", "-f", "lavfi", "-i",
              "aevalsrc=0.35*sin(2*PI*32*t)+0.1*sin(2*PI*440*t):s=48000:d=5",
              "-c:v", "libx264", "-threads", "2", "-pix_fmt", "yuv420p", "-c:a", "aac", source)
    ui = owned_clip(proof, source)
    item = ui.video()["items"][0]["id"]
    ui.seed({"op": "split", "item": item, "at": 3 * r5.TICKS})
    first, second = ui.video()["items"]
    r5.seek(ui, 2)
    before = ui.project()
    picture = ui.frame("before-clean-voice", 2).pixels
    original = measure(ui, "original-mix", 2)
    original_second = measure(ui, "untargeted-before-clean", 4)
    timeline_action(ui, "clip_menu", item=item)
    gui3_steps.control(ui, "timeline_clean_voice")
    after = save_edit(ui, "Clean voice")
    target = ui.item(item)
    assert target["media"] == first["media"]
    assert target["audio_source"] != first["media"]
    assert ui.item(second["id"]) == second
    wav = after["media"][target["audio_source"]]
    assert wav["name"] == "cleaned-voice.wav" and (bundle / wav["path"]).is_file()
    clean = measure(ui, "cleaned-mix", 2)
    assert 0.02 < clean < original * 0.7, (clean, original)
    assert abs(measure(ui, "untargeted-after-clean", 4) - original_second) < 0.002
    r5.capture(ui, "clean-voice-complete")

    def observe(phase):
        expected = original if phase == "undo" else clean
        assert abs(measure(ui, f"{phase}-clean-mix", 2) - expected) < 0.002
        assert ui.frame(f"{phase}-clean-picture", 2).pixels == picture

    r5.history(ui, before, after, observe)
    r5.close(ui)
    return {"before_rms": original, "after_rms": clean, "untargeted_mix_unchanged": True,
            "undo_redo_rendered": True}


CASES = {
    "u3-timeline-detach-audio": lambda proof: clip_audio(proof, True),
    "u3-timeline-mute": lambda proof: clip_audio(proof, False),
    "u3-timeline-delete-gap": close_gap,
    "u3-timeline-delete-track": delete_track,
    "u3-timeline-transition-at-playhead": transition_at_playhead,
    "u3-timeline-keyframe-lanes": keyframe_lanes,
    "u3-timeline-replace-clip": replace_clip,
    "u3-timeline-remove-silences": remove_silences,
    "u3-timeline-download-clip": download_clip,
    "u3-timeline-clean-voice": clean_voice,
}


if __name__ == "__main__":
    import os

    import run

    os.environ["PLASTIC_GUI_CAPTURE_ONLY"] = "1"
    os.environ["PLASTIC_GUI_MIN_IDLE_SECONDS"] = "600"
    raise SystemExit(run.main())
