"""Pro viewer proof: guides, zoom and pan, and the scopes dock."""

import gui3_steps


def exercise(proof):
    ui = gui3_steps.start(proof)

    def viewer():
        return ui.app()["pro"]["viewer"]

    def picture():
        return ui.geometry()["picture"]

    def guide_pixel(name):
        x, y, w, h = picture()
        return ui.capture(name).rgb(x + w / 3, y + h / 2)

    ui.wait(lambda: ui.app()["shown_frame"] == ui.app()["frame"])
    assert not viewer()["guides"]
    plain = guide_pixel("pro-viewer-plain")
    ui.key("'")
    ui.wait(lambda: viewer()["guides"])
    guided = guide_pixel("pro-viewer-guides")
    assert guided != plain, (plain, guided)
    ui.key("'")
    ui.wait(lambda: not viewer()["guides"])

    ui.click("viewer_zoom")
    ui.click("viewer_zoom_200")
    ui.wait(lambda: viewer()["zoom"] == 2.0)
    before = picture()
    assert before[2] > 2 * 320, before
    # Geometry and input both measure y up from the window's bottom edge.
    ui.ed.drive("scroll", before[0] + before[2] / 2, before[1] + before[3] / 2, 120)
    ui.wait(lambda: viewer()["pan"] != [0, 0] and viewer()["pan"] != [0.0, 0.0])
    after = picture()
    assert (after[0], after[1]) != (before[0], before[1]), (before, after)
    ui.click("viewer_zoom")
    ui.click("viewer_zoom_fit")
    ui.wait(lambda: viewer()["zoom"] is None and viewer()["pan"] == [0, 0])

    assert "viewer_scope_dock" not in ui.targets()
    ui.key("s", "alt")
    ui.wait(lambda: viewer()["scopes"])
    ui.wait(lambda: "viewer_scope_dock" in ui.targets() or None)
    ui.key("s", "alt")
    ui.wait(lambda: not viewer()["scopes"])
