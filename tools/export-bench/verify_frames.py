#!/usr/bin/env python3
"""Pixel-fidelity & audio-sync verification harness for plastic export.

Compares a candidate export against a baseline ground-truth export (and optional
lossless ProRes reference) across:
  1. Stream metadata parity (ffprobe: dimensions, nb_frames, fps, pix_fmt, color tags)
  2. Full-stream per-frame PSNR & SSIM across every frame (ffmpeg psnr/ssim filters)
  3. Targeted critical frames (raw rgb24 pixel diff via fast embedded Node Buffer loop):
     exact_match_pct, MAD, max_diff, p99.9 diff, pct_gt_2, and 64x64 tiled max-MAD
     (catches localized missing icons/captions/glyphs that global MAD hides)
  4. Automatic 8x-amplified difference PNG heatmaps for any failing frame
  5. Audio loudness & sync parity (ffmpeg ebur128 integrated LUFS, True Peak dBTP,
     duration delta, and per-second RMS delta)

Usage:
  python3 tools/export-bench/verify_frames.py \\
    --ref /tmp/plastic-bench-baseline/tier1-fast/export.mp4 \\
    --cand /tmp/plastic-bench-cand/tier1-fast/export.mp4 \\
    --frames 0,88,89,90,105,150,300,600,899 \\
    --mode strict --out-dir /tmp/plastic-bench-cand/tier1-fast/verify
"""

import argparse
import json
import math
import re
import subprocess
import sys
import tempfile
from pathlib import Path

NODE_DIFF_SCRIPT = r"""
const fs = require("fs");
const [refPath, candPath, wStr, hStr, countStr] = process.argv.slice(1);
const W = Number(wStr), H = Number(hStr), N = Number(countStr);
const frameBytes = W * H * 3;
const refBuf = fs.readFileSync(refPath);
const candBuf = fs.readFileSync(candPath);
const actual = Math.min(N, Math.floor(refBuf.length / frameBytes), Math.floor(candBuf.length / frameBytes));
const TILE = 64;
const tilesX = Math.ceil(W / TILE);
const tilesY = Math.ceil(H / TILE);
const results = [];

for (let f = 0; f < actual; f++) {
  const base = f * frameBytes;
  const hist = new Uint32Array(256);
  const tileSum = new Float64Array(tilesX * tilesY);
  const tileCnt = new Uint32Array(tilesX * tilesY);
  let exactPixels = 0;
  let sumAbs = 0;
  let maxDiff = 0;
  let gt2Pixels = 0;

  for (let y = 0; y < H; y++) {
    const ty = (y / TILE) | 0;
    const rowOff = base + y * W * 3;
    for (let x = 0; x < W; x++) {
      const i = rowOff + x * 3;
      const dr = Math.abs(refBuf[i] - candBuf[i]);
      const dg = Math.abs(refBuf[i + 1] - candBuf[i + 1]);
      const db = Math.abs(refBuf[i + 2] - candBuf[i + 2]);
      hist[dr]++; hist[dg]++; hist[db]++;
      const s = dr + dg + db;
      sumAbs += s;
      const mx = dr > dg ? (dr > db ? dr : db) : (dg > db ? dg : db);
      if (mx === 0) exactPixels++;
      if (mx > 2) gt2Pixels++;
      if (mx > maxDiff) maxDiff = mx;
      const tid = ty * tilesX + ((x / TILE) | 0);
      tileSum[tid] += s;
      tileCnt[tid] += 3;
    }
  }

  const totalPixels = W * H;
  const totalCh = totalPixels * 3;
  let acc = 0, p999 = 0;
  const target999 = Math.ceil(totalCh * 0.999);
  for (let d = 0; d < 256; d++) {
    acc += hist[d];
    if (acc >= target999) { p999 = d; break; }
  }
  let maxTileMad = 0, worstTile = [0, 0];
  for (let t = 0; t < tileSum.length; t++) {
    if (tileCnt[t] === 0) continue;
    const m = tileSum[t] / tileCnt[t];
    if (m > maxTileMad) {
      maxTileMad = m;
      worstTile = [(t % tilesX) * TILE, ((t / tilesX) | 0) * TILE];
    }
  }
  results.push({
    idx: f,
    exact_match_pct: Number((100 * exactPixels / totalPixels).toFixed(4)),
    mad: Number((sumAbs / totalCh).toFixed(4)),
    max_diff: maxDiff,
    p999_diff: p999,
    pct_gt_2: Number((100 * gt2Pixels / totalPixels).toFixed(4)),
    max_tile64_mad: Number(maxTileMad.toFixed(4)),
    worst_tile_xy: worstTile,
  });
}
process.stdout.write(JSON.stringify(results));
"""


def probe(path: Path) -> dict:
    raw = subprocess.check_output([
        "ffprobe", "-v", "error", "-count_packets",
        "-show_entries",
        "format=duration:stream=codec_type,codec_name,width,height,pix_fmt,r_frame_rate,avg_frame_rate,nb_frames,nb_read_packets,color_space,color_primaries,color_transfer,sample_rate,channels,duration",
        "-of", "json", str(path),
    ], text=True)
    return json.loads(raw)


def full_stream_psnr_ssim(ref: Path, cand: Path, tmp_dir: Path) -> dict:
    psnr_log = tmp_dir / "psnr.log"
    ssim_log = tmp_dir / "ssim.log"
    cmd = [
        "ffmpeg", "-nostdin", "-v", "error",
        "-i", str(cand), "-i", str(ref),
        "-lavfi", f"[0:v][1:v]split=2[c1][c2];[1:v]split=2[r1][r2];"
                  f"[c1][r1]psnr=stats_file={psnr_log}[p];"
                  f"[c2][r2]ssim=stats_file={ssim_log}[s];"
                  f"[p][s]hstack=inputs=2",
        "-f", "null", "-",
    ]
    # Simpler graph without duplicate [1:v] consumption
    cmd = [
        "ffmpeg", "-nostdin", "-v", "error",
        "-i", str(cand), "-i", str(ref),
        "-lavfi", f"[0:v]split=2[c1][c2];[1:v]split=2[r1][r2];"
                  f"[c1][r1]psnr=stats_file={psnr_log}[out1];"
                  f"[c2][r2]ssim=stats_file={ssim_log}[out2]",
        "-map", "[out1]", "-f", "null", "-",
        "-map", "[out2]", "-f", "null", "-",
    ]
    res = subprocess.run(cmd, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"ffmpeg psnr/ssim failed:\n{res.stderr}")

    psnr_vals = []
    worst_psnr = (999.0, -1)
    for line in psnr_log.read_text().splitlines():
        m_n = re.search(r"n:(\d+)", line)
        m_p = re.search(r"psnr_avg:([\d.]+|inf)", line)
        if m_n and m_p:
            n = int(m_n.group(1)) - 1
            v = 100.0 if m_p.group(1) == "inf" else float(m_p.group(1))
            psnr_vals.append(v)
            if v < worst_psnr[0]:
                worst_psnr = (v, n)

    ssim_vals = []
    worst_ssim = (2.0, -1)
    for line in ssim_log.read_text().splitlines():
        m_n = re.search(r"n:(\d+)", line)
        m_s = re.search(r"All:([\d.]+)", line)
        if m_n and m_s:
            n = int(m_n.group(1)) - 1
            v = float(m_s.group(1))
            ssim_vals.append(v)
            if v < worst_ssim[0]:
                worst_ssim = (v, n)

    psnr_sorted = sorted(psnr_vals)
    ssim_sorted = sorted(ssim_vals)
    n_f = len(psnr_vals)
    return {
        "frames_compared": n_f,
        "psnr_mean_db": round(sum(psnr_vals) / max(1, n_f), 3),
        "psnr_min_db": round(worst_psnr[0], 3),
        "psnr_min_frame": worst_psnr[1],
        "psnr_p01_db": round(psnr_sorted[max(0, int(0.01 * n_f))], 3) if n_f else 0.0,
        "ssim_mean": round(sum(ssim_vals) / max(1, n_f), 6),
        "ssim_min": round(worst_ssim[0], 6),
        "ssim_min_frame": worst_ssim[1],
        "ssim_p01": round(ssim_sorted[max(0, int(0.01 * n_f))], 6) if n_f else 0.0,
    }


def extract_raw_rgb24(video: Path, frames: list[int], out_raw: Path) -> None:
    expr = "+".join(f"eq(n\\,{f})" for f in frames)
    cmd = [
        "ffmpeg", "-nostdin", "-v", "error", "-y",
        "-i", str(video),
        "-vf", f"select='{expr}'", "-fps_mode", "passthrough",
        "-pix_fmt", "rgb24", "-f", "rawvideo", str(out_raw),
    ]
    res = subprocess.run(cmd, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"extract_raw_rgb24 failed:\n{res.stderr}")


def save_diff_heatmap(ref: Path, cand: Path, frame_idx: int, out_png: Path) -> None:
    out_png.parent.mkdir(parents=True, exist_ok=True)
    cmd = [
        "ffmpeg", "-nostdin", "-v", "error", "-y",
        "-i", str(ref), "-i", str(cand),
        "-lavfi",
        f"[0:v]select='eq(n\\,{frame_idx})',setpts=PTS-STARTPTS[a];"
        f"[1:v]select='eq(n\\,{frame_idx})',setpts=PTS-STARTPTS[b];"
        f"[a][b]blend=all_mode=difference,lutrgb=r='clip(val*8,0,255)':g='clip(val*8,0,255)':b='clip(val*8,0,255)'",
        "-frames:v", "1", str(out_png),
    ]
    subprocess.run(cmd, capture_output=True, text=True)


def measure_audio(video: Path) -> dict | None:
    p = probe(video)
    astream = next((s for s in p["streams"] if s["codec_type"] == "audio"), None)
    if not astream:
        return None
    cmd = [
        "ffmpeg", "-nostdin", "-i", str(video),
        "-map", "0:a:0", "-af", "ebur128=peak=true", "-f", "null", "-",
    ]
    res = subprocess.run(cmd, capture_output=True, text=True)
    txt = res.stderr
    m_i = re.findall(r"I:\s*([-\d.]+)\s*LUFS", txt)
    m_tp = re.findall(r"Peak:\s*([-\d.]+)\s*dBFS", txt)
    # Also compute per-second RMS (simple 48kHz mono s16le decode)
    return {
        "duration_s": float(astream.get("duration") or p["format"].get("duration") or 0.0),
        "sample_rate": int(astream.get("sample_rate") or 0),
        "channels": int(astream.get("channels") or 0),
        "integrated_lufs": float(m_i[-1]) if m_i else None,
        "true_peak_dbtp": float(m_tp[-1]) if m_tp else None,
    }


def audio_rms_max_delta_db(ref: Path, cand: Path) -> float | None:
    def sec_rms(p: Path) -> list[float]:
        raw = subprocess.check_output([
            "ffmpeg", "-nostdin", "-v", "error", "-i", str(p),
            "-map", "0:a:0", "-ac", "1", "-ar", "16000", "-f", "s16le", "-",
        ])
        import array
        samples = array.array("h")
        samples.frombytes(raw)
        step = 16000
        out = []
        for i in range(0, len(samples) - step + 1, step):
            chunk = samples[i:i + step]
            mean_sq = sum(x * x for x in chunk) / step
            out.append(10.0 * math.log10(max(mean_sq, 1.0)))
        return out
    r = sec_rms(ref)
    c = sec_rms(cand)
    n = min(len(r), len(c))
    if n == 0:
        return None
    return round(max(abs(r[i] - c[i]) for i in range(n)), 3)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--ref", required=True, type=Path, help="Reference video (baseline MP4 or lossless ProRes)")
    ap.add_argument("--cand", required=True, type=Path, help="Candidate video to verify")
    ap.add_argument("--frames", default=None, help="Comma-separated frame indices for pixel-exact RGB24 diff")
    ap.add_argument("--critical-json", type=Path, default=None, help="Path to critical-frames.json from gen_synthetic.py")
    ap.add_argument("--mode", choices=["strict", "encoder-changed"], default="strict")
    ap.add_argument("--target-lufs", type=float, default=-14.0)
    ap.add_argument("--limiter-dbtp", type=float, default=-1.5)
    ap.add_argument("--out-dir", type=Path, default=None, help="Optional dir to write report.json + diff PNGs")
    args = ap.parse_args()

    ref_p = probe(args.ref)
    cand_p = probe(args.cand)
    rv = next(s for s in ref_p["streams"] if s["codec_type"] == "video")
    cv = next(s for s in cand_p["streams"] if s["codec_type"] == "video")
    w, h = int(rv["width"]), int(rv["height"])
    ref_n = int(rv.get("nb_frames") or rv.get("nb_read_packets") or 0)
    cand_n = int(cv.get("nb_frames") or cv.get("nb_read_packets") or 0)

    failures = []
    if (int(cv["width"]), int(cv["height"])) != (w, h):
        failures.append(f"dimensions mismatch: {cv['width']}x{cv['height']} != {w}x{h}")
    if cand_n != ref_n:
        failures.append(f"frame count mismatch: {cand_n} != {ref_n}")
    if cv.get("r_frame_rate") != rv.get("r_frame_rate"):
        failures.append(f"r_frame_rate mismatch: {cv.get('r_frame_rate')} != {rv.get('r_frame_rate')}")

    # Build deduplicated critical frame list
    frame_notes: dict[int, str] = {}
    if args.critical_json:
        cj = json.loads(args.critical_json.read_text())
        for bucket, entries in cj.get("critical_frames", {}).items():
            for e in entries:
                f = int(e["frame"])
                if 0 <= f < min(ref_n, cand_n):
                    frame_notes.setdefault(f, f"{bucket}: {e.get('note', '')}")
    if args.frames:
        for tok in args.frames.split(","):
            tok = tok.strip()
            if tok:
                f = int(tok)
                if 0 <= f < min(ref_n, cand_n):
                    frame_notes.setdefault(f, "manual")
    if not frame_notes and min(ref_n, cand_n) > 0:
        n_min = min(ref_n, cand_n)
        for f in sorted({0, 1, n_min // 4, n_min // 2, (3 * n_min) // 4, n_min - 1}):
            frame_notes[f] = "auto-sample"

    with tempfile.TemporaryDirectory(prefix="plastic-verify-") as td:
        tmp = Path(td)
        stream_metrics = full_stream_psnr_ssim(args.ref, args.cand, tmp)

        # Also include worst PSNR and worst SSIM frames automatically!
        for wf, lbl in [(stream_metrics["psnr_min_frame"], "worst-psnr"), (stream_metrics["ssim_min_frame"], "worst-ssim")]:
            if 0 <= wf < min(ref_n, cand_n):
                frame_notes.setdefault(wf, lbl)

        sorted_frames = sorted(frame_notes.keys())
        ref_raw = tmp / "ref.rgb24"
        cand_raw = tmp / "cand.rgb24"
        extract_raw_rgb24(args.ref, sorted_frames, ref_raw)
        extract_raw_rgb24(args.cand, sorted_frames, cand_raw)

        diff_res = subprocess.run(
            ["node", "-e", NODE_DIFF_SCRIPT, str(ref_raw), str(cand_raw), str(w), str(h), str(len(sorted_frames))],
            capture_output=True, text=True, check=True,
        )
        per_frame = json.loads(diff_res.stdout)
        for item, f_idx in zip(per_frame, sorted_frames):
            item["frame"] = f_idx
            item["note"] = frame_notes[f_idx]

    # Thresholds
    if args.mode == "strict":
        min_psnr_req, min_ssim_req, max_mad_req, max_tile_req = 48.0, 0.998, 0.5, 1.5
    else:
        min_psnr_req, min_ssim_req, max_mad_req, max_tile_req = 40.0, 0.990, 2.0, 3.0

    if stream_metrics["ssim_min"] < min_ssim_req:
        failures.append(f"min SSIM {stream_metrics['ssim_min']} < {min_ssim_req} (frame {stream_metrics['ssim_min_frame']})")
    if args.mode == "strict" and stream_metrics["psnr_min_db"] < min_psnr_req:
        failures.append(f"min PSNR {stream_metrics['psnr_min_db']} dB < {min_psnr_req} dB (frame {stream_metrics['psnr_min_frame']})")
    if args.mode == "encoder-changed" and stream_metrics["psnr_mean_db"] < 45.0:
        failures.append(f"mean PSNR {stream_metrics['psnr_mean_db']} dB < 45.0 dB")

    bad_frames = []
    for item in per_frame:
        if item["mad"] > max_mad_req or item["max_tile64_mad"] > max_tile_req:
            bad_frames.append(item)
            failures.append(
                f"frame {item['frame']} ({item['note']}): mad={item['mad']}, max_tile64_mad={item['max_tile64_mad']}"
            )
            if args.out_dir:
                save_diff_heatmap(args.ref, args.cand, item["frame"], args.out_dir / "diffs" / f"diff-f{item['frame']:06d}.png")

    # Audio verification
    ref_audio = measure_audio(args.ref)
    cand_audio = measure_audio(args.cand)
    audio_report = {"ref": ref_audio, "cand": cand_audio, "rms_max_delta_db": None}
    if ref_audio and cand_audio:
        dur_delta_ms = abs(ref_audio["duration_s"] - cand_audio["duration_s"]) * 1000.0
        audio_report["duration_delta_ms"] = round(dur_delta_ms, 2)
        if dur_delta_ms > 25.0:
            failures.append(f"audio duration delta {dur_delta_ms:.1f}ms > 25ms")
        if cand_audio["integrated_lufs"] is not None and ref_audio["integrated_lufs"] is not None:
            lufs_delta = abs(cand_audio["integrated_lufs"] - ref_audio["integrated_lufs"])
            audio_report["lufs_delta_vs_ref"] = round(lufs_delta, 3)
            if lufs_delta > 0.15:
                failures.append(f"audio LUFS delta {lufs_delta:.2f} > 0.15 LU")
        if cand_audio["true_peak_dbtp"] is not None and cand_audio["true_peak_dbtp"] > args.limiter_dbtp + 0.15:
            failures.append(f"audio true peak {cand_audio['true_peak_dbtp']} dBTP > {args.limiter_dbtp}")
        rms_delta = audio_rms_max_delta_db(args.ref, args.cand)
        audio_report["rms_max_delta_db"] = rms_delta
        if rms_delta is not None and rms_delta > 0.25:
            failures.append(f"audio per-sec RMS delta {rms_delta} dB > 0.25 dB")

    report = {
        "passed": len(failures) == 0,
        "mode": args.mode,
        "ref": str(args.ref),
        "cand": str(args.cand),
        "video_meta": {
            "ref_frames": ref_n, "cand_frames": cand_n, "size": f"{w}x{h}",
            "ref_fps": rv.get("r_frame_rate"), "cand_fps": cv.get("r_frame_rate"),
            "ref_color": [rv.get("color_space"), rv.get("color_primaries"), rv.get("color_transfer")],
            "cand_color": [cv.get("color_space"), cv.get("color_primaries"), cv.get("color_transfer")],
        },
        "stream_metrics": stream_metrics,
        "critical_summary": {
            "count": len(per_frame),
            "worst_mad": max((x["mad"] for x in per_frame), default=0.0),
            "worst_max_diff": max((x["max_diff"] for x in per_frame), default=0),
            "worst_tile64_mad": max((x["max_tile64_mad"] for x in per_frame), default=0.0),
            "min_exact_match_pct": min((x["exact_match_pct"] for x in per_frame), default=100.0),
        },
        "audio": audio_report,
        "failures": failures,
        "critical_frames": per_frame,
    }
    if args.out_dir:
        args.out_dir.mkdir(parents=True, exist_ok=True)
        (args.out_dir / "verify-report.json").write_text(json.dumps(report, indent=2) + "\n")

    print(json.dumps({k: v for k, v in report.items() if k != "critical_frames"}, indent=2))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
