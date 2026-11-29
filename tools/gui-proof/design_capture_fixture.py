"""Make a synthetic coastal edit with the Plastic CLI and FFmpeg."""

import json
import math

import run as proof

TICKS = 705600000


def cli(*args):
    return proof.run(proof.BIN / "plastic", *args, timeout=60)


def ffmpeg(*args):
    return proof.run("ffmpeg", "-nostdin", "-v", "error", *args, timeout=60)


def landscape(path, phase, sky, horizon, water, foreground):
    width, height = 640, 360
    pixels = bytearray()
    ridge = [165 + 18 * math.sin(x / 95 + phase) + 13 * math.sin(x / 45 + phase)
             for x in range(width)]
    shore = [273 + 26 * math.sin(x / 150 + phase) + 12 * math.cos(x / 56) for x in range(width)]
    for y in range(height):
        blend = min(y / 190, 1)
        for x in range(width):
            glow = math.hypot((x - 460 + phase * 75), y - 105)
            if glow < 26:
                a, b, f = (245, 202, 139), horizon, glow / 105
            elif y < ridge[x]:
                a, b, f = sky, horizon, blend
            elif y < shore[x]:
                ripple = 0.09 * math.sin(y * .65 + x * .017)
                a, b, f = water, horizon, 0.12 + ripple + (y - 160) / 800
            else:
                a, b, f = foreground, water, (y - shore[x]) / 250
            pixels.extend(round(p * (1 - f) + q * f) for p, q in zip(a, b))
    path.write_bytes(f"P6\n{width} {height}\n255\n".encode() + pixels)


def clip(ident, name, kind, start, end, **fields):
    return {"id": ident, "name": name, "type": kind, "start": round(start * TICKS),
            "end": round(end * TICKS), **fields}


def caption(ident, start, end, text):
    tokens = text.split()
    step = (end - start) * TICKS / len(tokens)
    words = [{"text": word, "start": round(n * step), "end": round((n + 1) * step)}
             for n, word in enumerate(tokens)]
    return clip(ident, text, "caption", start, end, text=text, words=words, style={
        "preset": "classic", "position": "bottom", "highlight": "#FFE2A3",
        "segments": [{"text": text, "start": 0, "end": round((end - start) * TICKS),
                      "words": words}],
    })


def build(scratch):
    sources = scratch / "sources"
    sources.mkdir()
    project = proof.OUT / proof.PROJECT_NAME
    cli("project", "create", "Coastline", "--out", project)
    (proof.OUT / "empty").mkdir()
    shots = [
        ("shot-a", "Estuary at dawn", (26, 70, 93), (220, 158, 113), (31, 87, 102), (21, 53, 62)),
        ("shot-b", "Harbor crossing", (32, 78, 107), (142, 209, 181), (35, 111, 117), (27, 58, 67)),
        ("shot-c", "Headland at dusk", (65, 45, 91), (238, 162, 119), (86, 67, 100), (38, 39, 68)),
    ]
    for phase, (ident, name, *palette) in enumerate(shots):
        ppm = sources / f"{ident}.ppm"
        landscape(ppm, phase, *palette)
        path = sources / f"{name}.mp4"
        ffmpeg("-i", ppm, "-vf", "zoompan=z=1+on/2000:d=192:s=640x360:fps=24",
               "-frames:v", "192", "-c:v", "libx264", "-threads", "2", "-pix_fmt", "yuv420p", path)
        cli("media", "add", project, path, "--id", ident, "--copy", "--no-proxy")
    audio = sources / "Low tide ambience.wav"
    ffmpeg("-f", "lavfi", "-i", "aevalsrc=0.16*sin(2*PI*165*t)*(0.6+0.4*sin(2*PI*0.33*t)):s=48000:d=22",
           "-c:a", "pcm_s16le", audio)
    graphic = sources / "Compass mark.png"
    ffmpeg("-f", "lavfi", "-i", "color=c=0x173642:s=160x112",
           "-vf", "drawbox=x=18:y=18:w=124:h=76:color=0xF9D49C:t=2,"
           "drawbox=x=78:y=26:w=4:h=60:color=0xF9D49C:t=fill,"
           "drawbox=x=46:y=54:w=68:h=4:color=0xF9D49C:t=fill",
           "-frames:v", "1", "-threads", "1", graphic)
    for ident, path in (("ambience", audio), ("compass", graphic)):
        cli("media", "add", project, path, "--id", ident, "--copy", "--no-proxy")

    def look(x=0, y=0, scale=1):
        return {"transform": {"x": x, "y": y, "scale": scale, "rotation": 0}}

    groups = [
        ("captions", "Captions", "caption", [
            caption("opening-line", 2, 5, "The coast wakes slowly."),
            caption("harbor-line", 8, 12, "Past the harbor, the water turns green."),
            caption("closing-line", 15, 19, "By dusk, the tide has turned."),
        ]),
        ("graphics", "Graphics", "video", [
            clip("coast-title", "Coastline · Opening title", "text", 0.8, 5.5,
                 text="COASTLINE", style={"font_size": 128, "font_weight": 700,
                                         "letter_spacing": 7, "color": "#FFF8E7"},
                 look=look(y=-.15)),
            clip("compass-graphic", "Compass mark", "image", 8.5, 12, media="compass",
                 look=look(x=.32, y=-.24, scale=.16)),
        ]),
        ("picture", "Picture", "video", [
            clip(f"{ident}-clip", name, "video", n * 7, n * 7 + 6.5, media=ident,
                 src_in=0, look=look())
            for n, (ident, name, *_) in enumerate(shots)
        ]),
        ("sound", "Sound bed", "audio", [
            clip("sound-clip", "Low tide ambience", "audio", .25, 20.5, media="ambience",
                 src_in=0, gain={"volume": 68, "fade_in": round(.4 * TICKS),
                                 "fade_out": round(1.2 * TICKS)}),
        ]),
    ]
    operations = []
    default_lanes = {track["kind"]: track["id"] for track in
                     json.loads((project / "project.json").read_text())["project"]["tracks"]}
    for index, (ident, name, kind, items) in enumerate(groups):
        if ident in {"captions", "picture"} and kind in default_lanes:
            ident = default_lanes[kind]
            operations.append({"op": "set_track", "track": ident, "name": name, "index": index})
        else:
            operations.append({"op": "add_track", "id": ident, "name": name, "kind": kind, "index": index})
        operations.extend({"op": "insert", "track": ident, "item": item} for item in items)
    seed = scratch / "seed.json"
    seed.write_text(json.dumps(operations))
    cli("edit", project, "--ops", seed)
    return project
