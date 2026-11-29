import json

import r5_gui_steps as r5
from ui_steps import UI


STEP = "bf19-stabilized-viewer"


def exercise(proof):
    assert proof.CAPTURE_ONLY
    proof.PROJECT_NAME = "bf19-stabilized-viewer.plastic"
    proof.AT = 0.5
    bundle = proof.OUT / proof.PROJECT_NAME
    source = proof.OUT / "shaken.mp4"
    proof.run(
        "ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
        "testsrc2=s=1024x576:r=30,trim=end_frame=1,loop=-1:1:0,setpts=N/30/TB,"
        "crop=960:540:32+11*sin(n*0.43):18+8*cos(n*0.43)",
        "-t", "2", "-c:v", "libx264", "-crf", "10", source, timeout=30,
    )
    plastic = proof.BIN / "plastic"
    proof.run(plastic, "new", source, "-o", bundle, timeout=30)

    def look(at, folder):
        result = json.loads(proof.run(plastic, "look", bundle, "--at", at, "--out", proof.OUT / folder,
                                      "--format", "png", "--json", timeout=30))
        return result["frames"][0]["frame"]

    def pixel_hash(path):
        return proof.run("ffmpeg", "-nostdin", "-v", "error", "-i", path, "-pix_fmt", "rgba",
                         "-f", "hash", "-hash", "sha256", "-", timeout=10).strip()

    times = (0.5, 1.2)
    before = [pixel_hash(look(at, "before")) for at in times]
    report = json.loads(proof.run(plastic, "media", "stabilize", bundle, "source", "--apply-all",
                                  "--json", timeout=120))
    assert report["items"] == ["clip"], report
    assert report["report"]["correction"]["maxPx"] > 2, report
    editor = proof.Editor(startup_timeout=60)
    try:
        ui = UI(proof, editor)
        frames = []
        for at, unchanged in zip(times, before):
            state = r5.seek(ui, at)
            r5.ready(ui)
            path = proof.OUT / f"displayed-{at}.png"
            r5.action(ui, "export_frame_menu")
            ui.wait(lambda: ui.app()["prompt"] == "Export frame path")
            r5.action(ui, "submit_prompt", text=str(path))
            ui.wait(lambda: ui.app()["status"] == f"Exported frame to {path}")
            displayed = pixel_hash(path)
            expected = pixel_hash(look(at, "stabilized"))
            assert displayed == expected and displayed != unchanged, (at, displayed, expected, unchanged)
            frames.append({"time": at, "frame": state["shown_frame"], "rgba_hash": displayed})
        r5.capture(ui, "stabilized-viewer")
        return {"rgba_pixel_match": frames, "unstabilized_control_differs": True, "os_input": False}
    finally:
        editor.quit()
