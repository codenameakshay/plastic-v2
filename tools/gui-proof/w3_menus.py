"""Capture-only proof of File, Window, and Help actions from their installed menu models."""

import hashlib
import json
import os
import zipfile

import gui3_steps
import app_steps
import r5_gui_steps as r5
import u3_media_timeline as u3


def choose(ui, title, **fields):
    return r5.action(ui, "project_menu", title=title, **fields)


def request_args(ui, prefix):
    status = ui.app().get("status") or ""
    if not status.startswith(prefix):
        return None
    # serde records Unix OsString arguments as bytes, including non-UTF-8 paths.
    return [os.fsdecode(bytes(arg["Unix"])) for arg in json.loads(status[len(prefix):])]


def launch_request(ui):
    return request_args(ui, "Project launch request: ")


def new_project(proof):
    ui = gui3_steps.start(proof)
    before = ui.project()
    path = proof.OUT / proof.PROJECT_NAME / "Another cut.plastic"
    choose(ui, "New Project", paths=["Another cut.plastic"])
    ui.wait(lambda: launch_request(ui) == ["app", "open", str(path), "--focus"])
    project = json.loads((path / "project.json").read_text())["project"]
    assert project["name"] == "Another cut"
    assert project["id"] != before["id"] and not project["media"]
    assert all(not track["items"] for track in project["tracks"])
    assert ui.project() == before
    r5.capture(ui, "new-project-launch-request")
    r5.close(ui)
    return {"blank_project": True, "created_bundle": str(path), "focus_performed": False}


def open_project(proof):
    ui = gui3_steps.start(proof)
    path = proof.OUT / proof.PROJECT_NAME / "Another cut.plastic"
    before = ui.project()
    r5.cli(ui, "project", "create", "Another cut", "--out", path)
    choose(ui, "Open Project…", paths=["Another cut.plastic"])
    ui.wait(lambda: launch_request(ui) == ["project", "open", str(path), "--focus"])
    assert ui.project() == before
    r5.capture(ui, "open-project-launch-request")
    r5.close(ui)
    return {"focus_performed": False, "picked_bundle": str(path)}


def save_as(proof):
    ui = gui3_steps.start(proof)
    bundle = proof.OUT / proof.PROJECT_NAME
    output = proof.OUT / "Portable cut.plasticproj"

    r5.action(ui, "add_title")
    ui.wait(lambda: ui.app()["dirty"])
    before = r5.save(ui)
    history = r5.cli(ui, "history", bundle)["revisions"]
    assert history, "Save As fixture must exercise a non-empty project history"

    choose(ui, "Save Project As…", paths=[output.name])
    ui.wait(lambda: ui.app()["status"] == "Project copy saved")
    assert output.is_file() and output.stat().st_size > 0
    assert ui.project() == before
    with zipfile.ZipFile(output) as package:
        assert package.testzip() is None
        project = json.loads(package.read("project.json"))["project"]
        assert project["tracks"] == before["tracks"]
        assert set(project["media"]) == set(before["media"])
        revisions = {int(name.split("/")[-1].split(".")[0])
                     for name in package.namelist()
                     if name.startswith(".revs/") and name.endswith(".json")
                     and name.count("/") == 1}
        expected_revisions = {entry["rev"] for entry in history}
        assert revisions == expected_revisions, (revisions, expected_revisions)
        def check_media(source, archived):
            assert set(source["media"]) == set(archived["media"])
            for media, asset in archived["media"].items():
                original = source["media"][media]["path"]
                assert asset["path"].startswith("media/"), asset
                assert package.read(asset["path"]) == (bundle / original).read_bytes()
                asset["path"] = original

        check_media(before, project)
        for revision in expected_revisions:
            snapshot = f".revs/{revision}.json"
            original = json.loads((bundle / snapshot).read_bytes())
            archived = json.loads(package.read(snapshot))
            check_media(original["project"], archived["project"])
            assert archived == original, snapshot
    r5.capture(ui, "save-as")
    r5.close(ui)
    return {"package_sha256": hashlib.sha256(output.read_bytes()).hexdigest(),
            "packaged_media_bytes_match": True,
            "history_revisions": sorted(expected_revisions),
            "history_snapshots_match": True}


def import_media(proof):
    ui = gui3_steps.start(proof)
    bundle = proof.OUT / proof.PROJECT_NAME
    source = bundle / "extra.mp4"
    r5.fixture(proof, source, video="color=blue:s=320x180:r=24:d=1")
    before = ui.project()
    choose(ui, "Import Media…", paths=[source.name])
    after = u3.save_edit(ui, "Import Media")
    assert after["tracks"] == before["tracks"]
    assert after["media"]["extra"]["path"] == source.name
    assert after["media"]["extra"]["type"] == "video"
    r5.action(ui, "undo")
    assert r5.save(ui) == before
    r5.action(ui, "redo")
    assert r5.save(ui) == after
    r5.capture(ui, "media-import")
    r5.close(ui)
    return {"imported_media": "extra", "timeline_unchanged": True, "undo_and_redo": True}


def settings(proof):
    ui = gui3_steps.start(proof)
    choose(ui, "Settings…")
    ui.wait(lambda: "project_page:Settings" in ui.targets())
    assert "settings_storage" in ui.targets()
    r5.capture(ui, "settings")
    gui3_steps.control(ui, "settings_shortcuts")
    ui.wait(lambda: "shortcut_search" in ui.targets())
    r5.close(ui)
    return {"settings_shortcuts": True, "storage_entry": True}


def dashboard(proof):
    ui = gui3_steps.start(proof)
    choose(ui, "New Project Dashboard")
    ui.wait(lambda: "project_page:Dashboard" in ui.targets())
    r5.capture(ui, "dashboard")
    gui3_steps.control(ui, "dashboard-projects")
    ui.wait(lambda: "project_page:Projects" in ui.targets())
    choose(ui, "Show Dashboard")
    ui.wait(lambda: "project_page:Dashboard" in ui.targets())
    choose(ui, "Projects")
    ui.wait(lambda: "dashboard-new" in ui.targets() and "dashboard-open" in ui.targets())
    r5.capture(ui, "dashboard-projects")
    r5.close(ui)
    return {"dashboard_and_projects": True}


def shortcuts(proof):
    ui = gui3_steps.start(proof)
    choose(ui, "Keyboard Shortcuts…", query="mute")
    ui.wait(lambda: "shortcut:Mute selected" in ui.targets())
    assert {key for key in ui.targets() if key.startswith("shortcut:")} == {"shortcut:Mute selected"}
    r5.capture(ui, "filtered-shortcuts")
    choose(ui, "Keyboard Shortcuts…", query="playback")
    ui.wait(lambda: "shortcut:Play / pause" in ui.targets())
    assert "shortcut:Mute selected" not in ui.targets()
    r5.close(ui)
    return {"filter_by_label_and_group": True}


def close(proof):
    ui = gui3_steps.start(proof)
    pid = ui.ed.proc.pid
    before = ui.project()
    r5.action(ui, "add_title")
    ui.wait(lambda: ui.app()["dirty"])
    choose(ui, "Close Project Window")
    ui.wait(lambda: "close_keep" in ui.targets())
    assert ui.ed.proc.pid == pid and not ui.ed.proc.exited()
    assert ui.project() == before
    r5.capture(ui, "close-with-unsaved-edits")
    r5.action(ui, "keep_editing")
    ui.wait(lambda: "close_keep" not in ui.targets())
    r5.save(ui)
    # The request may close the editor before returning its mailbox receipt.
    with proof.stable_desktop(proof.DRIVE, "close from Window menu", pid):
        state = ui.app()
        inbox = proof.OUT / proof.PROJECT_NAME / ".plastic/command.json"
        assert not inbox.exists()
        pending = inbox.with_suffix(".close")
        pending.write_text(json.dumps({"id": (state["last_command"] or 0) + 1,
                                       "pid": pid, "cmd": "editor_action",
                                       "action": "project_menu", "title": "Close Project Window"}))
        pending.replace(inbox)
        ui.wait(ui.ed.proc.exited)
        assert ui.ed.proc.wait(timeout=5) == 0 and not inbox.exists()
    return {"dirty_close_requires_confirmation": True, "clean_window_closed": True}


def shortcut_lanes(proof):
    ui = gui3_steps.start(proof)
    video = ui.video()
    item = video["items"][0]["id"]
    keys = [{"property": "x", "keyframes": [{"time": r5.TICKS, "value": 12.0}]}]
    ui.seed({"op": "patch", "item": item, "set": {"look": {"keyframes": keys}}},
            {"op": "add_track", "id": "overlay", "name": "Overlay", "kind": "video", "index": 0},
            {"op": "insert", "track": "overlay", "item": {
                "id": "overlay-title", "type": "text", "name": "Overlay",
                "text": "Second track", "start": 0, "end": 5 * r5.TICKS,
                "style": {"font_size": 30}, "look": {
                    "transform": {"x": 0.0, "y": 0.0, "scale": 1.0, "rotation": 0.0},
                    "keyframes": keys,
                },
            }})
    before = ui.project()
    r5.seek(ui, 0)
    collapsed = r5.capture(ui, "two-animated-tracks-collapsed")
    rows = {track["id"]: row for row, track in enumerate(before["tracks"])}
    overlay_control = f"timeline_keyframe_{rows['overlay']}"
    video_control = f"timeline_keyframe_{rows[video['id']]}_0_next"
    controls = {f"{overlay_control}_0_next", video_control}
    assert not controls & ui.targets().keys()
    u3.timeline_action(ui, "shortcut", key="u")
    ui.wait(lambda: controls <= ui.targets().keys())
    assert r5.capture(ui, "two-animated-tracks-expanded").pixels != collapsed.pixels
    gui3_steps.control(ui, f"timeline_keyframe_track_{rows['overlay']}")
    ui.wait(lambda: controls & ui.targets().keys() == {video_control})
    u3.timeline_action(ui, "shortcut", key="u")
    ui.wait(lambda: controls <= ui.targets().keys())
    u3.timeline_action(ui, "shortcut", key="u")
    ui.wait(lambda: not controls & ui.targets().keys())
    assert ui.project() == before and not ui.app()["dirty"]
    r5.close(ui)
    return {"animated_tracks": 2, "binding": "u", "independent_lane_toggle": True}


def layout_slot(proof):
    ui = gui3_steps.start(proof)
    video = ui.video()["id"]
    ui.seed({"op": "add_track", "id": "layout", "name": "Layout", "kind": "layout", "index": 0},
            {"op": "add_track", "id": "alternative", "name": "Alternative", "kind": "video", "index": 1},
            {"op": "insert", "track": "layout", "item": {
                "id": "layout-item", "name": "Side by Side", "start": r5.TICKS, "end": 6 * r5.TICKS,
                "type": "layout_switch", "preset": "split-horizontal",
                "slots": [{"slotIndex": 0, "trackId": video}, {"slotIndex": 1, "trackId": "alternative"}],
            }})
    r5.seek(ui, 2)
    u3.select(ui, "layout-item")
    before = ui.project()
    before_picture = ui.frame("before-slot-choice", 2).pixels
    pick = f"layout-slot:1:{video}"
    ui.wait(lambda: pick in ui.targets())
    gui3_steps.control(ui, pick)
    after = u3.save_edit(ui, "Use existing track")
    assert ui.item("layout-item")["slots"] == [{"slotIndex": 1, "trackId": video}]
    after_picture = ui.frame("after-slot-choice", 2).pixels
    assert after_picture != before_picture
    assert all(t in before["tracks"] for t in after["tracks"] if t["id"] != "layout")
    r5.capture(ui, "layout-slot-binding")
    gui3_steps.control(ui, "layout-slot:1:none")
    cleared = u3.save_edit(ui, "Clear layout slot")
    assert ui.item("layout-item")["slots"] == []
    r5.action(ui, "undo")
    assert r5.save(ui) == after
    assert ui.frame("undo-slot-clear", 2).pixels == after_picture
    r5.action(ui, "undo")
    assert r5.save(ui) == before
    assert ui.frame("undo-slot-choice", 2).pixels == before_picture
    r5.action(ui, "redo")
    assert r5.save(ui) == after and cleared != after
    r5.close(ui)
    return {"existing_track": video, "clear_undoable": True, "binding_changed_picture": True}


def switch_request(ui):
    return request_args(ui, "Project switch request: ")


def switch_windows(proof):
    ui = gui3_steps.start(proof)
    other = proof.OUT / "Other.plastic"
    r5.cli(ui, "new", proof.OUT / "source.mp4", "-o", other)
    before = ui.project()
    with proof.open_via_cli(other, "app", "open", other, "--at", "1") as pid:
        proof.wait_for(lambda: json.loads((other / ".plastic/app.json").read_text())["pid"] == pid)
        expected = ["app", "switch", str(other)]
        choose(ui, "Next Project Window", key="ctrl-tab")
        ui.wait(lambda: switch_request(ui) == expected)
        # Clear the previous observation by running an unrelated visible edit and keeping it unsaved.
        r5.action(ui, "add_title")
        ui.wait(lambda: ui.app()["dirty"] and switch_request(ui) is None)
        choose(ui, "Previous Project Window", key="cmd-shift-[")
        ui.wait(lambda: switch_request(ui) == expected)
        assert ui.project() == before and ui.app()["pid"] != pid
        r5.capture(ui, "switch-window-request")
    r5.action(ui, "undo")
    r5.save(ui)
    r5.close(ui)
    return {"peer_pid": pid, "focus_performed": False}


def reorder_windows(proof):
    ui = gui3_steps.start(proof)
    other = proof.OUT / "Other.plastic"
    current = app_steps.project_path(ui)
    r5.cli(ui, "new", proof.OUT / "source.mp4", "-o", other)
    with proof.open_via_cli(other, "app", "open", other, "--at", "1") as pid:
        state = other / ".plastic/app.json"
        proof.wait_for(lambda: json.loads(state.read_text())["pid"] == pid)
        choose(ui, "Show Dashboard")
        earlier = ui.app()["pid"] < pid
        direction = "up" if earlier else "down"
        reverse = "down" if earlier else "up"
        expected = [other, current] if earlier else [current, other]
        move = f"project-window:{pid}:{direction}"
        ui.wait(lambda: move in ui.targets())
        r5.capture(ui, "window-order-before")
        gui3_steps.control(ui, move)
        order = proof.OUT / "home/Library/Application Support/plastic/editor-windows/menu-order.json"
        ui.wait(lambda: order.is_file() and json.loads(order.read_text()) == [str(path) for path in expected])
        ui.wait(lambda: f"project-window:{pid}:{reverse}" in ui.targets())
        r5.capture(ui, "window-order-after")
        assert json.loads(state.read_text())["pid"] == pid
    r5.close(ui)
    return {"retained_editor_pid": pid, "order": [path.name for path in expected]}


CASES = {
    "w3-menu-new": new_project,
    "w3-menu-open": open_project,
    "w3-menu-save-as": save_as,
    "w3-menu-import": import_media,
    "w3-menu-settings": settings,
    "w3-menu-dashboard": dashboard,
    "w3-menu-shortcuts": shortcuts,
    "w3-menu-close": close,
    "w3-menu-window-switch": switch_windows,
    "w3-menu-window-reorder": reorder_windows,
    "w3-timeline-shortcut-mute": lambda proof: u3.clip_audio(proof, False),
    "w3-timeline-shortcut-lanes": shortcut_lanes,
    "w3-timeline-shortcut-delete-gap": u3.close_gap,
    "w3-timeline-shortcut-transition": lambda proof: u3.transition_at_playhead(proof, paired=True),
    "w3-timeline-layout-track-picker": layout_slot,
}
