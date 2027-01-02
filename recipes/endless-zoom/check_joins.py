#!/usr/bin/env python3
"""Measure frame-to-frame visual discontinuity after compensating for uniform zoom.
Reports the worst 5 jumps and any near-static stalls in an exported endless-zoom video.

Usage: python3 check_joins.py video.mp4 [--fps 30] [--width 216] [--top 5]
"""
import argparse, shutil, subprocess, sys, tempfile
from pathlib import Path

try:
    from PIL import Image, ImageChops, ImageStat
except ImportError:
    sys.exit("Pillow is required: python3 -m pip install pillow")


def best_zoom_mad(prev: Image.Image, curr: Image.Image, scales=(1.0, 1.015, 1.03, 1.045, 1.06, 1.08)):
    w, h = prev.size
    best = 999.0
    best_s = 1.0
    for s in scales:
        if s == 1.0:
            warped = prev
        else:
            cw, ch = w / s, h / s
            x0, y0 = (w - cw) * 0.5, (h - ch) * 0.5
            warped = prev.crop((x0, y0, x0 + cw, y0 + ch)).resize((w, h), Image.Resampling.BILINEAR)
        diff = ImageChops.difference(warped.crop((4, 4, w - 4, h - 4)), curr.crop((4, 4, w - 4, h - 4)))
        mad = sum(ImageStat.Stat(diff).mean) / 3.0
        if mad < best:
            best, best_s = mad, s
    return best, best_s


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("video")
    ap.add_argument("--fps", type=float, default=30.0)
    ap.add_argument("--width", type=int, default=216)
    ap.add_argument("--top", type=int, default=5)
    args = ap.parse_args()
    if not Path(args.video).is_file():
        sys.exit(f"No such video: {args.video}")
    if not shutil.which("ffmpeg"):
        sys.exit("ffmpeg is required on the PATH.")

    with tempfile.TemporaryDirectory() as td:
        done = subprocess.run(
            ["nice", "ffmpeg", "-v", "error", "-i", args.video, "-vf", f"scale={args.width}:-2", f"{td}/f_%04d.png"],
        )
        frames = sorted(Path(td).glob("f_*.png"))
        if done.returncode or len(frames) < 2:
            sys.exit(f"ffmpeg could not read two or more frames from {args.video}")
        rows = []
        prev = Image.open(frames[0]).convert("RGB")
        for i in range(1, len(frames)):
            curr = Image.open(frames[i]).convert("RGB")
            mad, s = best_zoom_mad(prev, curr)
            rows.append((mad, i, i / args.fps, s))
            prev = curr
        rows_sorted = sorted(rows, key=lambda r: r[0], reverse=True)
        mads = [r[0] for r in rows]
        mean_mad = sum(mads) / max(1, len(mads))
        stalls = [(r[2], r[0], r[3]) for r in rows if r[0] < 1.2 and r[3] == 1.0]
        print(f"File: {args.video} | {len(frames)} frames @ {args.fps} fps | mean MAD={mean_mad:.2f}/255 | stalls(<1.2)={len(stalls)}")
        print(f"Worst {args.top} frame-to-frame jumps (after zoom compensation):")
        for mad, idx, t, s in rows_sorted[:args.top]:
            print(f"  frame {idx-1:3d} -> {idx:3d}  (t={t:6.3f}s)  MAD={mad:5.2f}/255  bestZoom={s:.3f}x")
        if stalls:
            print(f"Lowest-motion samples: {', '.join(f'{t:.2f}s({m:.2f})' for t, m, _ in sorted(stalls, key=lambda x: x[1])[:5])}")


if __name__ == "__main__":
    main()
