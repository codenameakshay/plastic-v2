"""Pro workspace proof: Edit, Colour, Audio and Deliver presets from the title bar and keys."""

import gui3_steps


LIBRARY = "resize_panel_Library"


def exercise(proof):
    ui = gui3_steps.start(proof)
    editor = ui.ed
    try:
        def pro():
            return ui.app()["pro"]

        def settled(workspace):
            return ui.wait(lambda: pro()["workspace"] == workspace or None)

        assert pro()["workspace"] == "Edit" and not pro()["viewer"]["scopes"]
        assert LIBRARY in ui.targets()

        ui.click("workspace_colour")
        settled("Colour")
        ui.wait(lambda: LIBRARY not in ui.targets() or None)
        assert pro()["viewer"]["scopes"], "Colour opens the scopes"
        assert ui.app()["selection"], "Colour selects the clip under the playhead"

        editor.key("3", "alt")
        settled("Audio")
        ui.wait(lambda: LIBRARY in ui.targets() or None)
        assert not pro()["viewer"]["scopes"]

        editor.key("4", "alt")
        settled("Deliver")
        ui.wait(lambda: "export_dismiss" in ui.targets() or None)
        ui.click("export_dismiss")

        editor.key("1", "alt")
        settled("Edit")
        ui.wait(lambda: LIBRARY in ui.targets() and not pro()["viewer"]["scopes"] or None)
        return {"workspaces": ["Edit", "Colour", "Audio", "Deliver", "Edit"]}
    finally:
        editor.quit()
