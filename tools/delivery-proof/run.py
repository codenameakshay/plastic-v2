#!/usr/bin/env python3
"""Delivery proof: exports a flash-and-beep sync clip in every codec and checks frames, duration and A/V sync, then
times a graphics-heavy range of a real project. Usage: python3 tools/delivery-proof/run.py [project-to-copy] [empty_out_dir]

Every second the source shows a white flash (2 frames) and plays a 1 kHz beep (50 ms) at the same instant. In each
export the script finds every flash (video) and every beep onset (audio) and reports their offset; it passes when every
offset is within one frame. Writes report.json; exits 1 on any failure.
"""
import json, math, pathlib, shutil, struct, subprocess, sys, time

ROOT = pathlib.Path(__file__).resolve().parents[2]
PLASTIC = ROOT / "target" / "release" / "plastic"
REAL = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else None
OUT = pathlib.Path(sys.argv[2] if len(sys.argv) > 2 else "/tmp/plastic-delivery-proof")
SECONDS, FPS, RATE = 20, 30, 48000


def validate_output_path(out, protected=()):
    """Reject output roots that overlap protected input projects in either direction."""
    out = pathlib.Path(out).expanduser().resolve()
    for path in protected:
        if path is None:
            continue
        protected_path = pathlib.Path(path).expanduser().resolve()
        if out == protected_path or out in protected_path.parents or protected_path in out.parents:
            raise ValueError(f"output directory {out} overlaps protected input {protected_path}")
    return out


def prepare_output_dir(out, protected=()):
    out = validate_output_path(out, protected)
    out.mkdir(parents=True, exist_ok=True)
    if any(out.iterdir()):
        raise ValueError(f"output directory {out} must be empty; existing files are preserved")
    return out


def sh(*args):
    r = subprocess.run([str(a) for a in args], capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError(f"{args[0]} failed: {r.stderr.strip()[-400:]}")
    return r.stdout


def flashes(path):
    """Times of frames whose mean luma jumps above half (flash onsets), from the decoded video."""
    raw = subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-i", str(path), "-map", "0:v:0", "-vf", "scale=16:16,format=gray", "-f", "rawvideo", "-"], capture_output=True, check=True).stdout
    probe = json.loads(sh("ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "frame=pts_time", "-of", "json", path))
    times = [float(f["pts_time"]) for f in probe["frames"]]
    lit = [sum(raw[i * 256:(i + 1) * 256]) / 256 > 128 for i in range(len(raw) // 256)]
    return [times[i] for i in range(len(lit)) if lit[i] and (i == 0 or not lit[i - 1])], len(lit)


def beeps(path):
    """Onset times of the beeps: first sample above 0.1 after at least 0.5 s of quiet."""
    raw = subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-i", str(path), "-map", "0:a:0", "-ac", "1", "-ar", str(RATE), "-f", "f32le", "-"], capture_output=True, check=True).stdout
    samples = struct.unpack(f"<{len(raw) // 4}f", raw)
    out, quiet = [], RATE
    for i, s in enumerate(samples):
        if abs(s) > 0.1:
            if quiet >= RATE // 2:
                out.append(i / RATE)
            quiet = 0
        else:
            quiet += 1
    return out


def sync_report(path):
    f, frames = flashes(path)
    b = beeps(path)
    # Signals are generated one-for-one and in timeline order. Nearest-neighbour matching
    # can hide missing/extra events by pairing multiple flashes with one beep.
    pairs = list(zip(f, b))
    skews = [(bt - ft) * 1000 for ft, bt in pairs]
    dur = json.loads(sh("ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "json", path))["format"]["duration"]
    third = max(1, len(skews) // 3)
    return {
        "frames": frames,
        "duration": round(float(dur), 3),
        "flashes": len(f),
        "beeps": len(b),
        "skew_ms": {"start": skews[:third], "middle": skews[third:2 * third], "end": skews[2 * third:]},
        "max_abs_skew_ms": max((abs(s) for s in skews), default=None),
    }


def sync_pass(report, fps, seconds=SECONDS):
    frame_ms = 1000 / fps
    measured = report["skew_ms"]["start"] + report["skew_ms"]["middle"] + report["skew_ms"]["end"]
    return (
        report["frames"] == seconds * fps
        and abs(report["duration"] - seconds) < 0.05
        and report["flashes"] == seconds
        and report["beeps"] == seconds
        and len(measured) == seconds
        and report["max_abs_skew_ms"] is not None
        and report["max_abs_skew_ms"] <= frame_ms + 1e-9
    )


def graphics_window(project, maximum=60.0):
    flicks = 705600000
    spans = [(i["start"] / flicks, i["end"] / flicks)
             for track in project["tracks"] for i in track["items"] if i.get("type") == "code"]
    total_end = max((i["end"] / flicks for track in project["tracks"] for i in track["items"]), default=0.0)
    if total_end <= 0:
        raise ValueError("project has no positive timeline duration")
    duration = min(maximum, total_end)
    last_start = total_end - duration
    # Coverage is piecewise linear in the window start. Its slope only changes at
    # each code span edge and at that edge shifted by the window duration.
    starts = [0.0, last_start]
    for begin, end in spans:
        starts.extend((begin, end, begin - duration, end - duration))
    starts = sorted({min(last_start, max(0.0, start)) for start in starts})
    coverage = lambda start: sum(max(0, min(end, start + duration) - max(begin, start)) for begin, end in spans)
    best = max(starts, key=coverage)
    return best, duration, spans


def main():
    try:
        out_root = prepare_output_dir(OUT, (REAL,))
    except ValueError as e:
        print(str(e), file=sys.stderr)
        return 2
    run = out_root
    src = run / "sync.mp4"
    sh("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i", f"color=c=black:s=1280x720:r={FPS}:d={SECONDS}",
       "-f", "lavfi", "-i", f"aevalsrc='if(lt(mod(t\\,1)\\,0.05)\\,0.8*sin(2*PI*1000*t)\\,0)':s={RATE}:d={SECONDS}",
       "-vf", "drawbox=x=0:y=0:w=iw:h=ih:color=white:t=fill:enable='lt(mod(t\\,1)\\,0.066)'",
       "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", src)
    sh(PLASTIC, "new", src, "-o", run / "sync.plastic")
    results, ok = {"source": sync_report(src)}, True
    for codec, ext, extra in [("h264", "mp4", []), ("hevc", "mp4", []), ("pro_res", "mov", []), ("vp9", "webm", []), ("h264", "mp4", ["--size", "960x540", "--fps", "60"])]:
        name = f"{codec}{'-' + '-'.join(extra[1::2]) if extra else ''}.{ext}"
        t0 = time.time()
        sh(PLASTIC, "render", run / "sync.plastic", "-o", run / name, "--codec", codec, *extra)
        r = sync_report(run / name)
        r["seconds"] = round(time.time() - t0, 2)
        fps = int(extra[3]) if extra else FPS
        r["expected_frames"] = SECONDS * fps
        r["pass"] = sync_pass(r, fps)
        ok &= r["pass"]
        results[name] = r
        print(("PASS " if r["pass"] else "FAIL ") + f"{name}: {r['frames']} frames, {r['duration']} s, max skew {round(r['max_abs_skew_ms'], 1) if r['max_abs_skew_ms'] is not None else None} ms, {r['seconds']} s")
    if REAL:
        # The 60 s window of the real project with the most code-graphic coverage.
        copy = run / "real.plastic"
        shutil.copytree(REAL, copy, ignore=shutil.ignore_patterns(".plastic", ".revs"))
        p = json.loads((copy / "project.json").read_text())["project"]
        best, window, spans = graphics_window(p)
        t0 = time.time()
        rss = subprocess.run(["/usr/bin/time", "-l", str(PLASTIC), "render", str(copy), "--from", str(best), "--to", str(best + window), "-o", str(run / "graphics.mp4")], capture_output=True, text=True)
        peak = next((int(l.split()[0]) for l in rss.stderr.splitlines() if "maximum resident set size" in l), 0)
        probe = json.loads(sh("ffprobe", "-v", "error", "-count_frames", "-show_entries", "stream=codec_type,nb_read_frames:format=duration", "-of", "json", run / "graphics.mp4"))
        v = next(s for s in probe["streams"] if s["codec_type"] == "video")
        g = {"range": [best, best + window], "graphics_seconds_in_range": round(sum(max(0, min(e, best + window) - max(s, best)) for s, e in spans), 1), "frames": int(v["nb_read_frames"]), "expected_frames": math.ceil(window * p["canvas"]["fps"]), "duration": float(probe["format"]["duration"]), "seconds": round(time.time() - t0, 1), "peak_rss_mb": round(peak / 1e6), "exit": rss.returncode}
        g["pass"] = rss.returncode == 0 and g["frames"] == g["expected_frames"] and abs(g["duration"] - window) < 0.1
        ok &= g["pass"]
        results["graphics_heavy"] = g
        print(("PASS " if g["pass"] else "FAIL ") + f"graphics-heavy {g['range']}: {g['frames']}/{g['expected_frames']} frames, {g['seconds']} s wall, {g['peak_rss_mb']} MB peak")
    load = subprocess.run(["uptime"], capture_output=True, text=True).stdout.strip()
    results["machine_load"] = load
    (run / "report.json").write_text(json.dumps(results, indent=2))
    print(f"load: {load}\nreport: {run / 'report.json'}")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
