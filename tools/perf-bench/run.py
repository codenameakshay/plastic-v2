#!/usr/bin/env python3
"""Speed benchmark: export, proxy build and editor playback on real projects.

    python3 tools/perf-bench/run.py --reel REEL.plastic --talk TALK.plastic [--runs 3] [--only export,proxy,playback]

Each fixture is copied to a scratch folder first (media is cloned, never written).
Prints one JSON object. Every number is the median of --runs; `runs` keeps the raw samples.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
BIN = ROOT / "target/release"


def copy_fixture(src, scratch):
    out = scratch / src.name.replace(" ", "-")
    out.mkdir()
    for name in ("project.json", "timeline.tsx", "transcript.json"):
        if (src / name).exists():
            shutil.copy2(src / name, out / name)
    if (src / "media").exists():
        subprocess.run(["cp", "-Rc", src / "media", out / "media"], check=True)
    return out


def load():
    return float(subprocess.check_output(["sysctl", "-n", "vm.loadavg"], text=True).split()[1])


def export(project, out, extra):
    started = time.monotonic()
    done = subprocess.run([BIN / "plastic", "render", project, "-o", out, "--no-mattes", "--json", *extra],
                          capture_output=True, text=True)
    if done.returncode:
        raise RuntimeError(done.stderr[-2000:])
    stats = json.loads(done.stdout.strip().splitlines()[-1])["stats"]
    probe = subprocess.check_output(["ffprobe", "-v", "error", "-count_packets", "-select_streams", "v:0",
                                     "-show_entries", "stream=nb_read_packets", "-of", "csv=p=0", out], text=True)
    assert int(probe.strip().strip(",")) == stats["frames"], "encoded frame count differs from the export report"
    return {"frames": stats["frames"], "wall_s": time.monotonic() - started, "fps": stats["frames"] / (time.monotonic() - started)}


def proxy(project, media):
    started = time.monotonic()
    done = subprocess.run([BIN / "plastic", "media", "proxy", project, media, "--force", "--json"],
                          capture_output=True, text=True)
    if done.returncode:
        raise RuntimeError(done.stderr[-2000:])
    wall = time.monotonic() - started
    path = json.loads(done.stdout.strip().splitlines()[-1])["media"][0]["proxy_status"]["path"]
    frames = int(subprocess.check_output(["ffprobe", "-v", "error", "-count_packets", "-select_streams", "v:0",
                                          "-show_entries", "stream=nb_read_packets", "-of", "csv=p=0", path],
                                         text=True).strip().strip(","))
    return {"frames": frames, "wall_s": wall, "fps": frames / wall}


def playback(project, at):
    done = subprocess.run([BIN / "plastic-preview", project, "--bench", "--at", str(at), "--seconds", "10", "--warm"],
                          capture_output=True, text=True, timeout=180)
    if done.returncode:
        raise RuntimeError(done.stderr[-2000:])
    report = json.loads(done.stdout.strip().splitlines()[-1])
    return {"frames": report["frames"], "skipped": report["skipped_periods"], "seek_p50_ms": report["seek_ms"]["p50"],
            "seek_p95_ms": report["seek_ms"]["p95"], "start_ms": report["playback_start_latency_ms"],
            "av_skew_max_ms": report["av_skew_ms"]["max"]}


def median(samples):
    return {key: statistics.median(sample[key] for sample in samples) for key in samples[0]} | {"runs": samples}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reel", required=True, type=Path)
    parser.add_argument("--talk", required=True, type=Path)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--only", default="export,proxy,playback")
    parser.add_argument("--reel-media", default="source")
    args = parser.parse_args()
    only = set(args.only.split(","))
    result = {"load_before": load(), "errors": 0}
    with tempfile.TemporaryDirectory(prefix="plastic-perf-") as tmp:
        scratch = Path(tmp)
        env_cache = scratch / "code-cache"
        os.environ.setdefault("PLASTIC_CODE_CACHE", str(env_cache))
        reel, talk = copy_fixture(args.reel, scratch), copy_fixture(args.talk, scratch)
        out = scratch / "out.mp4"
        cases = []
        if "export" in only:
            cases += [("export_reel", lambda: export(reel, out, [])),
                      ("export_talk_cold", None),
                      ("export_talk_warm", lambda: export(talk, out, ["--from", "60", "--to", "180"]))]
        if "proxy" in only:
            cases.append(("proxy_reel", lambda: proxy(reel, args.reel_media)))
        if "playback" in only:
            cases.append(("playback_reel", lambda: playback(reel, 10)))
        for name, run in cases:
            try:
                if run is None:
                    shutil.rmtree(env_cache, ignore_errors=True)
                    result[name] = median([export(talk, out, ["--from", "60", "--to", "180"])])
                else:
                    result[name] = median([run() for _ in range(args.runs)])
            except Exception as error:  # report every case; one failure must not hide the rest
                result["errors"] += 1
                result[name] = {"error": str(error)}
    result["load_after"] = load()
    print(json.dumps(result, indent=2))
    return 1 if result["errors"] else 0


if __name__ == "__main__":
    raise SystemExit(main())
