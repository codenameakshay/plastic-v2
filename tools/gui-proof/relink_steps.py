"""Exercise export preflight and relink history with private sources."""

import shutil


def register(case, expect_export_finished, decode_sample, ticks):
    @case("export-missing-media-relink")
    def relink(ui):
        out = ui.proof.OUT
        project = out / ui.proof.PROJECT_NAME
        dest = project.with_suffix(".mp4")
        source = ui.video()["items"][0]
        media_id = "export-first"
        original = out / "first-source.mp4"
        replacement = out / "relocated.mp4"
        second = out / "second-source.mp4"
        second_replacement = out / "second-relocated.mp4"

        def solid(path, color):
            ui.proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                         f"color={color}:s=320x180:r=24:d=2", "-c:v", "libx264",
                         "-threads", "1", "-pix_fmt", "yuv420p", path)

        shutil.copyfile(out / "ui-fixture.mp4", original)
        solid(second, "lime")
        # Import owns a copy of temporary media; make these sources external so
        # moving them below actually exercises the missing-media dialog.
        for ident, path in ((media_id, original), ("zz-second", second)):
            ui.proof.run(ui.proof.BIN / "plastic", "media", "add", project, path, "--id", ident)
            ui.proof.run(ui.proof.BIN / "plastic", "media", "relink", project, ident, path)
        ui.seed({"op": "patch", "item": source["id"], "set": {"media": media_id, "end": 2 * ticks, "audio": None}},
                {"op": "insert", "track": ui.video()["id"], "item": dict(source, id="second-clip",
                    media="zz-second", start=2 * ticks, end=4 * ticks, src_in=0, audio=None)})
        before = ui.project()
        assert before["media"][media_id]["path"] == str(original.resolve())
        assert before["media"]["zz-second"]["path"] == str(second.resolve())
        reference = decode_sample(ui.render("first-online", 0), 0)
        second_reference = decode_sample(ui.render("second-online", 3), 0)
        original.rename(replacement)
        second.rename(second_replacement)
        ui.click("title_export")
        ui.click("export_go")
        ui.wait(lambda: "export_relink" in ui.targets())
        assert ui.app()["exporting"] is None and not dest.exists()
        assert original.name in ui.app()["status"]

        ui.click("export_relink")
        ui.wait(lambda: ui.app()["prompt"] == "Replacement media path")
        ui.key("escape")
        ui.wait(lambda: ui.app()["prompt"] is None and "export_relink" in ui.targets())
        ui.click("export_dismiss")
        ui.wait(lambda: "export_relink" not in ui.targets())
        assert ui.project() == before and not ui.app()["dirty"] and not dest.exists()
        ui.click("title_export")
        ui.click("export_go")

        ui.click("export_relink")
        wrong_kind = ui.proof.ROOT / "crates/plastic-render/tests/fixtures/source-matte-person.png"
        shutil.copyfile(wrong_kind, out / "wrong.png")
        ui.ed.dialog_text("../wrong.png")
        ui.wait(lambda: "same kind of media" in (ui.app()["status"] or ""))
        assert ui.project() == before and not ui.app()["dirty"]

        ui.click("export_relink")
        ui.ed.dialog_text(f"../{replacement.name}")
        ui.wait(lambda: "export_retry" in ui.targets() and ui.app()["dirty"])
        ui.ed.save()
        partial = ui.project()
        assert partial["media"][media_id]["path"] == str(replacement.resolve())
        ui.click("export_retry")
        ui.wait(lambda: second.name in (ui.app()["status"] or ""))
        assert ui.app()["exporting"] is None and not dest.exists()

        ui.click("export_relink")
        ui.ed.dialog_text(f"../{second_replacement.name}")
        ui.wait(lambda: "export_relink" not in ui.targets() and ui.app()["dirty"])
        ui.ed.save()
        after = ui.project()
        assert after["media"]["zz-second"]["path"] == str(second_replacement.resolve())
        ui.click("export_retry")
        expect_export_finished(ui, dest)
        duration = float(ui.proof.run("ffprobe", "-v", "error", "-show_entries", "format=duration",
                                      "-of", "csv=p=0", dest).strip())
        assert abs(duration - 4) < .05, duration

        def compare(label, got, expected):
            error = sum(abs(a - b) for a, b in zip(got, expected)) / len(expected)
            assert error < 12, (label, error)
            return round(error, 2)

        errors = [compare("first exported source", decode_sample(dest, 0), reference),
                  compare("second exported source", decode_sample(dest, 3), second_reference)]
        ui.ed.close_export_result()

        # Give the old paths different pixels so undo and redo cannot pass
        # by using a cached frame from the replacement.
        solid(original, "red")
        solid(second, "blue")
        def assert_solid(pixels, channel):
            rgb = [sum(pixels[index::3]) / (len(pixels) / 3) for index in range(3)]
            assert rgb[channel] > 180 and max(rgb[index] for index in range(3) if index != channel) < 70, rgb

        def observe_first(label):
            got = decode_sample(ui.render(f"first-relink-{label}", 0), 0)
            if label == "undo":
                assert_solid(got, 0)
            else:
                compare(label, got, reference)

        def observe_second(label):
            got = decode_sample(ui.render(f"second-relink-{label}", 3), 0)
            if label == "undo":
                assert_solid(got, 2)
            else:
                compare(label, got, second_reference)

        ui.check_history(partial, after, observe=observe_second)
        ui.key("z", "cmd")
        ui.ed.save()
        assert ui.project() == partial
        ui.check_history(before, partial, observe=observe_first)
        return {"missing": [original.name, second.name], "duration_seconds": duration,
                "decoded_export_rgb_errors": errors}
