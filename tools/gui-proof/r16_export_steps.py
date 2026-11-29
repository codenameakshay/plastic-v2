"""Round-16 compact-window export-dialog regression proof."""


def _focus_sides(ui, target, name, widths):
    center = ui.targets()[target]
    frame = ui.capture(name)
    best = {"top": 0, "bottom": 0, "left": 0, "right": 0}
    cx, cy = center
    def blue(x, y):
        if not (0 <= x < frame.width / frame.sx and 0 <= y < frame.height / frame.sy):
            return False
        r, g, b = frame.rgb(x, y)
        return b > 190 and g > 130 and b > r + 60 and g > r + 20

    for half_w in range(widths[0] // 2, widths[-1] // 2 + 1):
        samples = {"top": 0, "bottom": 0, "left": 0, "right": 0}
        for y in (13.5, 14.5):
            for x in range(-half_w + 8, half_w - 7, 2):
                samples["top"] += blue(cx + x, cy + y)
                samples["bottom"] += blue(cx + x, cy - y)
        for y in range(-6, 7, 2):
            samples["right"] += blue(cx + half_w + .5, cy + y)
            samples["left"] += blue(cx - half_w - .5, cy + y)
        if min(samples.values()) > min(best.values()):
            best = samples
    return best


def _assert_fully_visible(samples, target):
    assert all(count >= 3 for count in samples.values()), (
        f"Tab focus on {target} was clipped or absent", samples)


def _tab_until_focused(ui, target, name, widths, attempts=32):
    for index in range(attempts):
        ui.key("tab")
        if target not in ui.targets():
            continue
        samples = _focus_sides(ui, target, f"{name}-{index}", widths)
        if min(samples.values()) >= 3:
            return samples
    raise AssertionError(f"Tab did not visibly focus {target}")


def _tab_next_focused(ui, target, name, widths, *mods):
    ui.key("tab", *mods)
    try:
        ui.wait(lambda: target in ui.targets(), seconds=3)
    except AssertionError as error:
        raise AssertionError(f"Tab did not bring {target} into view") from error
    samples = _focus_sides(ui, target, name, widths)
    _assert_fully_visible(samples, target)
    return samples


def compact_export_controls_are_focusable_and_reachable(ui):
    """Traverse Advanced and all footer actions at 840×560."""
    original_size = ui.geometry()["viewport"]
    ui.ed.drive("resize", 840, 560)
    ui.wait(lambda: ui.geometry()["viewport"] == [840, 560])
    try:
        ui.click("title_export")
        ui.scroll_to("export_advanced", (420, 280), delta=30)
        ui.click("export_advanced")
        ui.wait(lambda: "export_codec" not in ui.targets())
        advanced_samples = _focus_sides(ui, "export_advanced", "r16-export-advanced", (65, 105))
        _assert_fully_visible(advanced_samples, "export_advanced")
        ui.key("return")
        codec_samples = _tab_until_focused(ui, "export_codec", "r16-export-codec",
                                           (85, 135), attempts=5)
        quality_samples = _tab_next_focused(ui, "export_quality", "r16-export-quality",
                                            (80, 130))
        _tab_next_focused(ui, "export_codec", "r16-export-codec-back", (85, 135), "shift")
        _tab_next_focused(ui, "export_quality", "r16-export-quality-forward", (80, 130))
        assert ui.app()["exporting"] is None, "Tab navigation started an export"

        cancel_samples = _tab_until_focused(ui, "export_dismiss", "r16-export-cancel",
                                            (50, 85), attempts=12)
        verify_samples = _tab_next_focused(ui, "export_verify", "r16-export-verify",
                                            (60, 99))
        export_samples = _tab_next_focused(ui, "export_go", "r16-export-go",
                                            (50, 91))
        _tab_next_focused(ui, "export_verify", "r16-export-verify-back", (60, 99), "shift")
        _tab_next_focused(ui, "export_dismiss", "r16-export-cancel-back", (50, 85), "shift")
        ui.key("return")
        ui.wait(lambda: "export_go" not in ui.targets())
        assert ui.app()["exporting"] is None
        return {"viewport": [840, 560], "advanced_focus_samples": advanced_samples,
                "codec_focus_samples": codec_samples, "quality_focus_samples": quality_samples,
                "cancel_focus_samples": cancel_samples, "verify_focus_samples": verify_samples,
                "export_focus_samples": export_samples,
                "tab_started_export": False}
    finally:
        ui.ed.drive("resize", *original_size)
        ui.wait(lambda: ui.geometry()["viewport"] == original_size)
