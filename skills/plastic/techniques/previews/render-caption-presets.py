#!/usr/bin/env python3
"""Render the caption gallery with a synthetic project and fixed word timings."""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
GALLERY = HERE / "caption-presets.jpg"
PRESETS = (
    "classic", "subtitle", "bold", "word-pop",
    "spotlight", "rapid-reveal", "stacked-emphasis", "Cascade",
    "butter-serif", "pulse-cut", "beast-mode", "minimal-modern",
    "landmark", "margin-type", "poster-stack", "soft-script",
    "chrome-italic", "scrapbook-cutout", "marker-circle", "neo-brutal",
    "hero-world-wall", "behind-subject",
)


def render(cli, work):
    env = {**os.environ, "PLASTIC_CODE_CACHE": str(work / "cache")}
    for key, name in (("HOME", "home"), ("TMPDIR", "tmp"), ("PLASTIC_LIBRARY", "library")):
        (work / name).mkdir()
        env[key] = str(work / name)

    def run(*args):
        return subprocess.check_output(args, text=True, cwd=work, env=env)

    run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
        f"color=c=0x24292e:s=1280x720:r=24:d={len(PRESETS) + 1}",
        "-c:v", "libx264", "-threads", "1", "-pix_fmt", "yuv420p", "plate.mp4")
    project = "gallery.plastic"
    run(cli, "new", "plate.mp4", "-o", project)
    (work / project / "transcript.json").write_text(json.dumps([
        {"text": "Make", "start": 0.0, "end": 0.25},
        {"text": "each", "start": 0.25, "end": 0.5},
        {"text": "word", "start": 0.5, "end": 0.75},
        {"text": "count", "start": 0.75, "end": 1.0},
    ]))

    source = run(cli, "source", "print", project, "--tsx")
    revision = re.search(r"^// plastic:rev (\w+)$", source, re.M)[1]
    captions, labels, times = [], [], []
    for index, preset in enumerate(PRESETS):
        result = json.loads(run(cli, "audio", "captions", project, "--words", "4",
                                "--preset", preset + "-v2", "--json"))
        item, = re.findall(r"<caption\b.*?/>", result["source"], re.S)
        item = re.sub(r'id="[^"]+"', f'id="card-{index}"', item, count=1)
        item = re.sub(r"\bstart=\{[^}]+\}", f"start={{{index}}}", item, count=1)
        item = re.sub(r"\bend=\{[^}]+\}", f"end={{{index + 1}}}", item, count=1)
        timing = re.search(r"captionWordTimings=\{(\[.*?\])\}", item, re.S)
        words = json.loads(timing[1])
        for word in words:
            word["start"] += index
            word["end"] += index
        item = item[:timing.start(1)] + json.dumps(words) + item[timing.end(1):]
        captions.append(item)
        labels.append(
            f'<text id="label-{index}" textContent="{preset}" start={{{index}}} end={{{index + 1}}} '
            'fontSize={54} color="#f7f4ef" transform={{x: 0, y: -445, scale: 1, rotation: 0}} />'
        )
        times.append(str(index + 0.625))

    # The swatches show type on a neutral plate. They do not claim matte coverage.
    source, count = re.subn(
        r'(    <track id="Captions"[^>]*>)\s*(</track>)',
        lambda m: '\n'.join(['    <track id="GalleryLabels" kind="video" name="Labels">',
                             *labels, '    </track>', m[1], *captions, '    ' + m[2]]),
        source,
    )
    assert count == 1, "expected the empty Captions track from plastic new"
    (work / "gallery.tsx").write_text(source)
    run(cli, "source", "apply", project, "gallery.tsx", "--expect-rev", revision)
    sheet = work / GALLERY.name
    report = json.loads(run(cli, "look", project, "--at", ",".join(times), "--width", "480",
                            "--out", "frames", "--json"))
    frames = [row["frame"] for row in report["frames"]]
    assert len(frames) == len(PRESETS)
    (work / "frames.txt").write_text("".join(f"file '{frame}'\nduration 0.04\n" for frame in frames))
    run("ffmpeg", "-nostdin", "-v", "error", "-f", "concat", "-i", "frames.txt",
        "-vf", f"tile=4x{(len(frames) + 3) // 4}:margin=12:padding=8:color=0x191a1d",
        "-frames:v", "1", "-q:v", "2", "-update", "1", sheet)
    return sheet


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--plastic", type=Path, default=ROOT / "target/release/plastic")
    parser.add_argument("--check", action="store_true", help="compare a new render with the committed JPEG")
    args = parser.parse_args()
    scratch = ROOT / ".local/tmp-verify"
    scratch.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="caption-gallery-", dir=scratch) as tmp:
        sheet = render(args.plastic.resolve(), Path(tmp))
        if args.check:
            if sheet.read_bytes() != GALLERY.read_bytes():
                parser.exit(1, "caption-presets.jpg differs from the fresh plastic look render\n")
            print(f"{GALLERY.name} matches the fresh render ({len(PRESETS)} presets)")
        else:
            shutil.copyfile(sheet, GALLERY)


if __name__ == "__main__":
    main()
