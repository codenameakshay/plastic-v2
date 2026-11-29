"""Round-18 panel resizing, persistence, keyboard and compact-action proof."""

import json
from pathlib import Path

import gui3_steps
from ui_steps import UI, blue_focus


STEP = "r18-resizable-panels"


def _target(ui, name):
    return ui.wait(lambda: ui.targets()[name] if name in ui.targets() else None)


def _x(ui, name):
    return _target(ui, name)[0]


def _focus_visible(ui, name):
    center = _target(ui, name)
    shot = ui.capture(f"r18-{name}-focused")
    cx, cy = center
    points = ((cx + dx, cy + dy) for dx in (-6, -5, 5, 6) for dy in range(-36, 37, 6))
    return sum(blue_focus(shot.rgb(x, y)) for x, y in points)


def _drag(ui, name, delta):
    x, y = _target(ui, name)
    ui.ed.drive("drag", x, y, x + delta, y)
    ui.wait(lambda: abs(_x(ui, name) - (x + delta)) < 1)
    ui.ed.settle()
    return _x(ui, name)


def resizable_panels(ui: UI):
    """Exercise all dock resizing and prove the saved widths survive a relaunch."""
    proof, editor = ui.proof, ui.ed
    initial_size = ui.geometry()["viewport"]

    library = "resize_panel_Library"
    library_x = _x(ui, library)
    wider_library = _drag(ui, library, 40)
    playhead = ui.app()["playhead"]
    editor.drive("click", wider_library, _target(ui, library)[1])
    visible_focus = _focus_visible(ui, library)
    assert visible_focus > 0, f"keyboard focus ring not visible on {library}"
    editor.key("right")
    keyboard_library = ui.wait(lambda: x if (x := _x(ui, library)) >= wider_library + 14 else None)
    assert ui.app()["playhead"] == playhead, "panel keyboard resizing moved the playhead"

    inspector = "resize_panel_Inspector"
    inspector_x = _x(ui, inspector)
    narrower_inspector = _drag(ui, inspector, 40)

    editor.click_target("toggle_chat")
    chat = "resize_panel_Chat"
    chat_x = _x(ui, chat)
    wider_chat = _drag(ui, chat, -32)

    settings_dir = Path.home() / "Library/Application Support/plastic/panel-widths"
    saved_library = json.loads((settings_dir / "library.json").read_text())["width"]
    saved_inspector = json.loads((settings_dir / "inspector.json").read_text())["width"]
    saved_chat = json.loads((settings_dir / "chat.json").read_text())["width"]
    assert saved_library > 224 and saved_inspector < 256 and saved_chat > 256, (
        saved_library, saved_inspector, saved_chat)

    editor.quit()
    reopened = proof.Editor()
    ui.__init__(proof, reopened)
    reloaded_library = _x(ui, library)
    assert abs(reloaded_library - keyboard_library) < 1, (
        "Library width did not survive a new editor session", reloaded_library, keyboard_library)
    reloaded_inspector = _x(ui, inspector)
    assert abs(reloaded_inspector - narrower_inspector) < 1, (
        "Inspector width did not survive a new editor session", reloaded_inspector, narrower_inspector)
    reopened.click_target("toggle_chat")
    reloaded_chat = _x(ui, chat)
    assert abs(reloaded_chat - wider_chat) < 1, (
        "Chat width did not survive a new editor session", reloaded_chat, wider_chat)
    reopened.click_target("toggle_chat")
    ui.select_video()

    reopened.drive("resize", 840, 560)
    ui.wait(lambda: ui.geometry()["viewport"] == [840, 560])
    reopened.click_target("toggle_library")
    library_actions = ui.wait(lambda: ui.targets() if "add-media" in ui.targets() else None)
    assert 0 <= library_actions["add-media"][0] < 840 and 0 <= library_actions["add-media"][1] < 560
    compact_library_x = _x(ui, library)
    compact_library_after = _drag(ui, library, -24)
    ui.capture("r18-library-compact")

    reopened.click_target("toggle_chat")
    chat_actions = ui.wait(lambda: ui.targets() if "chat_send" in ui.targets() else None)
    assert 0 <= chat_actions["chat_send"][0] < 840 and 0 <= chat_actions["chat_send"][1] < 560
    assert "resize_panel_Chat" in chat_actions and "drawer_close" in chat_actions
    ui.capture("r18-chat-compact")

    reopened.click_target("toggle_inspector")
    inspector_actions = ui.wait(lambda: ui.targets() if "resize_panel_Inspector" in ui.targets() else None)
    assert {"drawer_close", "caption_transcript"} <= inspector_actions.keys(), inspector_actions
    ui.capture("r18-inspector-compact")

    reopened.drive("resize", *initial_size)
    ui.wait(lambda: ui.geometry()["viewport"] == initial_size)
    return {
        "library_drag_delta_px": wider_library - library_x,
        "library_keyboard_delta_px": keyboard_library - wider_library,
        "inspector_drag_delta_px": narrower_inspector - inspector_x,
        "chat_drag_delta_px": wider_chat - chat_x,
        "keyboard_focus_ring_samples": visible_focus,
        "playhead_unchanged": True,
        "persisted_widths": {"library": saved_library, "inspector": saved_inspector, "chat": saved_chat},
        "compact_viewport": [840, 560],
        "compact_library_drag_delta_px": compact_library_after - compact_library_x,
        "compact_library_import_visible": "add-media" in library_actions,
        "compact_chat_send_visible": "chat_send" in chat_actions,
        "compact_inspector_primary_action_visible": "caption_transcript" in inspector_actions,
    }


def exercise(proof):
    return resizable_panels(gui3_steps.start(proof))
