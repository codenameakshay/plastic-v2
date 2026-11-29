"""Pro audio meter proof: meter levels while playing and their decay after pause."""

import time

from ui_steps import UI

FLOOR = -60.0
DECAY_SECONDS = 5


def exercise(proof):
    proof.PROJECT_NAME = "pro-meters.plastic"
    proof.AT = 0
    source = proof.OUT / "pro-meters-tone.mp4"
    proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=8",
              "-f", "lavfi", "-i", "sine=frequency=440:duration=8", "-shortest",
              "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", source, timeout=30)
    proof.run(proof.BIN / "plastic", "new", source, "-o", proof.OUT / proof.PROJECT_NAME, timeout=30)
    editor = proof.Editor(startup_timeout=60)
    try:
        ui = UI(proof, editor)

        def meters():
            return ui.app()["pro"]["meters"]

        assert meters()["levels"] == [FLOOR, FLOOR], meters()
        # Launch keeps redrawing while the first picture, waveforms and layout load; idle starts once that stops.
        ui.ed.settle(quiet=1.0, seconds=20)
        idle = ui.app()["renders"]
        time.sleep(0.7)
        assert ui.app()["renders"] == idle, "an idle editor redrew"

        editor.key("space")
        playing = ui.wait(lambda: m if (m := meters()) and ui.app()["playing"] and max(m["levels"]) > -40 else None,
                          seconds=8)
        assert min(playing["levels"]) > -40 and max(playing["peak_hold"]) >= max(playing["levels"]) - 0.01, playing

        editor.key("space")
        paused_at = time.monotonic()
        ui.wait(lambda: not ui.app()["playing"], seconds=3)
        floored = ui.wait(lambda: m if (m := meters())["levels"] == m["peak_hold"] == [FLOOR, FLOOR] else None,
                          seconds=DECAY_SECONDS)
        # The redraw that paints the floor is throttled and lands after the state reads floor; redraws must then stop.
        ui.ed.settle(quiet=0.5, seconds=5)
        settled = ui.app()["renders"]
        time.sleep(0.7)
        assert ui.app()["renders"] == settled, "meters kept redrawing after they reached the floor"
        return {"playing": playing, "floor_after_s": round(time.monotonic() - paused_at, 2), "floored": floored}
    finally:
        editor.quit()
