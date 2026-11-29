"""Build disposable Plastic projects through the public CLI and timeline TSX."""

import json
import math

from deck import FIXTURE, FPS, WHO


FLICKS_PER_SECOND = 705_600_000
CAPTION_WORDS = (
    ("The", 0.00, 0.24), ("night", 0.24, 0.85), ("train", 0.85, 1.45),
    ("leaves", 1.45, 2.34), ("at", 2.34, 2.75), ("six.", 2.75, 3.60),
)
PLATE_INLINE = 30
PLATE_BLOCK = 22
PLATE_GAP = 14
OCCLUSION = {
    "behind-subject", "landmark", "margin-type", "poster-stack", "soft-script",
    "chrome-italic", "scrapbook-cutout", "marker-circle", "neo-brutal", "hero-world-wall",
}


def element(tag, **attrs):
    props = " ".join(f"{name}={{{json.dumps(value, ensure_ascii=False)}}}" for name, value in attrs.items())
    return f"<{tag} {props} />"


def track(id, name, kind, items):
    return f'<track id="{id}" name="{name}" kind="{kind}">\n' + "\n".join(items) + "\n</track>"


def synthetic_camera(work, width, height, duration, matte, ffmpeg):
    """Make a neutral studio plate and a matching, non-ML silhouette mask."""
    w, h = width // 3, height // 3
    cx = 0.66 if width < height else 0.63
    rgb, alpha = bytearray(), bytearray()
    for y in range(h):
        v = (y + 0.5) / h
        for x in range(w):
            u = (x + 0.5) / w
            dx = (u - cx) * w / h
            head = math.hypot(dx / 0.115, (v - 0.43) / 0.145)
            torso = math.hypot(dx / 0.26, (v - 0.88) / 0.30)
            # The head and shoulders form a simple camera stand-in. Feather by
            # roughly one source pixel so the matte has a useful edge.
            opacity = max(0.0, min(1.0, (1.007 - min(head, torso)) * 80))
            window = max(0, 1 - 2.0 * math.hypot(u - 0.30, (v - 0.41) * 0.8))
            wall = 28 + 55 * window + 10 * (1 - v)
            subject = 24 + 14 * max(0, 1 - head) + 9 * max(0, 1 - torso)
            luma = wall * (1 - opacity) + subject * opacity
            rgb.extend((round(luma), round(luma + 3), round(luma + 6)))
            alpha.append(round(255 * opacity))
    still = work / "plate.ppm"
    still.write_bytes(f"P6\n{w} {h}\n255\n".encode() + rgb)
    camera = work / "camera.mp4"
    ffmpeg("-loop", "1", "-framerate", str(FPS), "-i", still, "-t", str(duration),
           "-vf", "eq=brightness='0.014*sin(t*1.3)':eval=frame",
           "-c:v", "libx264", "-threads", "1", "-pix_fmt", "yuv420p", camera)
    if matte:
        mask = work / "silhouette.pgm"
        mask.write_bytes(f"P5\n{w} {h}\n255\n".encode() + alpha)
        ffmpeg("-loop", "1", "-framerate", str(FPS), "-i", mask, "-t", "4",
               "-c:v", "ffv1", "-threads", "1", "-pix_fmt", "gray", work / "silhouette.mkv")
    return camera


def title_items(row, start, end, width, height):
    # Match the motion kit's optical left edge, title/body roles, and rhythm.
    # Native text transforms and type sizes use the 1080-height design space.
    unit = 1080 / height
    portrait = width < height
    left = 60 if portrait else 108
    pad_x, pad_y, gap = PLATE_INLINE, PLATE_BLOCK, PLATE_GAP

    def text(suffix, content, size, x, y, measure, weight, color, delay=0, **style):
        return element("text", id=f"{row.id}-{suffix}", start=start + delay, end=end, textContent=content,
                       fontFamily="Inter", fontSize=size * unit, fontWeight=weight, color=color,
                       lineHeight=1.15, textAlign="left", backgroundPadding=0,
                       textLayout={"mode": "paragraph", "width": measure * unit},
                       transform={"x": (x + measure / 2 - width / 2) * unit,
                                  "y": (y - height / 2) * unit, "scale": 1, "rotation": 0},
                       textAnimation={"preset": "rise", "duration": 0.42},
                       textAnimationOut={"preset": "fade", "duration": 0.30}, **style)

    def panel(suffix, x, top, w, h, color="#191a1d", opacity=0.96, radius=12):
        # The blank line sets the plate height; the paragraph sets its width.
        return text(suffix, "\u00a0", h / 1.15, x, top + h / 2, w, 400, "#f7f4ef",
                    backgroundColor=color, backgroundOpacity=opacity, borderRadius=radius * unit)

    if row.kind == "title":
        size = 88 if portrait else 108
        deck_size = 46 if portrait else 44
        # Measure these fixed lines in Inter at the sizes and tracking below.
        content = math.ceil(max(size * 8.28, deck_size * 17.08))
        top = 336 if portrait else 168
        rule_top = top + pad_y
        title_top = rule_top + 13
        title_y = title_top + size * 0.38
        deck_top = title_top + size * 0.88 + gap
        deck_y = deck_top + deck_size * 0.35
        h = math.ceil(deck_top + deck_size * 0.78 + pad_y - top)
        x = left + pad_x
        return ([
            text("headline", "Platform Changes", size, x, title_y, content, 600, "#f7f4ef",
                 letterSpacing=-0.032 * size * unit),
            text("deck", "A new timetable for the Harbor Line", deck_size,
                 x, deck_y, content, 500, "#c4cad2", delay=0.09),
            panel("cue", x, rule_top, 68, 5, "#efb268", 1, 2),
        ], panel("scrim", left, top, content + 2 * pad_x, h))
    # Anchor the name card to the inset, below its face in each aspect.
    left = round(width * (0.195 - 0.14 if portrait else 0.65))
    top = round(height * (0.47 if portrait else 0.843)) + gap
    name_size = 64 if portrait else 56
    role_size = 56 if portrait else 42
    content = 372 if portrait else 449
    name_y = top + pad_y + name_size * 0.38
    role_top = top + pad_y + name_size * 0.79 + gap
    role_y = role_top + role_size * 0.38
    line_step = role_size * 1.0
    roles = ("Night service", "planner") if portrait else ("Night service planner",)
    h = math.ceil(role_top + role_size * 0.8 + (len(roles) - 1) * line_step + pad_y - top)
    return ([
        text("name", "Maya Chen", name_size, left + pad_x, name_y, content, 600, "#f7f4ef"),
        *(text(f"role-{i}", role, role_size, left + pad_x, role_y + i * line_step, content, 500, "#efb268")
          for i, role in enumerate(roles)),
    ], panel("scrim", left, top, content + 2 * pad_x, h))


def build(work, aspect, width, height, rows, plastic, ffmpeg):
    work.mkdir()
    project = work / "graphics.plastic"
    template_dir = work / "params"
    template_dir.mkdir()
    use_matte = any(row.data.get("preset") in OCCLUSION for row in rows)
    camera = synthetic_camera(work, width, height, max(row.duration for row in rows) + 1, use_matte, ffmpeg)
    plastic("project", "create", "Graphics review fixture", "--out", project)
    plastic("media", "add", project, camera, "--id", "camera-plate", "--no-proxy")
    if use_matte:
        plastic("media", "add", project, work / "silhouette.mkv", "--id", "camera-silhouette", "--no-proxy")

    layouts, texts, scrims, captions, cutouts, camera_items, insets = [], [], [], [], [], [], []
    placements = []
    start = 0
    for row in rows:
        end = start + row.duration
        placements.append((row, start))
        clip = {"start": start, "end": end, "src": "camera-plate", "muted": True}
        camera_id = f"camera-{row.id}"
        camera_items.append(element("clip", id=camera_id, **clip))
        if row.kind in ("title", "lower-third"):
            overlay, scrim = title_items(row, start, end, width, height)
            texts.extend(overlay)
            scrims.append(scrim)
        if row.kind == "lower-third":
            inset = {**clip, "in": 0.5}
            if width < height:
                # The upper-left lane clears the portrait plate's face.
                inset["transform"] = {"x": -width * 0.305 * 1080 / height, "y": -0.17 * 1080, "scale": 0.28}
                inset["borderRadius"] = 12
            else:
                layouts.append(element("adjustment", id="speaker-layout", start=max(0, start - 0.25), end=end,
                                       adjustmentKind="layout", layoutPresetId="pip-bottom-right",
                                       layoutSlots=[{"slotIndex": 0, "trackId": "camera"},
                                                    {"slotIndex": 1, "trackId": "inset"}]))
            insets.append(element("clip", id="speaker-inset", **inset))
        if row.kind == "caption":
            preset = row.data["preset"]
            style = {"captionPresetId": row.source}
            if preset in OCCLUSION:
                style["captionComposition"] = {"mode": "behind-subject", "fallback": "front"}
                cutouts.append(element("clip", id=f"cutout-{row.id}", **clip, plastic={"look": {
                    "matte": {"media": "camera-silhouette", "first": 0},
                    "matte_binding": {"clip": camera_id, "from": 0, "to": row.duration * FLICKS_PER_SECOND},
                }}))
            words = [{"word": word, "start": round(start + a, 3), "end": round(start + b, 3)}
                     for word, a, b in CAPTION_WORDS]
            captions.append(element("caption", id=row.id, name=row.name, start=start, end=start + 3.65,
                                    captionText=" ".join(word["word"] for word in words),
                                    captionWordTimings=words, **style))
        # A short gap keeps adjacent graphics from supplying the last frame.
        start = end + 1

    source = work / "fixture.tsx"
    tracks = (
        track("layouts", "Camera layout", "layout", layouts),
        track("graphics", "Motion graphics", "video", []),
        track("titles", "Titles", "video", texts),
        track("scrims", "Title backings", "video", scrims),
        track("cutouts", "Synthetic subject cutouts", "video", cutouts),
        track("captions", "Captions", "caption", captions),
        track("inset", "Camera inset", "video", insets),
        track("camera", "Generated camera plate", "video", camera_items),
    )
    source.write_text(f'<timeline aspect="{aspect}">\n' + "\n".join(tracks) + "\n</timeline>\n")
    check = plastic("source", "check", project, source)
    if not check.get("ok"):
        raise ValueError(f"Fixture timeline check failed: {check}")
    applied = plastic("source", "apply", project, source)
    if not applied.get("applied"):
        raise ValueError(f"Fixture timeline was not applied: {applied}")
    for row, start in placements:
        if row.kind == "template":
            params = template_dir / f"{row.id}.json"
            params.write_text(json.dumps(row.data))
            plastic("motion", "new", row.source, project, "--params-json", params, "--at", str(start),
                    "--duration", str(row.duration), "--track", "graphics")
    saved = plastic("source", "print", project)["project"]
    canvas = saved["canvas"]
    if (canvas["width"], canvas["height"], canvas["fps"]) != (width, height, FPS):
        raise ValueError(f"Unexpected project canvas: {canvas}")
    return project, placements, saved


def sample_project(project, placements, saved, draw):
    """Bake only requested code samples; leave all native timeline layers intact."""
    frame_ticks = FLICKS_PER_SECOND // FPS
    track = next(track for track in saved["tracks"] if track["id"] == "graphics")
    items = {item["start"]: item for item in track["items"]}
    chart_source = (FIXTURE / "chart.tsx").read_text()
    canvas = saved["canvas"]
    samples = project.parent / "samples.plastic"
    samples.mkdir()
    frames, gaps = [], {}
    for row, start in placements:
        if row.kind not in ("template", "chart", "example"):
            continue
        first = start * FLICKS_PER_SECOND
        if row.kind == "template":
            item = items[first]
            media = saved["media"][item["media"]]
        else:
            # All of these requested frames are drawn by the real code renderer
            # below. Applying them as code first would draw previews twice.
            source = chart_source.replace("__CHART__", row.id) if row.kind == "chart" else WHO.read_text()
            media = {"source": source, "width": canvas["width"], "height": canvas["height"], "assets": []}
            item = {"start": first, "name": row.name, "src_in": 0,
                    "look": {"transform": {"x": 0, "y": 0, "scale": 1, "rotation": 0}}}
        try:
            drawn = draw(samples, row, media, item["src_in"])
        except (OSError, ValueError) as error:
            gaps[row.id] = str(error)
            continue
        for sample, path in zip(row.samples, drawn, strict=True):
            id = f"review-{row.id}-{sample}"
            first = item["start"] + sample * frame_ticks
            saved["media"][id] = {
                "name": path.name, "path": path.name, "type": "image",
                "width": media["width"], "height": media["height"],
            }
            frames.append({
                "id": id, "name": item["name"], "start": first,
                "end": first + frame_ticks, "type": "image", "media": id, "look": item["look"],
            })
    track["items"] = frames
    # This is a disposable snapshot, without a writer/history or source round-trip.
    # Native source application already validated the unbaked fixture.
    envelope = json.loads((project / "project.json").read_text())
    envelope["project"] = saved
    (samples / "project.json").write_text(json.dumps(envelope))
    return samples, gaps
