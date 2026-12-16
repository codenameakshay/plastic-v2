#!/usr/bin/env python3
"""Isolated export benchmark runner with accurate macOS process-tree memory sampling.

Measures:
  - Wall time + per-phase timings parsed from plastic's stderr JSON events
  - Effective overall FPS and effective code FPS
  - macOS peak memory via BOTH:
      1. 200ms proc_pid_rusage(RUSAGE_INFO_V4) tree sampler (ri_phys_footprint + ri_resident_size)
         across plastic + all descendants + isolated Chrome helpers, broken down by role
      2. /usr/bin/time -l (maximum resident set size & peak memory footprint) + sysctl vm.swapusage
  - Output MP4/MOV verification via ffprobe (dimensions, fps, frame count, duration, color tags)

Usage:
  python3 tools/export-bench/bench.py \\
    --project /path/to/proj.plastic \\
    --out-dir /tmp/plastic-bench-baseline/tier1-fast \\
    --bin ~/.local/bin/plastic \\
    --from 22 --to 37 --code-workers 2
"""

import argparse
import ctypes
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"

# macOS libSystem proc_pid_rusage(pid, RUSAGE_INFO_V4=4, buffer)
_LIBSYSTEM = ctypes.CDLL("/usr/lib/libSystem.B.dylib")
_RUSAGE_INFO_V4 = 4
# struct rusage_info_v4 uint64 indices:
# [0..1]=uuid, [2]=user_time, [3]=sys_time, [4]=pkg_idle_wkups, [5]=interrupt_wkups,
# [6]=pageins, [7]=wired_size, [8]=resident_size, [9]=phys_footprint,
# [10]=proc_start_abstime, [11]=proc_exit_abstime, ... [31]=lifetime_max_phys_footprint
_IDX_RESIDENT = 8
_IDX_PHYS_FOOTPRINT = 9


def read_pid_mem(pid: int) -> tuple[int, int] | None:
    """Return (phys_footprint_bytes, resident_bytes) for pid, or None if exited/inaccessible."""
    buf = (ctypes.c_uint64 * 64)()
    if _LIBSYSTEM.proc_pid_rusage(pid, _RUSAGE_INFO_V4, buf) != 0:
        return None
    return int(buf[_IDX_PHYS_FOOTPRINT]), int(buf[_IDX_RESIDENT])


def read_swap_mb() -> dict:
    out = subprocess.check_output(["sysctl", "-n", "vm.swapusage"], text=True).strip()
    m_tot = re.search(r"total\s*=\s*([\d.]+)M", out)
    m_used = re.search(r"used\s*=\s*([\d.]+)M", out)
    return {
        "total_mb": float(m_tot.group(1)) if m_tot else None,
        "used_mb": float(m_used.group(1)) if m_used else None,
        "raw": out,
    }


def read_loadavg() -> str:
    return subprocess.check_output(["sysctl", "-n", "vm.loadavg"], text=True).strip()


def classify_role(comm: str, args_str: str) -> str:
    low = (comm + " " + args_str).lower()
    if "plastic" in comm.lower() or "/bin/plastic" in low:
        return "plastic"
    if "chrome" in low or "chromium" in low or "headless_shell" in low:
        return "chrome"
    if "ffmpeg" in comm.lower() or "ffprobe" in comm.lower():
        return "ffmpeg"
    if "node" in comm.lower() or "esbuild" in low:
        return "node"
    return "other"


class TreeMemorySampler:
    """Samples simultaneous phys_footprint & RSS across the entire process tree every `interval_s`."""

    def __init__(self, root_pid: int, run_dir: Path, interval_s: float = 0.2):
        self.root_pid = root_pid
        self.run_marker = str(run_dir)
        self.interval_s = interval_s
        self._stop = threading.Event()
        self.samples: list[dict] = []
        self.peak_phys_bytes = 0
        self.peak_rss_bytes = 0
        self.peak_roles_phys: dict[str, int] = {}
        self.peak_roles_rss: dict[str, int] = {}
        self.peak_proc_count = 0
        self.peak_swap_used_mb: float | None = None
        self._thread = threading.Thread(target=self._run, daemon=True)

    def start(self) -> None:
        self._thread.start()

    def stop(self) -> None:
        self._stop.set()
        self._thread.join(timeout=2.0)

    def _snapshot(self) -> dict | None:
        try:
            ps_out = subprocess.check_output(
                ["/bin/ps", "-axo", "pid=,ppid=,rss=,comm=,args="],
                text=True,
                stderr=subprocess.DEVNULL,
            )
        except Exception:
            return None

        children: dict[int, list[int]] = {}
        meta: dict[int, tuple[int, int, str, str]] = {}
        extra_pids: set[int] = set()

        for line in ps_out.splitlines():
            parts = line.strip().split(None, 4)
            if len(parts) < 4:
                continue
            try:
                pid = int(parts[0])
                ppid = int(parts[1])
                rss_kb = int(parts[2])
            except ValueError:
                continue
            comm = parts[3]
            args_str = parts[4] if len(parts) > 4 else ""
            meta[pid] = (ppid, rss_kb, comm, args_str)
            children.setdefault(ppid, []).append(pid)
            # Catch reparented sandboxed Chrome/ffmpeg helpers launched with this run's scratch dir
            if self.run_marker in args_str and pid != os.getpid():
                extra_pids.add(pid)

        # BFS from root_pid + extra_pids
        tree_pids: set[int] = set()
        queue = [self.root_pid, *extra_pids]
        while queue:
            cur = queue.pop()
            if cur in tree_pids or cur not in meta:
                continue
            tree_pids.add(cur)
            queue.extend(children.get(cur, ()))

        if not tree_pids:
            return None

        total_phys = 0
        total_rss = 0
        roles_phys: dict[str, int] = {}
        roles_rss: dict[str, int] = {}
        for pid in tree_pids:
            _, rss_kb, comm, args_str = meta[pid]
            role = classify_role(comm, args_str)
            mem = read_pid_mem(pid)
            if mem is not None:
                phys_b, rss_b = mem
            else:
                phys_b = rss_kb * 1024
                rss_b = rss_kb * 1024
            total_phys += phys_b
            total_rss += rss_b
            roles_phys[role] = roles_phys.get(role, 0) + phys_b
            roles_rss[role] = roles_rss.get(role, 0) + rss_b

        if total_phys > self.peak_phys_bytes:
            self.peak_phys_bytes = total_phys
        if total_rss > self.peak_rss_bytes:
            self.peak_rss_bytes = total_rss
        if len(tree_pids) > self.peak_proc_count:
            self.peak_proc_count = len(tree_pids)
        for r, v in roles_phys.items():
            if v > self.peak_roles_phys.get(r, 0):
                self.peak_roles_phys[r] = v
        for r, v in roles_rss.items():
            if v > self.peak_roles_rss.get(r, 0):
                self.peak_roles_rss[r] = v

        return {
            "t": round(time.monotonic(), 3),
            "procs": len(tree_pids),
            "phys_mb": round(total_phys / 1048576, 2),
            "rss_mb": round(total_rss / 1048576, 2),
            "roles_phys_mb": {k: round(v / 1048576, 2) for k, v in sorted(roles_phys.items())},
        }

    def _run(self) -> None:
        i = 0
        while not self._stop.is_set():
            snap = self._snapshot()
            if snap is not None:
                self.samples.append(snap)
            if i % 10 == 0:  # swap every ~2s
                try:
                    sw = read_swap_mb()["used_mb"]
                    if sw is not None and (self.peak_swap_used_mb is None or sw > self.peak_swap_used_mb):
                        self.peak_swap_used_mb = sw
                except Exception:
                    pass
            i += 1
            self._stop.wait(self.interval_s)

    def summary(self) -> dict:
        return {
            "samples": len(self.samples),
            "interval_s": self.interval_s,
            "peak_tree_phys_footprint_mb": round(self.peak_phys_bytes / 1048576, 2),
            "peak_tree_rss_mb": round(self.peak_rss_bytes / 1048576, 2),
            "peak_proc_count": self.peak_proc_count,
            "peak_roles_phys_mb": {k: round(v / 1048576, 2) for k, v in sorted(self.peak_roles_phys.items())},
            "peak_roles_rss_mb": {k: round(v / 1048576, 2) for k, v in sorted(self.peak_roles_rss.items())},
            "peak_swap_used_mb": self.peak_swap_used_mb,
        }


def parse_stderr_events(stderr_text: str) -> dict:
    phases: dict[str, int] = {}
    encoder = None
    workers = None
    boots: list[int] = []
    overlap = None
    progress_last = None
    time_l: dict[str, float | int] = {}

    for line in stderr_text.splitlines():
        s = line.strip()
        if s.startswith("{"):
            try:
                ev = json.loads(s)
            except json.JSONDecodeError:
                continue
            name = ev.get("event")
            if name == "export.encoder":
                encoder = ev.get("encoder")
            elif name == "export.phase" and "phase" in ev and "elapsed_ms" in ev:
                phases[ev["phase"]] = ev["elapsed_ms"]
            elif name == "export.code_prerender.workers":
                workers = ev.get("workers")
            elif name == "export.code_sandbox.boot" and "elapsed_ms" in ev:
                boots.append(int(ev["elapsed_ms"]))
            elif name == "export.code_prerender.overlap":
                overlap = ev
            elif name == "export.code_prerender.progress":
                progress_last = ev
        else:
            m = re.match(r"([\d.]+)\s+real\s+([\d.]+)\s+user\s+([\d.]+)\s+sys", s)
            if m:
                time_l["real_s"] = float(m.group(1))
                time_l["user_s"] = float(m.group(2))
                time_l["sys_s"] = float(m.group(3))
            elif "maximum resident set size" in s:
                time_l["max_rss_mb"] = round(int(s.split()[0]) / 1048576, 2)
            elif "peak memory footprint" in s:
                time_l["peak_footprint_mb"] = round(int(s.split()[0]) / 1048576, 2)

    return {
        "encoder": encoder,
        "workers": workers,
        "phases_ms": phases,
        "overlap": overlap,
        "sandbox_boots": len(boots),
        "sandbox_boot_sum_ms": sum(boots),
        "sandbox_boot_max_ms": max(boots) if boots else 0,
        "progress_last": progress_last,
        "time_l": time_l,
    }


def probe_media(path: Path) -> dict:
    raw = subprocess.check_output([
        "ffprobe", "-v", "error", "-count_packets",
        "-show_entries",
        "format=duration,size,bit_rate:stream=index,codec_type,codec_name,width,height,pix_fmt,r_frame_rate,avg_frame_rate,nb_frames,nb_read_packets,color_space,color_primaries,color_transfer,sample_rate,channels",
        "-of", "json", str(path),
    ], text=True)
    return json.loads(raw)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--project", required=True, type=Path)
    ap.add_argument("--out-dir", required=True, type=Path)
    ap.add_argument("--bin", dest="plastic_bin", default=os.path.expanduser("~/.local/bin/plastic"))
    ap.add_argument("--plastic-home", type=Path, default=ROOT)
    ap.add_argument("--chrome", default=None, help="Optional PLASTIC_CHROME override (default: let browser.mjs auto-discover)")
    ap.add_argument("--from", dest="t_from", type=float, default=None)
    ap.add_argument("--to", dest="t_to", type=float, default=None)
    ap.add_argument("--size", default="1920x1080")
    ap.add_argument("--fps", type=int, default=60)
    ap.add_argument("--codec", default="h264")
    ap.add_argument("--quality", default="high")
    ap.add_argument("--target-lufs", type=float, default=-14.0)
    ap.add_argument("--limiter-ceiling-dbtp", type=float, default=-1.5)
    ap.add_argument("--code-workers", type=int, default=2)
    ap.add_argument("--output-name", default=None, help="Output filename inside out-dir (default: export.mp4 or .mov)")
    ap.add_argument("--reuse-cache", type=Path, default=None, help="Use an existing code cache dir instead of cold cache")
    ap.add_argument("--keep-cache", action="store_true", help="Keep code cache dir after run (default: kept inside out-dir/cache)")
    ap.add_argument("--sample-ms", type=int, default=200)
    ap.add_argument("--no-audio-mastering", action="store_true", help="Omit --target-lufs and --limiter-ceiling-dbtp")
    args = ap.parse_args()

    out_dir = args.out_dir.resolve()
    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir(parents=True)
    for sub in ("home", "tmp", "library"):
        (out_dir / sub).mkdir()
    cache_dir = args.reuse_cache.resolve() if args.reuse_cache else (out_dir / "cache")
    cache_dir.mkdir(parents=True, exist_ok=True)

    ext = "mov" if args.codec in ("pro_res", "prores") else "mp4"
    out_file = out_dir / (args.output_name or f"export.{ext}")

    version_str = subprocess.check_output([args.plastic_bin, "--version"], text=True).strip()

    cmd = [
        "/usr/bin/time", "-l",
        args.plastic_bin, "export", str(args.project.resolve()), str(out_file),
        "--size", args.size,
        "--fps", str(args.fps),
        "--codec", args.codec,
        "--code-workers", str(args.code_workers),
        "--json",
    ]
    if args.codec not in ("pro_res", "prores") and args.quality:
        cmd += ["--quality", args.quality]
    if args.t_from is not None:
        cmd += ["--from", str(args.t_from)]
    if args.t_to is not None:
        cmd += ["--to", str(args.t_to)]
    if not args.no_audio_mastering:
        if args.target_lufs is not None:
            cmd += ["--target-lufs", str(args.target_lufs)]
        if args.limiter_ceiling_dbtp is not None:
            cmd += ["--limiter-ceiling-dbtp", str(args.limiter_ceiling_dbtp)]

    env = os.environ.copy()
    real_playwright = Path.home() / "Library/Caches/ms-playwright"
    if real_playwright.exists() and "PLAYWRIGHT_BROWSERS_PATH" not in env:
        env["PLAYWRIGHT_BROWSERS_PATH"] = str(real_playwright)
    env.update({
        "HOME": str(out_dir / "home"),
        "TMPDIR": str(out_dir / "tmp"),
        "PLASTIC_LIBRARY": str(out_dir / "library"),
        "PLASTIC_HOME": str(args.plastic_home.resolve()),
        "PLASTIC_CODE_CACHE": str(cache_dir),
    })
    if args.chrome:
        env["PLASTIC_CHROME"] = args.chrome
    else:
        env.pop("PLASTIC_CHROME", None)
    detected_chrome = args.chrome
    if not detected_chrome:
        try:
            probe_js = args.plastic_home.resolve() / "tools/code-render/browser.mjs"
            if probe_js.exists():
                detected_chrome = json.loads(subprocess.check_output(["node", str(probe_js), "--probe"], env=env, text=True)).get("path")
        except Exception:
            detected_chrome = None

    swap_before = read_swap_mb()
    load_before = read_loadavg()

    stdout_path = out_dir / "stdout.json"
    stderr_path = out_dir / "export.log"

    t0 = time.monotonic()
    with open(stdout_path, "w") as fout, open(stderr_path, "w") as ferr:
        proc = subprocess.Popen(cmd, env=env, stdout=fout, stderr=ferr)
        sampler = TreeMemorySampler(proc.pid, out_dir, interval_s=args.sample_ms / 1000.0)
        sampler.start()
        rc = proc.wait()
        sampler.stop()
    wall_s = time.monotonic() - t0

    swap_after = read_swap_mb()
    load_after = read_loadavg()

    stdout_txt = stdout_path.read_text()
    stderr_txt = stderr_path.read_text()
    if rc != 0:
        sys.stderr.write(f"Export failed (rc={rc}):\n{stderr_txt[-3000:]}\n")
        return rc

    result_json = json.loads(stdout_txt.strip().splitlines()[-1])
    events = parse_stderr_events(stderr_txt)
    probe = probe_media(out_file)
    vstream = next(s for s in probe["streams"] if s["codec_type"] == "video")
    total_frames = int(vstream.get("nb_frames") or vstream.get("nb_read_packets") or result_json["stats"]["frames"])
    code_frames = int(result_json.get("stats", {}).get("code_frames_rendered", 0))

    code_ms = None
    if events["overlap"] and "code_ms" in events["overlap"]:
        code_ms = events["overlap"]["code_ms"]
    elif "code" in events["phases_ms"]:
        code_ms = events["phases_ms"]["code"]

    mem_summary = sampler.summary()
    (out_dir / "memory-samples.json").write_text(json.dumps(sampler.samples) + "\n")

    bench = {
        "plastic_bin": args.plastic_bin,
        "plastic_version": version_str,
        "plastic_home": str(args.plastic_home.resolve()),
        "chrome": detected_chrome,
        "project": str(args.project.resolve()),
        "range": {"from": args.t_from, "to": args.t_to},
        "flags": {
            "size": args.size, "fps": args.fps, "codec": args.codec, "quality": args.quality,
            "code_workers": args.code_workers, "target_lufs": args.target_lufs,
            "limiter_ceiling_dbtp": args.limiter_ceiling_dbtp,
        },
        "output": str(out_file),
        "cache_dir": str(cache_dir),
        "wall_seconds": round(wall_s, 3),
        "total_frames": total_frames,
        "effective_overall_fps": round(total_frames / wall_s, 2),
        "code_frames": code_frames,
        "code_seconds": round(code_ms / 1000.0, 3) if code_ms else None,
        "effective_code_fps": round(code_frames * 1000.0 / code_ms, 2) if (code_ms and code_frames) else None,
        "events": events,
        "stats": result_json.get("stats"),
        "memory": mem_summary,
        "swap_before_mb": swap_before["used_mb"],
        "swap_after_mb": swap_after["used_mb"],
        "swap_delta_mb": round((swap_after["used_mb"] - swap_before["used_mb"]), 2)
            if (swap_before["used_mb"] is not None and swap_after["used_mb"] is not None) else None,
        "load_before": load_before,
        "load_after": load_after,
        "probe": {
            "duration": probe["format"].get("duration"),
            "size_bytes": int(probe["format"].get("size", 0)),
            "video": vstream,
            "audio": next((s for s in probe["streams"] if s["codec_type"] == "audio"), None),
        },
    }
    (out_dir / "bench-result.json").write_text(json.dumps(bench, indent=2) + "\n")
    print(json.dumps(bench, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
