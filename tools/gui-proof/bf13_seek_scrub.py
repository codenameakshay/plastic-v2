"""Heavy, media-free viewer transport and timeline press/drag/release proof."""

import json
import time
import traceback

from ui_steps import TICKS, UI


STEP = "bf13-seek-scrub"
DURATION_SECONDS = 13 * 60 + 16
FPS = 24
TOTAL_FRAMES = DURATION_SECONDS * FPS
SEQUENCES = {
    "overview": ((1200, 7000, 18000, 5000), (13000, 3000, 9000, 15000)),
    "ruler": ((1600, 8100, 17200, 5900), (12300, 4200, 9700, 15800)),
}
CODE_SOURCE = """export default function Graphic({time}) {
    let sample = time + GRAPHIC_SEED;
    for (let i = 0; i < 8000000; i++) sample = Math.sin(sample) + time;
    const hue = Math.floor((sample + time * 37) * 11) % 360;
    return <div style={{width:'100%', height:'100%', backgroundColor:`hsl(${hue} 76% 48%)`}} />;
}"""


def setup(proof):
    proof.PROJECT_NAME = "bf13-seek-scrub.plastic"
    project_dir = proof.OUT / proof.PROJECT_NAME
    project_dir.mkdir()
    project = {"id": "bf13", "name": "BF13 Heavy Scrub",
               "canvas": {"width": 320, "height": 180, "fps": FPS, "sample_rate": 48000}}
    project["media"] = {}
    code_items = []
    for index in range(63):
        media = f"bf13-graphic-{index:03d}"
        name = f"Graphic {index + 1:02d}"
        project["media"][media] = {
            "name": name, "path": "", "type": "code", "width": 320, "height": 180,
            "source": CODE_SOURCE.replace("GRAPHIC_SEED", str(index)),
        }
        start = index * TOTAL_FRAMES // 63
        end = (index + 1) * TOTAL_FRAMES // 63
        code_items.append({
            "id": f"bf13-code-{index:03d}", "name": name,
            "start": start * (TICKS // FPS),
            "end": end * (TICKS // FPS),
            "type": "code", "media": media, "src_in": 0,
            "look": {"transform": {"x": 0, "y": 0, "scale": 1, "rotation": 0}},
        })

    caption_items = []
    for index in range(900):
        start = index * 21
        end = start + 18
        caption_items.append({
            "id": f"bf13-caption-{index:04d}", "name": f"Caption {index + 1:03d}",
            "start": start * (TICKS // FPS),
            "end": end * (TICKS // FPS),
            "type": "caption", "text": f"Timeline marker {index + 1:03d}", "words": [],
            "style": {"preset": "classic", "highlight": "#FFD23F"},
        })

    project["tracks"] = [
        {"id": "bf13-captions", "name": "Captions", "kind": "caption", "visible": True,
         "muted": False, "items": caption_items},
        {"id": "bf13-code", "name": "Code graphics", "kind": "video", "visible": True,
         "muted": False, "items": code_items},
    ]
    manifest = {"format": "plastic-project", "version": 1, "project": project}
    (project_dir / "project.json").write_text(json.dumps(manifest))
    return {
        "duration_seconds": DURATION_SECONDS, "fps": FPS,
        "caption_items": len(caption_items), "code_items": len(code_items),
        "media_kinds": sorted({kind["type"] for kind in project["media"].values()}),
    }


def _point(ui, surface, frame):
    geometry = ui.geometry()
    fps = ui.project()["canvas"]["fps"]
    timeline = geometry["timeline"]
    if surface == "overview":
        width = geometry["viewport"][0]
        x = width * ((frame + 0.5) / fps) / DURATION_SECONDS
        y = ui.targets()["timeline_overview"][1]
        expected = int((x / width) * DURATION_SECONDS * fps)
    else:
        # Ruler input is rounded to milliseconds before frame_ceil is applied.
        at = (frame - 0.25) / fps
        x = timeline["label_width"] + (at - timeline["scroll"]) * timeline["zoom"]
        y = timeline["ruler_y"]
        mapped = timeline["scroll"] + (x - timeline["label_width"]) / timeline["zoom"]
        expected = (round(mapped * 1000) * fps + 999) // 1000
    assert 0 < x < geometry["viewport"][0] and 0 < y < geometry["viewport"][1], (surface, frame, x, y)
    assert expected == frame, (surface, frame, expected, x, timeline)
    return x, y, expected


def _event(ui, event, point):
    start = time.monotonic()
    ui.ed.input.event(event, x=point[0], y=point[1])
    return time.monotonic() - start


def _state(ui, frame, *, shown=False, seconds=0.9):
    try:
        return ui.wait(lambda: state if (state := ui.app())["frame"] == frame
                       and (not shown or state["displayed_playhead"] == frame / FPS) else None, seconds=seconds)
    except AssertionError:
        return ui.app()


def _scrub(ui, surface, start_frame, drag_frame, move_frame, release_frame):
    start = _point(ui, surface, start_frame)
    drag = _point(ui, surface, drag_frame)
    move = _point(ui, surface, move_frame)
    release = _point(ui, surface, release_frame)
    observations = []
    press_seconds = _event(ui, "down", start[:2])
    released = False
    try:
        pressed = _state(ui, start[2])
        observations.append({"phase": "press", "expected": start[2], "frame": pressed["frame"]})
        pressed = _state(ui, start[2], shown=True, seconds=15) if pressed["frame"] == start[2] else pressed
        observations.append({"phase": "press-held-presented", "expected": start[2],
                             "frame": pressed["frame"], "shown_frame": pressed["shown_frame"]})

        drag_seconds = _event(ui, "drag", drag[:2])
        moved = _state(ui, drag[2])
        observations.append({"phase": "drag-target", "expected": drag[2], "frame": moved["frame"],
                             "shown_frame": moved["shown_frame"]})
        pending = moved["frame"] == drag[2] and moved["shown_frame"] != drag[2]

        center_y = ui.geometry()["viewport"][1] / 2
        second_move_seconds = _event(ui, "drag", (move[0], center_y))
        moved_again = _state(ui, move[2])
        pending = pending or (moved_again["frame"] == move[2] and moved_again["shown_frame"] != move[2])
        observations.append({"phase": "move-while-pending", "expected": move[2],
                             "frame": moved_again["frame"], "shown_frame": moved_again["shown_frame"]})
        if moved_again["frame"] == move[2]:
            moved_again = _state(ui, move[2], shown=True, seconds=15)
        observations.append({"phase": "drag-frame-presented", "expected": move[2],
                             "frame": moved_again["frame"], "shown_frame": moved_again["shown_frame"]})

        release_seconds = _event(ui, "up", (release[0], center_y))
        released = True
        final = _state(ui, release[2])
        if final["frame"] == release[2]:
            final = _state(ui, release[2], shown=True, seconds=15)
        observations.append({"phase": "exact-release", "expected": release[2],
                             "frame": final["frame"], "shown_frame": final["shown_frame"]})
        return {
            "surface": surface, "frames": [start[2], drag[2], move[2], release[2]],
            "press_seconds": round(press_seconds, 4),
            "drag_seconds": round(drag_seconds, 4), "second_move_seconds": round(second_move_seconds, 4),
            "release_seconds": round(release_seconds, 4), "render_pending_during_drag": pending,
            "observations": observations,
        }
    finally:
        if not released:
            _event(ui, "up", release[:2])


def exercise(ui):
    project = ui.project()
    assert project["canvas"]["fps"] == FPS
    assert len(project["media"]) == 63 and {media["type"] for media in project["media"].values()} == {"code"}
    assert len(project["tracks"][0]["items"]) == 900
    assert len(project["tracks"][1]["items"]) == 63
    assert project["tracks"][1]["items"][0]["start"] == 0
    assert project["tracks"][1]["items"][-1]["end"] == TOTAL_FRAMES * (TICKS // FPS)

    if not ui.geometry()["timeline"]["fit"]:
        ui.click("timeline_fit")
    timeline = ui.wait(lambda: t if (t := ui.geometry()["timeline"])["fit"] else None)
    assert timeline["ruler_from"] <= 0 < timeline["ruler_to"]

    before = ui.app()["frame"]
    ui.click("timeline_play")
    playing = ui.wait(lambda: state if (state := ui.app())["playing"] and state["frame"] > before else None)
    ui.click("timeline_play")
    paused = ui.wait(lambda: state if not (state := ui.app())["playing"] else None)

    cycles = []
    for surface, sequences in SEQUENCES.items():
        for start, drag, move, release in sequences:
            cycles.append(_scrub(ui, surface, start, drag, move, release))

    failures = [
        {"surface": cycle["surface"], **observation}
        for cycle in cycles for observation in cycle["observations"]
        if observation["frame"] != observation["expected"]
        or (observation["phase"] in {"press-held-presented", "drag-frame-presented", "exact-release"}
            and observation["shown_frame"] != observation["expected"])
    ]
    assert not failures, failures
    assert {cycle["surface"] for cycle in cycles if cycle["render_pending_during_drag"]} == {"ruler", "overview"}, cycles
    return {
        "transport": {"start_frame": before, "playing_frame": playing["frame"],
                      "paused_frame": paused["frame"]},
        "scrubs": cycles,
    }


def run(proof):
    """Dedicated heavy-fixture dispatch used only by --only bf13-seek-scrub."""
    setup_result = setup(proof)
    ui = UI(proof, proof.Editor())
    try:
        try:
            result = True, {"setup": setup_result, **exercise(ui)}
        except Exception as error:
            location = traceback.extract_tb(error.__traceback__)[-1]
            result = False, f"{type(error).__name__} at {location.name}:{location.lineno}: {error}"
        proof.step(STEP, ui.ed if ui.ed.proc.poll() is None else None,
                   check=lambda: result, suite="isolated")
    finally:
        if ui.ed.proc.poll() is None:
            ui.ed.quit()
