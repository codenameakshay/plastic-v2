"""Round-16 Curves inspector proof at desktop and compact window sizes."""

import app_steps


STEP = "r16-curves-editing"
VIEWPORTS = ((1280, 901), (840, 560))
GRAPH_HEIGHT = 132
GRAPH_WIDTH = 231


def _curve(ui, item):
    look = ui.item(item).get("look") or {}
    return look.get("color", {}).get("curves", {}).get("master", [])


def _render(ui, label):
    return ui.frame(label, 2).pixels


def _live_samples(ui, label, *, pid=None):
    app_steps.displayed(ui, ui.app()["frame"], pid=pid)
    shot = ui.capture(label, pid=pid)
    x, y, width, height = ui.geometry()["picture"]
    return [shot.rgb(x + width * i / 20, y + height * j / 20)
            for i in range(3, 18) for j in range(3, 18)]


def _pixel_delta(before, after):
    assert len(before) == len(after)
    return sum(any(abs(before[i + j] - after[i + j]) > 2 for j in range(3))
               for i in range(0, len(before), 3))


def _visible_plot(ui, size, label):
    geometry = ui.geometry()
    width, height = geometry["viewport"]
    assert (width, height) == size, (label, geometry)
    x, y = ui.targets()["colour_curve_plot"]
    assert abs(x - (width - 127.5)) < 2, f"{label}: plot collapsed toward the inspector edge at x={x}"
    timeline_top = ui.targets()["timeline_resize"][1]
    assert y - GRAPH_HEIGHT / 2 > timeline_top and y + GRAPH_HEIGHT / 2 < height, (
        label, (x, y), size, timeline_top)
    ui.ed.drive("move", 8, 8)
    image = ui.capture(label)
    surface = [image.rgb(x + dx, y + dy) for dx in (-90, 90) for dy in (-62, 62)]
    assert all(max(pixel) <= 28 for pixel in surface), (label, surface)
    return {"viewport": [width, height], "plot_center": [round(x, 1), round(y, 1)],
            "plot_corner_rgb": surface}


def _activate_curves(ui):
    # The compact drawer has its own open state; resizing from the wide dock closes it.
    if "colour_panel" not in ui.targets():
        ui.click("toggle_inspector")
        ui.wait(lambda: "colour_panel" in ui.targets())
    if "active_colour_panel" not in ui.targets():
        ui.click("colour_panel")
        ui.wait(lambda: "active_colour_panel" in ui.targets())
    if "colour_tools_curves" not in ui.targets():
        width, height = ui.geometry()["viewport"]
        bottom = ui.geometry()["timeline"]["height"]
        ui.ed.drive("scroll", width - 120, (height + bottom) / 2, -900)
        ui.ed.settle()
    ui.inspector_scroll("colour_tools_curves")
    ui.click("colour_tools_curves")


def _align_plot(ui):
    ui.inspector_scroll("colour_curve_plot")
    for _ in range(24):
        targets = ui.targets()
        viewport = ui.geometry()["viewport"]
        bottom = ui.geometry()["timeline"]["height"]
        x, y = targets["colour_curve_plot"]
        if y - GRAPH_HEIGHT / 2 > targets["timeline_resize"][1] + 8 and "colour_tools_curves" in targets:
            return
        delta = -16 if "colour_tools_curves" not in targets else 16
        renders = ui.app()["renders"]
        ui.ed.drive("scroll", x, (viewport[1] + bottom) / 2, delta)
        ui.wait(lambda: ui.app()["renders"] > renders)
    raise AssertionError("could not align the full Curves graph and tool inside the inspector")


def _save(ui):
    ui.ed.save()
    ui.wait(lambda: not ui.app()["dirty"] and ui.app()["status"] == "saved")
    return ui.project()


def _near(actual, expected, tolerance=0.018):
    assert len(actual) == len(expected) and all(
        abs(a - b) < tolerance for a, b in zip(actual, expected)), (actual, expected)


def _mouse_edit(ui, item, label, first):
    x, y = ui.targets()["colour_curve_plot"]
    if first:
        expected = (0.5, 0.5 - 30 / GRAPH_HEIGHT)
        ui.ed.drive("drag", x, y, x, y - 30)
    else:
        a, b = _curve(ui, item)[0]
        expected = (a + 7 / GRAPH_WIDTH, b + 16 / GRAPH_HEIGHT)
        px, py = ui.targets()["colour_curve_point_0"]
        ui.ed.drive("drag", px, py, px + 7, py + 16)
    ui.wait(lambda: ui.app()["dirty"])
    after = _save(ui)
    points = _curve(ui, item)
    assert len(points) == 1, (label, points)
    _near(points[0], expected)
    return after


def _mouse_remove(ui, item):
    keep = _curve(ui, item)
    assert len(keep) == 1
    x, y = ui.targets()["colour_curve_plot"]
    ui.ed.drive("click", x - GRAPH_WIDTH / 4, y)
    _save(ui)
    points = _curve(ui, item)
    assert len(points) == 2 and points[1:] == keep, points
    _near(points[0], (0.25, 0.5))
    ui.ed.drive("dblclick", *ui.targets()["colour_curve_point_0"])
    _save(ui)
    assert _curve(ui, item) == keep, (keep, _curve(ui, item))


def _keyboard_add_move_remove(ui, item, label, add_key):
    # Clicking the Curves tool places focus immediately before its point handles
    # in tab order. Tab must land on the named first handle, where arrows edit it.
    ui.click("colour_tools_curves")
    ui.key("tab")
    before = _curve(ui, item)
    assert before and "colour_curve_point_0" in ui.targets(), (label, before)
    ui.key("right")
    ui.wait(lambda: ui.app()["dirty"])
    moved = _save(ui)
    after_move = _curve(ui, item)
    assert len(after_move) == 1, (label, moved)
    _near(after_move[0], (before[0][0] + .01, before[0][1]), tolerance=.00001)

    # The next Tab reaches Add point.
    ui.inspector_scroll("colour_curve_add_point", delta=16)
    ui.key("tab")
    ui.key(add_key)
    ui.wait(lambda: ui.app()["dirty"])
    assert not ui.app()["playing"] and ui.app()["frame"] == 48
    added_project = _save(ui)
    added = _curve(ui, item)
    assert len(added) == len(after_move) + 1 and "colour_curve_point_1" in ui.targets(), (
        label, after_move, added, added_project)

    # Reverse tab order reaches the highest-x point, then the newly inserted
    # lowest-x point. Move that named handle with keys and remove it with Delete.
    ui.key("tab", "shift")
    ui.key("tab", "shift")
    added_point = _curve(ui, item)[0]
    ui.key("left")
    ui.key("up")
    ui.wait(lambda: ui.app()["dirty"])
    moved_project = _save(ui)
    nudged = _curve(ui, item)
    assert nudged[0][0] < added_point[0] and nudged[0][1] > added_point[1], (
        label, added_point, nudged, moved_project)
    ui.key("backspace")
    assert ui.app()["selection"] == item, "Backspace deleted the clip instead of the point"
    ui.wait(lambda: ui.app()["dirty"])
    removed_project = _save(ui)
    remaining = _curve(ui, item)
    assert remaining == after_move, (label, after_move, remaining, removed_project)
    return {"tab_moved": after_move[0], "keyboard_added": added[0],
            "keyboard_moved": nudged[0], "keyboard_removed": len(added) - len(remaining)}


def curves(ui):
    """Prove mouse and keyboard curve editing, history, pixels, and reopen."""
    item = ui.video()["items"][0]["id"]
    if ui.app()["selection"] != item:
        ui.select_video(2)
    ui.proof.command("seek", at=2)
    # Lower the test pattern's exposure so the master curve affects its bright regions.
    ui.seed({"op": "patch", "item": item, "set": {
        "look": {"color": {"sliders": {"exposure": -1.0}}}
    }})
    ui.wait(lambda: not ui.app()["dirty"])
    ui.key("g")
    ui.wait(lambda: "colour_panel" in ui.targets())
    ui.click("colour_panel")
    ui.wait(lambda: "colour_tools_curves" in ui.targets())

    viewport_results = []
    for index, size in enumerate(VIEWPORTS):
        ui.ed.drive("resize", *size)
        ui.wait(lambda: ui.geometry()["viewport"] == list(size))
        _activate_curves(ui)
        _align_plot(ui)
        point = _curve(ui, item)
        assert len(point) == index, (size, point)
        graph = _visible_plot(ui, size, f"r16-curves-{size[0]}x{size[1]}-graph")
        before_project = ui.project()
        assert index == 0 or _curve(ui, item), "compact pass needs the saved desktop curve"
        before_pixels = _render(ui, f"r16-curves-{size[0]}x{size[1]}-before")
        before_live = _live_samples(ui, f"r16-curves-{size[0]}-live-before")
        after_mouse = _mouse_edit(ui, item, f"r16-curves-{size[0]}x{size[1]}", first=index == 0)
        after_pixels = _render(ui, f"r16-curves-{size[0]}x{size[1]}-mouse")
        after_live = _live_samples(ui, f"r16-curves-{size[0]}-live-mouse")
        delta = _pixel_delta(before_pixels, after_pixels)
        live_delta = sum(max(abs(a - b) for a, b in zip(first, second)) > 8
                         for first, second in zip(before_live, after_live))
        assert delta > 100 and live_delta >= 10, (size, delta, live_delta)

        def observe(operation):
            actual = _render(ui, f"r16-curves-{size[0]}x{size[1]}-{operation}")
            expected = before_pixels if operation == "undo" else after_pixels
            assert actual == expected, (size, operation, _pixel_delta(expected, actual))
            live = _live_samples(ui, f"r16-curves-{size[0]}-live-{operation}")
            expected_live = before_live if operation == "undo" else after_live
            assert live == expected_live, (size, operation)

        ui.check_history(before_project, after_mouse, observe=observe)
        _align_plot(ui)
        _mouse_remove(ui, item)
        keyboard = _keyboard_add_move_remove(ui, item, f"r16-curves-{size[0]}x{size[1]}",
                                             add_key=("space", "enter")[index])
        persisted = _curve(ui, item)
        assert persisted and _pixel_delta(before_pixels, _render(ui, f"r16-curves-{size[0]}x{size[1]}-keyboard")) > 100
        viewport_results.append({**graph, "mouse_pixel_delta": delta, "live_samples_changed": live_delta,
                                 "mouse_removed": True, "keyboard": keyboard})

    final_project = ui.project()
    final_pixels = _render(ui, "r16-curves-final-before-reopen")
    final_live = _live_samples(ui, "r16-curves-live-before-reopen")
    old_pid = ui.ed.proc.pid
    # Reopen through the normal project-open CLI, which owns the new editor process.
    ui.ed.quit()
    with ui.proof.reopen_with_cli(at=2) as pid:
        assert pid != old_pid
        frame = round(2 * ui.project()["canvas"]["fps"])
        state = app_steps.displayed(ui, frame, pid=pid, seconds=30)
        assert not state["dirty"] and ui.project() == final_project, state
        reopened_pixels = _render(ui, "r16-curves-after-reopen")
        assert reopened_pixels == final_pixels, _pixel_delta(final_pixels, reopened_pixels)
        reopened = _live_samples(ui, "r16-curves-live-after-reopen", pid=pid)
        matching = sum(max(abs(a - b) for a, b in zip(first, second)) <= 8
                       for first, second in zip(final_live, reopened))
        assert matching >= len(final_live) * .85, (matching, len(final_live))
    return {"viewports": viewport_results, "reopened": True, "history_pixels": True,
            "reopened_live_samples_matched": [matching, len(final_live)]}
