"""Prove native Edit menu actions against an inline title in an isolated project."""

import gui3_steps
import r5_gui_steps as r5


STEP = "open-rows-text-commands"


def native(ui, title):
    with ui.proof.stable_desktop(ui.proof.DRIVE, f"Edit > {title}", ui.ed.proc.pid):
        ui.ed.input.event("native_menu", menu="Edit", title=title)
        ui.ed.settle()


def exercise(proof):
    ui = gui3_steps.start(proof)
    ui.key("t")
    ui.ed.save()
    title_id = ui.app()["selection"]
    ui.seek(5)
    r5.ready(ui)
    ui.ed.settle()
    frame = ui.wait(lambda: ui.app()["item_frame"])
    assert ui.app()["selection"] == title_id
    ui.ed.drive("dblclick", frame["x"], frame["y"])
    ui.wait(lambda: ui.app().get("inline") is not None)
    original = ui.app()["inline"]
    assert original

    # Copy the original selection, replace it via the input socket, then paste
    # the original back. A no-op Select All or Copy cannot satisfy this check.
    native(ui, "Select All")
    native(ui, "Copy")
    ui.ed.drive("text", "Paste probe")
    ui.wait(lambda: ui.app().get("inline") == "Paste probe")
    native(ui, "Select All")
    native(ui, "Paste")
    ui.wait(lambda: ui.app().get("inline") == original)

    # Cut and paste a second, distinct string, then prove field-level undo/redo.
    native(ui, "Select All")
    ui.ed.drive("text", "Cut probe")
    ui.wait(lambda: ui.app().get("inline") == "Cut probe")
    native(ui, "Select All")
    native(ui, "Cut")
    ui.wait(lambda: ui.app().get("inline") == "")
    native(ui, "Paste")
    ui.wait(lambda: ui.app().get("inline") == "Cut probe")
    native(ui, "Undo")
    ui.wait(lambda: ui.app().get("inline") == "")
    native(ui, "Redo")
    ui.wait(lambda: ui.app().get("inline") == "Cut probe")

    ui.ed.drive("key", "return")
    ui.ed.save()
    saved = ui.item(title_id)
    assert saved["text"] == "Cut probe", saved
    r5.capture(ui, "open-rows-native-text-commands")
    ui.ed.quit()
    return {
        "commands": ["Undo", "Redo", "Cut", "Copy", "Paste", "Select All"],
        "copy_and_select_all_observable": True,
        "text_undo_redo_separate_from_timeline": True,
        "saved_text": saved["text"],
    }
