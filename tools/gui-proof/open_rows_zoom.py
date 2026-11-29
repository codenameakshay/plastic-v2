"""Real-window, background-socket proof for application interface zoom."""
import math

import gui3_steps


STEP = "open-rows-zoom"
TARGETS = ("title_export", "toggle_library", "toggle_inspector", "toggle_timeline", "timeline_play", "rail_0")


def exercise(proof):
    ui = gui3_steps.start(proof, tone=True)

    def state(ticks=None):
        value = ui.app()["geometry"]["editor_zoom"]
        if ticks is not None:
            assert value["ticks"] == ticks, value
        expected = 1.2 ** (value["ticks"] / 2)
        assert math.isclose(value["scale"], expected, rel_tol=1e-5), value
        assert math.isclose(value["rem_size_px"], 16.0 * expected, rel_tol=1e-5), value
        return value

    def menu(title):
        with proof.stable_desktop(proof.DRIVE, f"View {title}", ui.ed.proc.pid):
            ui.ed.input.event("native_menu", menu="View", title=title)
            ui.ed.settle(quiet=0.15)

    def check_visible(value, baseline, baseline_scale):
        geometry = ui.geometry()
        width, height = geometry["viewport"]
        picture = geometry["picture"]
        assert picture and picture[2] > 0 and picture[3] > 0, (value, picture)
        x, y, picture_width, picture_height = picture
        assert x >= 0 and y >= 0 and x + picture_width <= width and y + picture_height <= height, (
            "picture escaped viewport", picture, geometry["viewport"]
        )
        centers = geometry["targets"]
        sizes = value["measurements"]
        expected_ratio = value["scale"] / baseline_scale
        for name in TARGETS:
            assert name in centers and name in sizes and name in baseline, (name, centers, sizes)
            x, y = centers[name]
            w, h = sizes[name]
            assert 0 <= x - w / 2 and x + w / 2 <= width, (name, x, w, width)
            assert 0 <= y - h / 2 and y + h / 2 <= height, (name, y, h, height)
            dimensions = (1,) if name in ("title_export", "toggle_timeline") else (0, 1)
            for dimension in dimensions:
                actual, initial = sizes[name][dimension], baseline[name][dimension]
                assert math.isclose(actual, initial * expected_ratio, rel_tol=0.05, abs_tol=2), (
                    name, actual, initial, expected_ratio
                )

    def check_compact(value, baseline, baseline_scale):
        size = ui.geometry()["viewport"]
        ui.ed.drive("resize", 840, 560)
        ui.wait(lambda: ui.geometry()["viewport"] == [840, 560])
        ui.ed.settle()
        check_visible(state(value["ticks"]), baseline, baseline_scale)
        ui.ed.drive("resize", *size)
        ui.wait(lambda: ui.geometry()["viewport"] == size)
        ui.ed.settle()

    try:
        ui.ed.settle()
        initial = state()
        baseline = initial["measurements"]
        assert all(name in baseline for name in TARGETS), (initial, TARGETS)
        baseline_scale = initial["scale"]

        # Exercise the keyboard accelerators as well as the native View menu.
        ui.ed.key("=", "cmd")
        ui.ed.settle()
        plus = ui.wait(lambda: s if (s := state())["ticks"] == min(initial["ticks"] + 1, 6) else None)
        check_visible(plus, baseline, baseline_scale)
        ui.ed.key("-", "cmd")
        ui.ed.settle()
        minus = ui.wait(lambda: s if (s := state())["ticks"] == initial["ticks"] else None)
        check_visible(minus, baseline, baseline_scale)

        for tick in range(initial["ticks"] + 1, 7):
            menu("Zoom In")
            value = ui.wait(lambda: s if (s := state())["ticks"] == tick else None)
            check_visible(value, baseline, baseline_scale)
        menu("Zoom In")
        maximum = state(6)
        maximum_path = proof.OUT / "open-rows-zoom-maximum.png"
        ui.ed.capture(maximum_path)
        check_compact(maximum, baseline, baseline_scale)

        for tick in range(5, -7, -1):
            menu("Zoom Out")
            value = ui.wait(lambda: s if (s := state())["ticks"] == tick else None)
            check_visible(value, baseline, baseline_scale)
        minimum = state(-6)
        menu("Zoom Out")
        ui.wait(lambda: s if (s := state())["ticks"] == -6 else None)
        minimum_path = proof.OUT / "open-rows-zoom-minimum.png"
        ui.ed.capture(minimum_path)
        check_compact(minimum, baseline, baseline_scale)

        ui.ed.key("0", "cmd")
        ui.ed.settle()
        actual = ui.wait(lambda: s if (s := state())["ticks"] == 0 else None)
        check_visible(actual, baseline, baseline_scale)

        # Persist a non-default level, restart the same isolated HOME, then
        # confirm the user preference survives without touching project data.
        menu("Zoom In")
        menu("Zoom In")
        ui.wait(lambda: s if (s := state())["ticks"] == 2 else None)
        ui.ed.quit()
        ui.ed = proof.Editor()
        restored = ui.wait(lambda: s if (s := state())["ticks"] == 2 else None)
        menu("Actual Size")
        ui.wait(lambda: s if (s := state())["ticks"] == 0 else None)
        return {
            "step": STEP,
            "minimum": minimum,
            "maximum": maximum,
            "actual_size": actual,
            "restored_after_restart": restored,
            "compact_viewport": [840, 560],
            "maximum_capture": str(maximum_path),
            "minimum_capture": str(minimum_path),
        }
    finally:
        ui.ed.quit()
