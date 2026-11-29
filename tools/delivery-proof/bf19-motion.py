#!/usr/bin/env python3
"""Remeasure background motion in a rendered video, without using Plastic's tracker."""

import argparse
import json
import math
import subprocess


def patch(frame, width, x, y, radius):
    return tuple(frame[yy * width + xx]
                 for yy in range(y - radius, y + radius + 1, 2)
                 for xx in range(x - radius, x + radius + 1, 2))


def match(frame, width, point, reference, radius, search):
    x, y = point
    avg = sum(reference) / len(reference)
    ref = [v - avg for v in reference]
    ref_norm = math.sqrt(sum(v * v for v in ref))
    assert ref_norm > 20, f"background patch {point} has little contrast"
    n = len(reference)
    cost = {}
    for dy in range(-search, search + 1):
        for dx in range(-search, search + 1):
            current = patch(frame, width, x + dx, y + dy, radius)
            norm2 = sum(v * v for v in current) - sum(current) ** 2 / n
            cost[dx, dy] = (sum(a * b for a, b in zip(ref, current))
                            / (ref_norm * math.sqrt(norm2))) if norm2 > 0 else -1
    dx, dy = max(cost, key=cost.get)
    peak = cost[dx, dy]
    if not (abs(dx) < search and abs(dy) < search and peak >= 0.75):
        raise ValueError(f"background patch {point} lost: {(dx, dy, peak)}")

    def refine(left, middle, right):
        curvature = left - 2 * middle + right
        return 0.5 * (left - right) / curvature if curvature < -1e-10 else 0.

    return (x + dx + refine(cost[dx - 1, dy], peak, cost[dx + 1, dy]),
            y + dy + refine(cost[dx, dy - 1], peak, cost[dx, dy + 1]), peak)


def similarity(points, observations):
    n = len(points)
    mx, my = (sum(p[axis] for p in points) / n for axis in range(2))
    ux, uy = (sum(p[axis] for p in observations) / n for axis in range(2))
    cosine, sine = 0., 0.
    for (x, y), (u, v, _) in zip(points, observations):
        cosine += (x - mx) * (u - ux) + (y - my) * (v - uy)
        sine += (x - mx) * (v - uy) - (y - my) * (u - ux)
    return ux - mx, uy - my, math.degrees(math.atan2(sine, cosine))


def measure(path, points, radius, search):
    probe = json.loads(subprocess.check_output([
        "ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
        "stream=width,height,avg_frame_rate", "-of", "json", path,
    ], timeout=15))["streams"][0]
    width, height = probe["width"], probe["height"]
    num, den = map(int, probe["avg_frame_rate"].split("/"))
    fps = num / den
    margin = radius + search
    assert all(margin <= x < width - margin and margin <= y < height - margin for x, y in points)
    signal = []
    min_score = 1.
    max_black_edge_fraction = 0.
    with subprocess.Popen(["ffmpeg", "-nostdin", "-v", "error", "-i", path, "-map", "0:v:0",
                           "-an", "-pix_fmt", "gray", "-threads", "1", "-f", "rawvideo", "-"],
                          stdout=subprocess.PIPE) as decoder:
        try:
            first = decoder.stdout.read(width * height)
            assert len(first) == width * height
            refs = [patch(first, width, *p, radius) for p in points]
            frame = first
            while frame:
                assert len(frame) == width * height
                results = [match(frame, width, p, ref, radius, search) for p, ref in zip(points, refs)]
                signal.append(similarity(points, results))
                min_score = min(min_score, *(r[2] for r in results))
                edges = [frame[:width], frame[-width:], frame[::width], frame[width - 1::width]]
                max_black_edge_fraction = max(max_black_edge_fraction,
                                              *(edge.count(0) / len(edge) for edge in edges))
                frame = decoder.stdout.read(width * height)
        except BaseException:
            decoder.kill()
            raise
        assert decoder.wait(timeout=15) == 0
    assert len(signal) >= round(fps)
    window = round(fps / 2)
    residuals = []
    for i, (x, y, r) in enumerate(signal):
        segment = signal[max(0, i - window):i + window + 1]
        avg = [sum(p[k] for p in segment) / len(segment) for k in range(3)]
        residuals.append(((x - avg[0]) ** 2 + (y - avg[1]) ** 2, (r - avg[2]) ** 2))
    rms = [math.sqrt(sum(row[k] for row in residuals) / len(residuals)) for k in range(2)]
    return {"frames": len(signal), "fps": fps, "px_rms": rms[0], "degrees_rms": rms[1],
            "min_patch_correlation": min_score, "max_black_edge_fraction": max_black_edge_fraction}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("video")
    parser.add_argument("--point", action="append", nargs=2, type=int, required=True,
                        metavar=("X", "Y"), help="An unobstructed textured background point in pixels")
    parser.add_argument("--radius", type=int, default=10)
    parser.add_argument("--search", type=int, default=12)
    args = parser.parse_args()
    if len(args.point) < 2 or args.radius < 2 or args.search < 2:
        parser.error("Supply at least two points, and a radius and search of at least two pixels.")
    print(json.dumps(measure(args.video, args.point, args.radius, args.search), indent=2))
