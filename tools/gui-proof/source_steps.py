"""Check the Library transport against known source frames."""

import time

def saturated(rgb, channel):
    return rgb[channel] > 180 and rgb[channel] - max(c for i, c in enumerate(rgb) if i != channel) > 110


def register(case, ticks):
    @case("library-source-transport")
    def preview(ui):
        out = ui.proof.OUT
        project = out / ui.proof.PROJECT_NAME
        path = out / "alpha-source.mp4"
        second = out / "beta-source.mp4"
        ui.proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                     "color=red:s=320x180:r=24:d=15,drawbox=color=blue:t=fill:enable='gte(t,0.75)',"
                     "drawbox=color=lime:t=fill:enable='gte(t,1.5)'",
                     "-c:v", "libx264", "-threads", "1", "-pix_fmt", "yuv420p", path)
        ui.proof.run(ui.proof.BIN / "plastic", "media", "add", project, path, "--id", "source-proof")
        ui.proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                     "color=yellow:s=320x180:r=24:d=1", "-c:v", "libx264",
                     "-threads", "1", "-pix_fmt", "yuv420p", second)
        ui.proof.run(ui.proof.BIN / "plastic", "media", "add", project, second, "--id", "other-source")
        ui.wait(lambda: "library_preview_ready_1" in ui.targets())
        before = ui.project()
        timeline = ui.app()["frame"]
        ui.select_library_media("source-proof")
        ui.click("library_source_open")

        def source():
            return ui.app()["source_preview"]

        def sample(label):
            x, y = ui.targets()["library_source_picture"]
            return ui.capture(label).rgb(x, y)

        ui.wait(lambda: (state := source()) and state["shown"] == 0)
        red = sample("library-source-zero")
        assert saturated(red, 0), red
        ui.click("library_source_forward")
        ui.wait(lambda: source()["shown"] == 1)
        blue = sample("library-source-one")
        assert saturated(blue, 2), blue
        ui.click("library_source_speed")
        ui.wait(lambda: source()["speed"] == 1.25)
        ui.click("library_source_speed")
        ui.wait(lambda: source()["speed"] == 1.5)
        x, y = ui.targets()["library_source_play"]
        ui.ed.drive("click", x, y, prime=False)

        def timing(after):
            state = source()
            if state["playing"] and state["time"] >= after:
                return state["time"], time.monotonic()

        first_position, first_clock = ui.wait(lambda: timing(1.1))
        last_position, last_clock = ui.wait(lambda: timing(first_position + 2))
        actual_speed = (last_position - first_position) / (last_clock - first_clock)
        assert 1.2 < actual_speed < 1.8, actual_speed
        ui.ed.drive("click", x, y, prime=False)
        paused = ui.wait(lambda: state if not (state := source())["playing"] else None)
        ui.wait(lambda: source()["shown"] >= paused["time"] - 1 / 24)
        green = sample("library-source-paused")
        assert saturated(green, 1), green
        assert source()["time"] == paused["time"] < 15, source()
        ui.ed.drive("click", x, y, prime=False)
        ui.wait(lambda: (state := source())["playing"] and state["time"] > paused["time"])
        x2, y2 = ui.targets()["library_preview_ready_1"]
        ui.ed.drive("click", x2, y2, prime=False)
        ui.wait(lambda: ui.app()["browser_selection"] == "other-source" and source() is None
                and "library_source_picture" not in ui.targets())
        ui.click("library_source_open")
        ui.wait(lambda: (state := source()) and state["media"] == "other-source"
                and state["shown"] == 0 and not state["playing"])
        yellow = sample("library-second-source")
        assert min(yellow[:2]) > 180 and min(yellow[:2]) - yellow[2] > 120, yellow
        before_expand = ui.targets()["library_source_picture"]
        ui.click("library_source_expand")
        ui.wait(lambda: source()["expanded"] and ui.targets()["library_source_picture"][0] > before_expand[0] + 100)
        expanded = sample("library-second-source-expanded")
        assert min(expanded[:2]) > 180 and min(expanded[:2]) - expanded[2] > 120, expanded
        ui.key("escape")
        ui.wait(lambda: not source()["expanded"] and ui.targets()["library_source_picture"] == before_expand)
        assert min(sample("library-second-source-restored")[:2]) > 180
        assert not ui.app()["dirty"] and ui.app()["frame"] == timeline and ui.project() == before
        return {"red": red, "blue": blue, "green": green, "paused_at": paused["time"],
                "measured_speed": round(actual_speed, 2), "selected_source_rgb": yellow, "expanded_rgb": expanded}

    @case("library-preview-state-recovery")
    def card_states(ui):
        out = ui.proof.OUT
        path = out / "alpha-card.mp4"
        ready = out / "ready-card.mp4"
        ui.proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                     "color=red:s=320x180:r=24:d=1", "-c:v", "libx264",
                     "-threads", "1", "-pix_fmt", "yuv420p", ready)
        path.write_bytes(ready.read_bytes())
        item = ui.video()["items"][0]["id"]
        ui.seed({"op": "patch", "item": item, "set": {"end": 40 * ticks, "speed": {"rate": 0.25}}})
        first = ui.wait(lambda: (state := ui.app())["frame"] == state["shown_frame"] and state["frame"])
        ui.key("space")
        ui.wait(lambda: (state := ui.app())["playing"] and state["shown_frame"] > first)
        ui.proof.run(ui.proof.BIN / "plastic", "media", "add",
                     out / ui.proof.PROJECT_NAME, path, "--id", "recover-card", "--copy", "--no-proxy")
        imported = ui.managed_fixture("recover-card")
        imported.write_bytes(b"not a video")
        ui.wait(lambda: "library_preview_loading_0" in ui.targets())
        assert ui.app()["playing"]
        ui.key("space")
        ui.wait(lambda: not ui.app()["playing"] and "library_preview_failed_0" in ui.targets())
        fx, fy = ui.targets()["library_preview_failed_0"]
        failed = ui.capture("library-card-failed").rgb(fx, fy)
        ready.replace(imported)
        ui.wait(lambda: "library_preview_ready_0" in ui.targets())
        rx, ry = ui.targets()["library_preview_ready_0"]
        recovered = ui.capture("library-card-recovered").rgb(rx, ry)
        assert saturated(recovered, 0) and failed != recovered, (failed, recovered)
        assert "recover-card" in ui.project()["media"] and not ui.app()["dirty"]
        return {"states": ["loading", "failed", "ready"], "recovered_rgb": recovered}
