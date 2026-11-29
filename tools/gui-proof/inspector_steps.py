"""Render and export checks for partially covered editor controls."""

import json
import math
import subprocess
from functools import partial


def expect_frame(ui, name, at, expected):
    assert ui.frame(name, at).pixels == expected.pixels, f"{name} did not match the reference frame"


def shader_fade(select_shader, changed_pixels, field, at, ui):
    dry = ui.frame("unprocessed-edge", at)
    ident = select_shader(ui)
    before = ui.project()
    full = ui.frame("unfaded-edge", at)
    opposite_at = 10 - at
    opposite = ui.frame("opposite-edge", opposite_at)
    assert changed_pixels(dry, full) > 1000, "the shader did not paint before the fade"
    target = "shader_param_1_value" if field == "fade_in" else "shader_param_2_value"
    ui.inspector_scroll(target)
    ui.click(target)
    ui.ed.dialog_text("3")
    ui.ed.save()
    faded = ui.project()
    painted = ui.frame("faded-edge", at)
    for x, y in ((44, 44), (276, 44), (44, 136), (276, 136)):
        sample = painted.rgb(x, y)
        expected = [0.75 * a + 0.25 * b for a, b in zip(dry.rgb(x, y), full.rgb(x, y))]
        assert max(abs(a - b) for a, b in zip(sample, expected)) < 25, (
            "faded edge strength", field, sample, expected)
    assert changed_pixels(full, painted) > 1000, "the fade did not attenuate the effect"
    assert ui.item(ident)[field] == 3, "incorrect saved fade duration"
    expect_frame(ui, "opposite-edge-unchanged", opposite_at, opposite)
    ui.check_history(before, faded, observe=lambda phase:
                     expect_frame(ui, "fade-" + phase, at, full if phase == "undo" else painted))
    return {"field": field, "duration_seconds": 3, "sample_at": at}


def single_clip_visibility(select_caption, changed_pixels, ui):
    at = 2.5
    dry = ui.frame("video-alone", at)
    ident = select_caption(ui)["id"]
    original = ui.project()
    visible = ui.frame("caption-visible", at)
    assert changed_pixels(dry, visible) > 8, "the caption was not visible before hiding"

    def toggle():
        ui.inspector_scroll("clip_visibility")
        ui.ed.edit_target("clip_visibility")
        ui.ed.save()
        assert ui.app()["selections"] == [ident]

    toggle()
    hidden = ui.project()
    expect_frame(ui, "caption-hidden", at, dry)
    ui.check_history(original, hidden, observe=lambda phase: expect_frame(
        ui, "hide-" + phase, at, visible if phase == "undo" else dry))
    toggle()
    assert ui.project() == original, "showing one clip did not restore the original project"
    expect_frame(ui, "caption-shown", at, visible)
    ui.check_history(hidden, original, observe=lambda phase: expect_frame(
        ui, "show-" + phase, at, dry if phase == "undo" else visible))
    return {"toggled": ident, "underlying_video_unchanged": True}


def timeline_clip_visibility(select_caption, changed_pixels, ui):
    at = 2.5
    dry = ui.frame("without-caption", at)
    ident = select_caption(ui)["id"]
    row = next(n for n, track in enumerate(ui.project()["tracks"])
               if any(item["id"] == ident for item in track["items"]))
    video = ui.video()["items"][0]["id"]
    ui.ed.select_clip(at, ui.proof.video_row(), video, extend=True)
    selected = ui.app()["selections"]
    assert set(selected) == {ident, video}
    before = ui.project()
    visible = ui.frame("with-caption", at)
    assert changed_pixels(dry, visible) > 8

    def open_menu(action):
        ui.ed.drive("right-click", ui.ed.x(at), ui.ed.row_y(row))
        ui.wait(lambda: f"clip_menu_{action}" in ui.targets(), seconds=5)

    open_menu("hide")
    ui.key("escape")
    assert "clip_menu_hide" not in ui.targets() and not ui.app()["dirty"]
    open_menu("hide")
    ui.ed.edit_target("clip_menu_hide")
    ui.ed.save()
    hidden = ui.project()
    assert ui.item(ident)["hidden"] and not ui.item(video).get("hidden", False)
    assert ui.app()["selections"] == selected
    expect_frame(ui, "hide-caption-only", at, dry)
    ui.check_history(before, hidden, observe=lambda phase:
                     expect_frame(ui, "menu-hide-" + phase, at, visible if phase == "undo" else dry))
    open_menu("show")
    ui.ed.edit_target("clip_menu_show")
    ui.ed.save()
    assert ui.project() == before and ui.app()["selections"] == selected
    expect_frame(ui, "show-caption", at, visible)
    ui.check_history(hidden, before, observe=lambda phase:
                     expect_frame(ui, "menu-show-" + phase, at, dry if phase == "undo" else visible))
    return {"caption": ident, "unchanged_video": video, "changed_pixels": changed_pixels(dry, visible)}


def caption_transform_copy(caption_fixture, changed_pixels, ticks, ui):
    at = 6.5
    dry = ui.frame("no-caption-at-copy-destination", at)
    caption = caption_fixture(ui)
    width, height = (ui.project()["canvas"][key] for key in ("width", "height"))
    style = dict(caption["style"], position="center",
                 transform={"x": width / 4, "y": 0, "scale": 1, "rotation": 0},
                 overrides={"font_size": height / 8})
    second_style = dict(style, transform=dict(style["transform"], x=-width / 4, scale=0.75))
    second = dict(caption, id="caption-on-left", start=6 * ticks, end=10 * ticks, style=second_style)
    row = next(i for i, track in enumerate(ui.project()["tracks"]) if track["id"] == "ui-captions")
    ui.seed({"op": "patch", "item": caption["id"], "set": {"style": style}},
            {"op": "insert", "track": "ui-captions", "item": second})
    ui.ed.select_clip(3, row, caption["id"])
    ui.click("caption_style")
    original = ui.project()
    left = ui.frame("before-transform-copy", at)

    def side(frame):
        return [changed_pixels(dry, frame, x_range=range(start, end, 2))
                for start, end in ((0, 160), (160, 320))]

    l, r = side(left)
    assert l > 15 and l > 4 * r, ("left caption", l, r)
    ui.inspector_scroll("caption_style_all")
    ui.ed.edit_target("caption_style_all")
    ui.ed.save()
    updated = ui.project()
    assert ui.item(second["id"])["style"] == ui.item(caption["id"])["style"]
    assert ui.item(second["id"])["words"] == second["words"]
    right = ui.frame("after-transform-copy", at)
    l, r = side(right)
    assert r > 15 and r > 4 * l, ("right caption", l, r)

    def observe(phase):
        expect_frame(ui, "transform-copy-" + phase, at, left if phase == "undo" else right)
        assert ("caption_style_all" in ui.targets()) == (phase == "undo"), (
            "Apply to all must be disabled when the editable captions match"
        )

    observe("redo")
    ui.check_history(original, updated, observe=observe)
    return {"before": "left", "after": "right", "disabled_when_equal": True}


def decode_export_sample(path, at):
    pixels = subprocess.check_output([
        "ffmpeg", "-nostdin", "-v", "error", "-threads", "1", "-ss", str(at), "-i", path,
        "-frames:v", "1", "-vf", "scale=64:36:flags=area", "-pix_fmt", "rgb24",
        "-threads", "1", "-f", "rawvideo", "-",
    ])
    assert len(pixels) == 64 * 36 * 3, f"missing decoded export frame sample: {path}"
    return pixels


def export_codec(expect_export_finished, ticks, codec_steps, codec, suffix, container, ui, format_steps=0):
    ident = ui.video()["items"][0]["id"]
    ui.seed({"op": "patch", "item": ident, "set": {"end": ticks}})
    original = ui.project()
    ui.click("title_export")
    ui.click("export_size")
    ui.click("export_size")
    for _ in range(format_steps):
        ui.click("export_format")
    for _ in range(codec_steps):
        ui.click("export_codec")
    ui.click("export_fps")
    out = (ui.proof.OUT / ui.proof.PROJECT_NAME).with_suffix(suffix)
    assert not out.exists()
    ui.click("export_go")
    expect_export_finished(ui, out)
    probe = json.loads(ui.proof.run(
        "ffprobe", "-v", "error", "-select_streams", "v:0",
        "-show_entries", "stream=codec_name,width,height,avg_frame_rate:format=format_name,duration:format_tags=major_brand",
        "-of", "json", out,
    ))
    assert probe["streams"] == [{
        "codec_name": codec, "width": 1280, "height": 720, "avg_frame_rate": "30/1",
    }], ("encoded video settings", probe)
    assert container in probe["format"]["format_name"].split(","), probe
    # ffprobe reports MOV/MP4 and Matroska/WebM as shared demuxers.
    if container in ("webm", "matroska"):
        with out.open("rb") as stream:
            header = stream.read(64)
        doctype = b"\x84webm" if container == "webm" else b"\x88matroska"
        assert header.startswith(b"\x1a\x45\xdf\xa3") and b"\x42\x82" + doctype in header, header
    else:
        assert probe["format"]["tags"]["major_brand"].strip() == {"mp4": "isom", "mov": "qt"}[container], probe
    assert math.isclose(float(probe["format"]["duration"]), 1, abs_tol=0.05), probe
    expected = decode_export_sample(ui.proof.OUT / "ui-fixture.mp4", 0.5)
    actual = decode_export_sample(out, 0.5)
    mean_error = sum(abs(a - b) for a, b in zip(actual, expected)) / len(expected)
    # Allow codec and scaling differences, but reject blank or substituted video.
    assert mean_error < 12, ("decoded export frame differs from source", mean_error)
    assert ui.project() == original and not ui.app()["dirty"], "export settings edited the project"
    return dict(probe, mean_rgb_error=round(mean_error, 2))


def register(case, *, select_shader, changed_pixels, select_caption, caption_fixture,
             ticks, expect_export_finished):
    for field, at in (("fade_in", 0.75), ("fade_out", 9.25)):
        case(f"inspector-shader-{field.replace('_', '-')}")(
            partial(shader_fade, select_shader, changed_pixels, field, at))
    case("inspector-single-clip-visibility")(
        partial(single_clip_visibility, select_caption, changed_pixels))
    case("caption-style-transform-apply-all")(
        partial(caption_transform_copy, caption_fixture, changed_pixels, ticks))
    for name, format_steps, codec_steps, codec, suffix, container in (
        ("h264", 0, 0, "h264", ".mp4", "mp4"),
        ("hevc", 0, 1, "hevc", ".mp4", "mp4"),
        ("prores", 1, 1, "prores", ".mov", "mov"),
        ("mkv", 2, 0, "h264", ".mkv", "matroska"),
        ("vp9", 3, 0, "vp9", ".webm", "webm"),
    ):
        case(f"export-container-{name}")(
            partial(export_codec, expect_export_finished, ticks, codec_steps, codec, suffix, container,
                    format_steps=format_steps))
