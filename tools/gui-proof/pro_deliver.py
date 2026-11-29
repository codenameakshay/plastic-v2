"""Pro deliver proof: export presets, size estimate and the In/Out range."""

import json
import re

from ui_steps import UI

TICKS = 705600000
FPS = 30


def mb(text):
    return int(re.fullmatch(r"≈ (\d+) MB", text).group(1))


def exercise(proof):
    proof.PROJECT_NAME = "pro-deliver.plastic"
    proof.AT = 0
    source = proof.OUT / "pro-deliver-tone.mp4"
    # ProRes is estimated from the project's pixels, so the project must be 1080p for it to dwarf a 10 Mbps H.264 file.
    proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i", f"testsrc2=size=1920x1080:rate={FPS}:duration=8",
              "-f", "lavfi", "-i", "sine=frequency=440:duration=8", "-shortest",
              "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", source, timeout=30)
    proof.run(proof.BIN / "plastic", "new", source, "-o", proof.OUT / proof.PROJECT_NAME, timeout=30)
    editor = proof.Editor(startup_timeout=60)
    try:
        ui = UI(proof, editor)
        project = proof.OUT / proof.PROJECT_NAME
        shown = project / ".plastic/export-ui.json"
        saved = project / ".plastic/export-preset.json"

        def read(path, key=None):
            try:
                value = json.loads(path.read_text())
            except (OSError, ValueError):
                return None
            return value if key is None else value.get(key)

        def estimate(preset):
            return ui.wait(lambda: v if (v := read(shown)) and v["active"] == preset and v["estimate"] else None)

        ui.click("title_export")
        ui.click("export_pro_youtube")
        youtube = estimate("export_pro_youtube")
        entire = mb(youtube["estimate"])
        assert (settings := read(saved))["size"] == "1080p" and settings["codec"] == "H.264" and settings["fps"] == "Same as project", settings
        ui.capture("deliver-youtube-selected")

        ui.click("export_pro_prores")
        prores = estimate("export_pro_prores")
        assert mb(prores["estimate"]) > 10 * entire, (youtube, prores)
        assert (settings := read(saved))["codec"] == "ProRes" and settings["format"] == "MOV", settings

        ui.click("export_pro_reel")
        ui.wait(lambda: (v := read(shown)) and v["active"] == "export_pro_reel")
        assert read(saved, "aspect") == "Portrait 9:16" and read(saved, "fps") == "30", read(saved)

        ui.key("f")
        ui.wait(lambda: (v := read(shown)) and v["active"] is None)
        ui.key("escape")

        ui.seek(2)
        ui.key("i")
        ui.seek(5)
        ui.key("o")
        first, last = ui.wait(lambda: ui.app()["pro"]["transport"]["range"])
        ui.click("title_export")
        ui.click("export_pro_youtube")
        estimate("export_pro_youtube")
        ui.click("export_use_inout")
        custom = ui.wait(lambda: read(saved, "video_range") if (read(saved, "video_range") or {}).get("mode") == "custom" else None)
        assert custom["custom"] == {"start": first * TICKS // FPS, "end": (last + 1) * TICKS // FPS}, (custom, first, last)
        expected = round((10e6 + 320e3) * (last + 1 - first) / FPS / 8 / 1e6)
        ranged = ui.wait(lambda: v if (v := read(shown)) and v["estimate"] == f"≈ {expected} MB" else None)
        assert expected < entire, (expected, entire)
        ui.capture("deliver-use-inout")
        return {"entire": youtube, "prores": prores, "range": [first, last], "ranged": ranged}
    finally:
        editor.quit()
