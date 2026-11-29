#!/usr/bin/env python3
"""Measure mah4 export lag against the original 48 kHz PCM voice."""

import argparse
from array import array
import json
import math
from pathlib import Path
import struct
import subprocess
import sys
import wave

RATE = 48_000
FLICKS_PER_SAMPLE = 14_700
CHECKPOINTS = (2, 30, 600, 1260, 1980, 2520)
WINDOW = 4 * RATE
SEARCH = 2_400
MAX_DRIFT = 0.005
F32_EPSILON = 2**-23


def pcm16(data):
    samples = array("h", data)
    if sys.byteorder != "little":
        samples.byteswap()
    return samples


def probe(path, stream):
    report = subprocess.check_output([
        "ffprobe", "-v", "error", "-select_streams", stream,
        "-show_streams", "-of", "json", path,
    ])
    result, = json.loads(report)["streams"]
    return result


def extract_windows(path, starts):
    """Count decoded PCM frames from zero, with the MP4 edit list applied."""
    audio = probe(path, "a:0")
    video = probe(path, "v:0")
    if audio["codec_name"] != "aac" or int(audio["sample_rate"]) != RATE:
        raise ValueError(f"{path}: expected 48 kHz AAC")
    if audio["start_pts"] != 0 or video["start_pts"] != 0:
        raise ValueError(f"{path}: expected audio and video starting at zero")
    args = [
        "ffmpeg", "-nostdin", "-v", "error", "-xerror", "-i", path,
        "-map", "0:a:0", "-af", f"pan=mono|c0=c0,atrim=end_sample={starts[-1] + WINDOW}",
        "-f", "s16le", "pipe:1",
    ]
    result = []
    with subprocess.Popen(args, stdout=subprocess.PIPE) as decoder:
        position = 0
        for start in starts:
            while position < start:
                skipped = decoder.stdout.read(2 * min(RATE, start - position))
                if not skipped or len(skipped) % 2:
                    raise ValueError(f"{path}: incomplete audio before sample {start}")
                position += len(skipped) // 2
            samples = pcm16(decoder.stdout.read(2 * WINDOW))
            if len(samples) != WINDOW:
                raise ValueError(f"{path}: incomplete audio window at sample {start}")
            result.append(samples)
            position += WINDOW
        # Read to EOF, including ffmpeg's terminal status. Do not turn a
        # successful decode into SIGPIPE by closing after the last window.
        extra = decoder.stdout.read()
        if decoder.wait():
            raise ValueError(f"{path}: ffmpeg decode failed")
        if extra:
            raise ValueError(f"{path}: unexpected audio beyond the last window")
    return result


def sample_ceil(ticks):
    return -(-max(0, ticks) // FLICKS_PER_SAMPLE)


def round_sample(value):
    return math.floor(value + 0.5)


def voice_regions(project, project_dir, voice_path, second, range_export):
    if project["canvas"]["sample_rate"] != RATE:
        raise ValueError("expected a 48 kHz project")
    track, = (track for track in project["tracks"] if track["name"] == "Voice")
    if not track.get("visible", True) or track.get("muted", False):
        raise ValueError("Voice track is not audible")
    start = second * RATE
    for item in track["items"]:
        if item["type"] == "audio":
            media_id, gain = item["media"], item["gain"]
        elif item["type"] == "video" and item.get("audio") is not None:
            media_id, gain = item.get("audio_source") or item["media"], item["audio"]
        else:
            continue
        speed = item.get("speed", {})
        if item.get("hidden", False) or speed.get("reverse", False) or not gain["volume"]:
            continue
        dst_start, dst_end = sample_ceil(item["start"]), sample_ceil(item["end"])
        lo, hi = max(dst_start, start), min(dst_end, start + WINDOW)
        if hi - lo < 2 * SEARCH + RATE // 10:
            continue
        media = project_dir / project["media"][media_id]["path"]
        if not media.samefile(voice_path):
            raise ValueError(f"Voice item {item['id']} does not use the source PCM")
        rate, = struct.unpack("f", struct.pack("f", speed.get("rate", 1)))
        if not math.isfinite(rate) or rate <= 0:
            rate = 1.0
        elapsed = dst_start * FLICKS_PER_SAMPLE - item["start"]
        src_start = max(0, item["src_in"] + round_sample(elapsed * rate)) // FLICKS_PER_SAMPLE
        if range_export and dst_start < start:
            src_start += round_sample((start - dst_start) * rate)
            dst_start = start
        yield lo - start, hi - start, src_start, lo - dst_start, rate


def source_reference(wav, voice, src_start, offset, length, rate):
    if abs(rate - 1.0) > MAX_DRIFT + F32_EPSILON:
        # Pitch-preserving speed changes are not a linear PCM lookup. Anchor
        # the independent time stretch at the source in-point, then trim.
        filters = ["pan=stereo|c0=c0|c1=c0"] if wav.getnchannels() == 1 else []
        sample = src_start + math.floor(offset * rate)
        while rate < 0.5:
            filters.append("atempo=0.5")
            rate /= 0.5
        while rate > 100:
            filters.append("atempo=100")
            rate /= 100
        filters.extend([f"atempo={rate:.6f}",
                        f"atrim=start_sample={offset}:end_sample={offset + length}"])
        data = subprocess.check_output([
            "ffmpeg", "-nostdin", "-v", "error", "-xerror",
            "-ss", f"{src_start / RATE:.9f}", "-i", voice,
            "-af", ",".join(filters), "-ac", "2", "-f", "f32le", "pipe:1",
        ])
        pcm = array("f", data)
        if sys.byteorder != "little":
            pcm.byteswap()
        return sample, [value * 32768 for value in pcm[::2]]

    channels = wav.getnchannels()
    if rate == 1.0:
        wav.setpos(src_start + offset)
        return src_start + offset, pcm16(wav.readframes(length))[::channels]

    first = math.floor(offset * rate)
    count = math.floor((offset + length - 1) * rate) - first + 2
    wav.setpos(src_start + first)
    samples = pcm16(wav.readframes(count))[::channels]
    if len(samples) != count:
        raise ValueError("source ends in the window")
    expected = []
    for i in range(offset, offset + length):
        position = i * rate - first
        index = math.floor(position)
        expected.append(samples[index] + (samples[index + 1] - samples[index]) * (position - index))
    return src_start + first, expected


def correlate(expected, observed, offset, radius=SEARCH):
    """Positive lag means export audio arrives later than the source mapping."""
    # Evaluate every native-rate lag. Stride over time only, to bound the cost.
    stride = max(1, len(expected) // 1_024)
    reference = expected[::stride]
    size = len(reference)
    mean = sum(reference) / size
    centered = [value - mean for value in reference]
    norm = math.sqrt(sum(x * x for x in centered))
    if norm < 10 * math.sqrt(size):
        raise ValueError("source window is quiet")
    scores = []
    for lag in range(-radius, radius + 1):
        base = offset + lag
        shifted = observed[base:base + len(expected):stride]
        energy = sum(x * x for x in shifted) - sum(shifted)**2 / size
        scores.append(sum(x * y for x, y in zip(centered, shifted, strict=True))
                      / (norm * math.sqrt(energy)) if energy > 0 else 0)
    peak = max(range(len(scores)), key=scores.__getitem__)
    rival = max(score for i, score in enumerate(scores) if abs(i - peak) > 24)
    score = scores[peak]
    if peak in (0, len(scores) - 1) or score < 0.8 or score - rival < 0.03:
        raise ValueError(f"unreliable peak: lag={peak - radius}, r={score:.4f}, rival={rival:.4f}")
    return {"lag_samples": peak - radius, "correlation": round(score, 5)}


def measure(project, voice, decoded, checkpoints, range_export=False):
    timeline = json.loads((project / "project.json").read_text())["project"]
    rows = []
    with wave.open(str(voice), "rb") as wav:
        if (wav.getframerate(), wav.getsampwidth()) != (RATE, 2):
            raise ValueError("expected 48 kHz signed 16-bit PCM source")
        for second, observed in zip(checkpoints, decoded, strict=True):
            regions = []
            for lo, hi, src_start, offset, rate in voice_regions(timeline, project, voice, second, range_export):
                # Leave the complete lag search inside the same item and window.
                first = lo + SEARCH
                length = hi - SEARCH - first
                sample, expected = source_reference(wav, voice, src_start, offset + SEARCH, length, rate)
                if len(expected) != length:
                    raise ValueError(f"source ends in the window at {second}s")
                try:
                    result = correlate(expected, observed, first)
                except ValueError as error:
                    raise ValueError(f"{second}s window, source sample {sample}: {error}") from error
                regions.append({"timeline_sample": second * RATE + first,
                                "source_sample": sample, **result})
            if not regions:
                raise ValueError(f"no measurable Voice item in {second}s window")
            rows.append({"second": second, "regions": regions})
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("project", type=Path)
    parser.add_argument("voice", type=Path)
    parser.add_argument("export", type=Path, help="full export, or one range with --range")
    parser.add_argument("--at", type=int, nargs="+", default=CHECKPOINTS)
    parser.add_argument("--range", action="store_true", help="export starts at the one --at time")
    parser.add_argument("--max-lag", type=int, default=1)
    args = parser.parse_args()
    if (args.range and len(args.at) != 1) or any(
        b - a < WINDOW // RATE for a, b in zip(args.at, args.at[1:])
    ) or args.at[0] < 0 or args.max_lag < 0:
        parser.error("checkpoints must be nonnegative and at least 4 s apart; --range needs one")
    decoded = extract_windows(args.export, [0] if args.range else [t * RATE for t in args.at])
    rows = measure(args.project, args.voice, decoded, args.at, args.range)
    print(json.dumps(rows))
    return int(any(
        abs(item["lag_samples"]) > args.max_lag for row in rows for item in row["regions"]
    ))


if __name__ == "__main__":
    sys.exit(main())
