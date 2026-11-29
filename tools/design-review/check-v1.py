"""Render saved v1 captions and all original motion templates; compare fixed frames to main."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
GOLDENS = Path(__file__).with_name("v1-frames.json")
CLI_SOURCES = Path(__file__).with_name("v1-cli-sources.json")
TEMPLATES = ROOT / "tools/code-render/motion/templates"
sys.path.insert(0, str(Path(__file__).with_name("fixture")))
from project import CAPTION_WORDS, FLICKS_PER_SECOND, OCCLUSION, element, synthetic_camera, track

# Include native omission, unknown-ID fallback, and the historical alias.
PRESETS = (
    None, "unknown-v1-fixture", "butter-serif", "landmark", "behind-subject",
    "margin-type", "poster-stack", "soft-script", "chrome-italic", "scrapbook-cutout",
    "marker-circle", "neo-brutal", "hero-world-wall", "Cascade", "rapid-reveal",
    "stacked-emphasis", "word-pop", "pulse-cut", "beast-mode", "minimal-modern",
    "spotlight", "classic", "subtitle", "bold",
)


def run(*args, env=None):
    result = subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True,
                            timeout=180, env=env)
    if result.returncode:
        raise RuntimeError(f"{' '.join(map(str, args))}: {result.stderr.decode(errors='replace')}")
    return result.stdout


def ffmpeg(*args):
    return run("ffmpeg", "-nostdin", "-v", "error", *args)


def digest(frame):
    rgba = ffmpeg("-threads", "1", "-i", frame, "-frames:v", "1",
                  "-threads", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "-")
    if not rgba:
        raise ValueError(f"No pixels decoded from {frame}")
    return hashlib.sha256(rgba).hexdigest()


def native_captions(plastic, work, aspect, width, height):
    work.mkdir()
    project = work / "legacy.plastic"
    camera = synthetic_camera(work, width, height, 4, True, ffmpeg)
    plastic("project", "create", "Legacy caption guard", "--out", project)
    plastic("media", "add", project, camera, "--id", "plate", "--no-proxy")
    plastic("media", "add", project, work / "silhouette.mkv", "--id", "silhouette", "--no-proxy")
    captions, cutouts, clips, at = [], [], [], {}
    for index, preset in enumerate(PRESETS):
        start = index * 4
        id = f"camera-{index}"
        clip = {"start": start, "end": start + 4, "src": "plate", "muted": True}
        clips.append(element("clip", id=id, **clip))
        attrs = {} if preset is None else {"captionPresetId": preset}
        if preset in OCCLUSION:
            attrs["captionComposition"] = {"mode": "behind-subject", "fallback": "front"}
            cutouts.append(element("clip", id=f"cutout-{index}", **clip, plastic={"look": {
                "matte": {"media": "silhouette", "first": 0},
                "matte_binding": {"clip": id, "from": 0, "to": 4 * FLICKS_PER_SECOND},
            }}))
        words = [{"word": word, "start": start + a, "end": start + b} for word, a, b in CAPTION_WORDS]
        captions.append(element("caption", id=f"caption-{index}", start=start, end=start + 3.65,
                                captionText="The night train leaves at six.", captionWordTimings=words, **attrs))
        for offset in (0.165, 2.066, 3.133):
            at[f"{start + offset:.3f}"] = (preset or "(omitted)") + f"@{offset:.3f}"
    source = work / "legacy.tsx"
    source.write_text(f'<timeline aspect="{aspect}">\n'
                      + track("cutouts", "Cutouts", "video", cutouts) + "\n"
                      + track("captions", "Captions", "caption", captions) + "\n"
                      + track("camera", "Camera", "video", clips) + "\n</timeline>")
    applied = plastic("source", "apply", project, source)
    if not applied["applied"]:
        raise ValueError(applied)
    result = {}
    times = list(at)
    for i in range(0, len(times), 18):
        batch = times[i:i + 18]
        samples = plastic("look", project, "--fresh", "--width", "480", "--at", ",".join(batch),
                          "--out", work / f"frames-{i}")
        if samples["rendered_state"] != "saved" or samples["matte_fallbacks"]:
            raise ValueError(f"Unexpected caption render state: {samples}")
        for time, frame in zip(batch, samples["frames"], strict=True):
            if frame["at"] != float(time) or frame["warnings"]:
                raise ValueError(f"Unexpected caption frame: {frame}")
            result[at[time]] = digest(frame["frame"])
    return result


def motion_templates(plastic, work):
    project = work / "legacy-motion.plastic"
    plastic("project", "create", "Legacy motion guard", "--out", project)
    result = {}
    for template in json.loads((TEMPLATES / "catalog.json").read_text()):
        id, duration = template["id"], template["defaultDuration"]
        params = ("--param", "expression=sin(x) + x/4", "--param", "tangentPoint=1.25") if id == "function-plot" else ()
        placement = plastic("motion", "new", id, project, "--at", "1.25", *params)
        saved = plastic("source", "print", project)["project"]
        source = work / f"{id}.tsx"
        source.write_text(saved["media"][placement["media"]]["source"])
        # Match the original m5_frames.json fixture. Bind saved source and pixels
        # so a legacy ID cannot silently start generating a new program.
        checked = plastic("code", "check", source, "--duration", str(duration),
                          "--width", "480", "--height", "270", "--frames", "6", "--out", work / id)
        if not checked["ok"] or checked["painted"] != 6:
            raise ValueError(f"Unexpected motion samples: {checked}")
        samples = [checked["frames"][int(id == "equation-derivation")], checked["frames"][-1]]
        result[id] = {"source": hashlib.sha256(source.read_bytes()).hexdigest(),
                      "frames": [[sample["at"], digest(sample["frame"])] for sample in samples]}
    return result


def compare(actual):
    expected = json.loads(GOLDENS.read_text())
    cli_sources = json.loads(CLI_SOURCES.read_text())
    if cli_sources.keys() != expected["motion"].keys():
        raise ValueError("CLI source goldens must cover all frozen motion templates")
    failures = []
    for group, entries in expected.items():
        got = actual[group]
        for key in sorted(entries.keys() | got.keys()):
            baseline, sample = entries.get(key), got.get(key)
            if group == "motion" and baseline is not None and sample is not None:
                changed = []
                if sample["frames"] != baseline["frames"]:
                    changed.append("pixels")
                if sample["source"] not in (baseline["source"], cli_sources[key]):
                    changed.append("source")
                if changed:
                    failures.append(f"motion: {key} ({', '.join(changed)})")
            elif sample != baseline:
                failures.append(f"{group}: {key}")
    if failures:
        print(f"v1 render regression: {len(failures)} mismatches\n" + "\n".join(failures))
        return 1
    print("Frozen v1 frames match: "
          f"{len(actual['caption-16:9']) + len(actual['caption-9:16'])} caption frames, "
          f"{sum(len(clip['frames']) for clip in actual['motion'].values())} motion frames, "
          f"{len(actual['motion'])} generated TSX sources.")
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", type=Path, default=ROOT / "target/debug/plastic")
    parser.add_argument("--runtime", type=Path, default=ROOT)
    parser.add_argument("--capture", action="store_true", help="print actual hashes for a separate main checkout")
    args = parser.parse_args()
    chrome = os.environ.get("PLASTIC_CHROME")
    if not chrome or not Path(chrome).is_file():
        parser.error("PLASTIC_CHROME must point to the pinned Chromium")
    scratch = ROOT / ".local"
    scratch.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="v1-render-", dir=scratch) as directory:
        work = Path(directory).resolve()
        home = work / "home"
        home.mkdir()
        env = {**os.environ, "HOME": str(home), "TMPDIR": str(work),
               "PLASTIC_HOME": str(args.runtime.resolve()), "PLASTIC_CHROME": chrome,
               "PLASTIC_LIBRARY": str(work / "library"), "PLASTIC_CODE_CACHE": str(work / "cache"),
               "PLASTIC_CODE_WORKERS": "1"}

        def plastic(*command):
            return json.loads(run(args.bin.resolve(), "--json", *command, env=env))

        actual = {
            "caption-16:9": native_captions(plastic, work / "landscape", "16:9", 1920, 1080),
            "caption-9:16": native_captions(plastic, work / "portrait", "9:16", 1080, 1920),
            "motion": motion_templates(plastic, work),
        }
    if args.capture:
        print(json.dumps(actual, indent=2, sort_keys=True))
        return 0
    return compare(actual)


if __name__ == "__main__":
    raise SystemExit(main())
