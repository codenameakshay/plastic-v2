#!/usr/bin/env python3
"""Uses every control that the service offers a phone, on a real project, and undoes each change.

  sweep.py <phone-binary> <phone-state-dir> <project-id> [report.tsv]

It asks the Mac for the same descriptions as the app does (Adjust for each kind of clip, the catalogues of titles,
looks, effects, transitions, layouts and caption presets), sends a new value for each control in the form that the app
sends, and checks that the Mac saved a change. Use a copy of a project: every change is undone, but the history grows.
"""
import gzip, json, subprocess, sys, tempfile, time

phone, state, project = sys.argv[1:4]
rows, count = [], 0


def call(method, **params):
    run = subprocess.run([phone, "call", state, method, json.dumps({"project": project, **params})], capture_output=True, text=True)
    if run.returncode:
        return {"error": (run.stderr or run.stdout).strip().split("\n")[-1].removeprefix("Error: ")}
    return json.loads(run.stdout[run.stdout.index("{"):])


def edit(area, what, method, **params):
    """Makes one edit, notes the result, and says if something is there to undo."""
    global count
    count += 1
    answer = call(method, op=f"sweep-{int(time.time())}-{count}", **params)
    good = "error" not in answer and answer.get("changed", True)
    rows.append((area, what, "ok" if good else "no change" if "error" not in answer else "refused", answer.get("error", "")))
    return good


def undo():
    global count
    count += 1
    call("edit.undo", op=f"sweep-{int(time.time())}-{count}")


def trial(area, what, method, **params):
    if edit(area, what, method, **params): undo()


def values(control):
    """New values for a control, as (control ID, value), in the form that the app sends."""
    id, kind, now = control["id"], control["kind"], control.get("value")
    if kind == "number":
        low, high, grid = max(control["min"], -900), min(control["max"], 900), control.get("grid") or 0.01
        to = low + round((high - low) * 0.6 / grid) * grid
        yield id, to if abs(to - (now or 0)) > grid / 2 else low + round((high - low) * 0.3 / grid) * grid
    elif kind == "toggle": yield id, not now
    elif kind == "choice":
        others = [option["id"] for option in control["options"] if option["id"] != now]
        # Long lists, such as the shader presets, have their own round below.
        for option in others if len(others) <= 12 else others[:1] + others[-1:]: yield id, option
    elif kind == "color": yield id, "#FF8800"
    elif kind == "multiline": yield id, {"base": now or "", "text": (now or "") + " again"}
    elif kind == "anchor": yield "anchor", 0 if now != 0 else 8
    elif kind == "action" and "job" not in control and id not in ("lut_import", "grade_paste", "grade_reset", "scopes_open"): yield id, True
    elif kind == "wheels":
        for wheel in control["wheels"]: yield wheel["id"], {"x": 0.3, "y": -0.4}
    elif kind == "curves":
        for channel in control["channels"]: yield "curve_set", {"channel": channel["id"], "points": [[0, 0], [0.5, 0.7], [1, 1]]}
    elif kind == "motion_presets":
        for preset in control["presets"]: yield "motion_preset", preset["id"]
    elif kind == "title_animation":
        for group in control.get("groups", []):
            for item in group["items"]: yield f"{id}_in", {"preset": item["id"]}
    elif kind == "transition" and control.get("cut"):
        for group in control["groups"]:
            for item in group["items"]: yield id, {"preset": item["id"]}
    elif kind == "shader_point": yield id, {"x": control["min_x"] + (control["max_x"] - control["min_x"]) * 0.7, "y": control["min_y"] + (control["max_y"] - control["min_y"]) * 0.2}
    elif kind == "font": yield "title_font", "Georgia"
    elif kind == "speed":
        for preset in control.get("presets", []):
            if preset["rate"] != 1: yield "speed_rate", preset["rate"]
        for ramp in control.get("ramps", []): yield "speed_ramp", ramp["index"]
        yield "speed_interpolation", "blend"
        yield "speed_key_add", True
        yield "speed_freeze", 1.0
    elif kind == "keyframes":
        for prop in control["properties"]: yield "key_add", {"property": prop["id"]}


def adjust(area, item, frame):
    """Every control of Adjust for one clip."""
    base = {"items": [item], "primary": item, "frame": frame}
    described = call("inspector.get", **base)
    if "error" in described: rows.append((area, "inspector.get", "refused", described["error"])); return
    seen = set()
    for tab in described.get("tabs", []):
        for section in tab.get("sections", []):
            for control in section.get("controls", []):
                if control.get("disabled") or control["id"] in seen: continue
                seen.add(control["id"])
                for id, value in values(control):
                    trial(area, f"{tab['id']} / {control.get('label') or id} = {json.dumps(value)[:60]}", "edit.inspector",
                          control=id, value=value, name=control.get("label") or id, **base)


def items():
    with tempfile.NamedTemporaryFile() as out:
        subprocess.run([phone, "get", state, f"/v1/projects/{project}", out.name], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        body = open(out.name, "rb").read()
    return json.loads(gzip.decompress(body) if body[:2] == b"\x1f\x8b" else body)["project"]


doc = items()
fps, second = doc["canvas"]["fps"], 705_600_000
clips = [(track, item) for track in doc["tracks"] for item in track["items"]]

def job(area, what, method, **params):
    """Runs a job that saves an edit, and undoes it."""
    started = call(method, **params)
    id = started.get("job", {}).get("id")
    for _ in range(240):
        now = next((job for job in call("jobs.list").get("jobs", []) if job["id"] == id), None) if id else None
        if not now or now["state"] != "running": break
        time.sleep(0.25)
    good = now is not None and now["state"] == "done"
    rows.append((area, what, "ok" if good else "refused", "" if good else started.get("error") or (now or {}).get("detail", "")))
    if good: undo()


for kind in dict.fromkeys(item["type"] for _, item in clips):
    item = next(item for _, item in clips if item["type"] == kind)
    adjust(f"adjust {kind}", item["id"], (item["start"] + item["end"]) // 2 * fps // second)

video = next((item for _, item in clips if item["type"] == "video"), None)
at = (video["start"] + video["end"]) // 2 if video else 0
if video:
    here = {"items": [video["id"]], "primary": video["id"], "frame": at * fps // second}
    job("jobs", "balance white", "subject.auto_colour", mode="wb", **here)
    job("jobs", "exposure and contrast", "subject.auto_colour", mode="color", **here)
catalog = call("media.catalog")
for title in catalog["titles"]: trial("titles", title["id"], "edit.media.title_add", preset=title["id"], at=at)
for look in catalog["looks"]:
    if look["id"] != "none": trial("looks", look["id"], "edit.media.look_apply", look=look["id"], at=at, selected=video["id"], items=[video["id"]])
for layout in catalog["layouts"]: trial("layouts", layout["id"], "edit.media.layout_apply", preset=layout["id"], at=at)
trial("effects", "color grade", "edit.media.grade_layer", at=at)
effects = catalog["effects"]
for effect in effects.get("built_ins", []) + [item for group in effects.get("shaders", []) for item in (group.get("items") or [group])]:
    if edit("effects", effect["id"], "edit.media.effect_apply", kind=effect["id"], at=at):
        made = [item for track in items()["tracks"] for item in track["items"] if item["id"] not in {item["id"] for _, item in clips}]
        if made: adjust(f"adjust effect {effect['id']}", made[0]["id"], at * fps // second)
        undo()
caption = next((item for _, item in clips if item["type"] == "caption"), None)
if caption:
    for preset in call("captions.status")["presets"]:
        if preset["id"] == caption["style"].get("preset"): continue
        trial("caption presets", preset["id"], "edit.captions.preset", item=caption["id"], all=False, preset=preset["id"])
    for way in (1, -1): trial("captions", f"next preset {way}", "edit.captions.preset_step", item=caption["id"], all=False, delta=way)
    middle = (caption["start"] + caption["end"]) // 2
    trial("captions", "split", "edit.captions.split", item=caption["id"], at=middle)
    trial("captions", "merge with next", "edit.captions.merge", items=[item["id"] for _, item in clips if item["type"] == "caption"][:2])
    trial("captions", "find and replace", "edit.captions.find_replace", find="the", replace="this", all=True)

if video:
    id, middle, step = video["id"], at, second // fps
    T = "edit.timeline."
    trial("timeline", "split", T + "split", items=[id], at=middle)
    for edge in ("start", "end"):
        trial("timeline", f"trim {edge} to playhead", T + "trim_playhead", item=id, edge=edge, at=middle)
        trial("timeline", f"ripple {edge}", T + "ripple", item=id, edge=edge, to=middle)
        trial("timeline", f"fade {edge}", T + "fade", item=id, incoming=edge == "start", flicks=second // 2)
    trial("timeline", "slip", T + "slip", item=id, shift=-10 * step)
    for frames in (-1, 1, 10): trial("timeline", f"nudge {frames}", T + "nudge", items=[id], frames=frames)
    for name in ("duplicate", "delete", "ripple_delete", "mute_clips", "detach_audio", "cut"): trial("timeline", name, T + name, items=[id])
    trial("timeline", "paste", T + "paste", at=doc["tracks"][0]["items"][-1]["end"] + 40 * second)
    trial("timeline", "hide", T + "clip_hide", item=id, hidden=True)
    trial("timeline", "label", T + "label", item=id, label_color="red")
    trial("timeline", "speed", T + "clip_speed", item=id, rate=2.0)
    trial("timeline", "speed ramp", T + "clip_speed", item=id, ramp=0)
    trial("timeline", "volume", T + "volume", item=id, volume=50.0)
    trial("timeline", "add keyframe", T + "key_add", item=id, at=middle)
    # Two halves touch, so there is a cut for a roll, a transition and a marker.
    if edit("timeline", "split for the cut", T + "split", items=[id], at=middle):
        now = [item for track in items()["tracks"] for item in track["items"]]
        left, right = (next(item["id"] for item in now if item["type"] == "video" and item[end] == middle) for end in ("end", "start"))
        trial("timeline", "roll", T + "roll", left=left, right=right, to=middle + 10 * step)
        trial("timeline", "default transition", T + "transition", frame=middle * fps // second, items=[], zoom=80.0)
        for group in catalog["transitions"]:
            for item in group["items"]: trial("transitions", item["id"], "edit.media.transition_apply", preset=item["id"], selected=right, at=middle)
        undo()
    if edit("timeline", "add marker", T + "marker_add", at=middle):
        marker = items()["markers"][-1]["id"]
        trial("timeline", "rename marker", T + "marker_update", id=marker, name="Here")
        trial("timeline", "move marker", T + "marker_update", id=marker, at=middle + step)
        trial("timeline", "split at markers", T + "split_markers", item=id)
        trial("timeline", "delete marker", T + "marker_delete", id=marker)
        undo()
    track = next(track for track, item in clips if item["id"] == id)
    for key, value in (("locked", True), ("muted", True), ("solo", True), ("visible", False), ("name", "Renamed"), ("index", 0)):
        trial("tracks", key, T + "track_set", track=track["id"], **{key: value})
    for kind in ("video", "audio"): trial("tracks", f"add {kind}", T + "track_add", kind=kind)
    trial("tracks", "delete", T + "track_delete", track=track["id"])
for aspect in call("viewer.info")["aspects"]:
    label = aspect["label"] if isinstance(aspect, dict) else aspect
    trial("canvas", label, "edit.viewer.canvas", aspect=label)
for rate in (24, 25, 48, 50, 60): trial("canvas", f"{rate} fps", "edit.viewer.canvas", fps=rate)
trial("canvas", "1080 x 1350", "edit.viewer.canvas", width=1080, height=1350)

if len(sys.argv) > 4 and items() != doc: rows.append(("end", "everything undone", "refused", "the project is not as it was"))
if len(sys.argv) > 4:
    with open(sys.argv[4], "w") as out: out.write("area\twhat\tresult\treason\n" + "".join("\t".join(map(str, row)) + "\n" for row in rows))
bad = [row for row in rows if row[2] != "ok"]
print(f"{len(rows) - len(bad)} of {len(rows)} changed the project")
for row in bad[:80]: print("  " + " | ".join(map(str, row)))
sys.exit(bool(bad))
