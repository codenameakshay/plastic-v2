#!/usr/bin/env python3
"""Prepare or run the existing playback benchmark in the final quiet window."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
MIN_IDLE_SECONDS = 600
MIN_IDLE_CPU = 90.0


def hid_idle_seconds():
    result = subprocess.check_output(["ioreg", "-c", "IOHIDSystem"], text=True, timeout=10)
    samples = re.findall(r'"HIDIdleTime"\s*=\s*(\d+)', result)
    if not samples:
        raise RuntimeError("ioreg did not report HID idle time")
    return min(map(int, samples)) / 1e9


def cpu_idle_percent():
    result = subprocess.check_output(["top", "-l", "2", "-s", "1", "-n", "0"],
                                     text=True, timeout=15)
    samples = re.findall(r"([\d.]+)% idle", result)
    if not samples:
        raise RuntimeError("top did not report idle CPU")
    return float(samples[-1])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--dry-run", action="store_true")
    mode.add_argument("--execute", action="store_true",
                      help="launch the benchmark in the final quiet window")
    args = parser.parse_args()
    fixture = args.fixture.resolve()
    out = args.out.resolve()
    proof_root = (ROOT / ".local/proofs/ui-8").resolve()
    if not (fixture / "project.json").is_file():
        parser.error("fixture must be a Plastic project with project.json")
    if not out.is_relative_to(proof_root) or out == proof_root or out.exists():
        parser.error("use a new output directory inside .local/proofs/ui-8")
    if out.is_relative_to(fixture):
        parser.error("keep benchmark output outside the source project")
    command = [sys.executable, str(ROOT / "tools/gui-proof/run.py"), str(out), "--bench"]
    config = {
        "command": command,
        "fixture": str(fixture),
        "receipt": str(out / "bench.json"),
        "minimum_hid_idle_seconds": MIN_IDLE_SECONDS,
        "minimum_cpu_idle_percent": MIN_IDLE_CPU,
        "dry_run": args.dry_run,
    }
    print(json.dumps(config), flush=True)
    if args.dry_run:
        return 0

    if hid_idle_seconds() < MIN_IDLE_SECONDS or cpu_idle_percent() < MIN_IDLE_CPU:
        raise RuntimeError("playback benchmark requires ten idle minutes and 90% idle CPU")
    if shutil.disk_usage(ROOT).free < 60 * 1024**3:
        raise RuntimeError("playback benchmark requires 60 GiB free at startup")
    env = {
        **os.environ,
        "PLASTIC_BENCH_PROJECT": str(fixture),
        "PLASTIC_GUI_MIN_IDLE_SECONDS": str(MIN_IDLE_SECONDS),
    }
    started = time.monotonic()
    with subprocess.Popen(command, cwd=ROOT, env=env, stdin=subprocess.DEVNULL) as child:
        try:
            while child.poll() is None:
                if hid_idle_seconds() < MIN_IDLE_SECONDS:
                    raise RuntimeError("playback benchmark stopped when user input resumed")
                if shutil.disk_usage(ROOT).free < 40 * 1024**3:
                    raise RuntimeError("playback benchmark stopped below 40 GiB free")
                if time.monotonic() - started > 600:
                    raise RuntimeError("playback benchmark exceeded ten minutes")
                time.sleep(1)
        finally:
            if child.poll() is None:
                child.terminate()
                child.wait(timeout=20)
        if child.returncode != 0:
            raise RuntimeError(f"benchmark runner exited {child.returncode}")
    report = json.loads((out / "bench.json").read_text())
    if set(report) != {"18", "600"} or not all(result.get("pass") is True for result in report.values()):
        raise RuntimeError("benchmark needs passing receipts at 18s and 600s")
    return 0


if __name__ == "__main__":
    sys.exit(main())
