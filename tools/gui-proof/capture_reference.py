#!/usr/bin/env python3
"""Capture the paused editor's summary, Colour, tooltip and close prompt at both sizes."""

import argparse
import json
import os
import pathlib
import shutil
import subprocess
import tempfile
import time
from run import stable_desktop
from input_socket import InputSocket


ROOT = pathlib.Path(__file__).resolve().parents[2]
EDITOR = ROOT / "target/release/plastic-preview"


def wait_for(proc, check, timeout=75):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if proc.poll() is not None:
            raise RuntimeError(f"editor exited with status {proc.returncode}")
        try:
            if result := check():
                return result
        except (OSError, ValueError, KeyError, subprocess.CalledProcessError):
            pass
        time.sleep(0.15)
    raise RuntimeError("editor did not reach the requested state")


def drive(driver, proc, socket, *args):
    with stable_desktop(driver, args[0], proc.pid):
        if args[0] in {"bounds", "shot"}:
            return subprocess.check_output([driver, args[0], str(proc.pid), *map(str, args[1:])], text=True, stderr=subprocess.PIPE).strip()
        return socket.drive(*args)


def capture(driver, project, cache, output, at, item):
    context = project / ".plastic" / "app.json"
    inbox = context.with_name("command.json")
    socket = InputSocket()
    with (output / f"editor-{at}.log").open("w") as log:
        proc = socket.launch(
            [EDITOR, project, "--at", str(at)], cwd=ROOT, stdout=log, stderr=log,
            env={**os.environ, "PLASTIC_CODE_CACHE": str(cache)},
        )
        try:
            def input_event(*args):
                return drive(driver, proc, socket, *args)

            def state():
                data = json.loads(context.read_text())
                return data if data["pid"] == proc.pid and data["frame"] == data["shown_frame"] and not data["playing"] else None

            def select(item_id):
                serial = (wait_for(proc, state)["last_command"] or 0) + 1
                pending = inbox.with_suffix(".tmp")
                pending.write_text(json.dumps({"id": serial, "cmd": "select", "item": item_id}))
                pending.replace(inbox)
                wait_for(proc, lambda: (data := state()) and data["last_command"] == serial
                         and data["selection"] == item_id and data["renders"] > data["command_renders"])

            def target(id):
                return wait_for(proc, lambda: (state() or {}).get("geometry", {}).get("targets", {}).get(id))

            def move_to_viewer():
                x, y, w, h = wait_for(proc, state)["geometry"]["picture"]
                input_event("move", x + w / 2, y + h / 2)

            def shot(variant, kind):
                image = output / f"plastic-{at}-{variant}-{kind}.png"
                input_event("shot", image)
                data = wait_for(proc, state)["geometry"]
                print(image, data["viewport"], data["picture"], flush=True)

            wait_for(proc, state)
            for variant in ("default", "small"):
                if variant == "small":
                    input_event("resize", 930, 660)
                    wait_for(proc, lambda: (state() or {}).get("geometry", {}).get("viewport") == [930, 660])
                select(None)
                move_to_viewer()
                time.sleep(6 if variant == "default" else 3)
                shot(variant, "unselected")
                if variant == "small":
                    input_event("click", *target("toggle_inspector"))
                    target("project_summary")
                    move_to_viewer()
                    shot(variant, "summary")
                select(item)
                input_event("key", "g")
                target("active_colour_panel")
                move_to_viewer()
                time.sleep(0.5)
                shot(variant, "colour")
                input_event("move", *target("rail_0"))
                target("tooltip:Library")
                shot(variant, "tooltip")
                move_to_viewer()
                wait_for(proc, lambda: (data := state()) and "tooltip:Library" not in data["geometry"]["targets"])
                input_event("key", "escape")
                input_event("key", "m")
                input_event("key", "w", "cmd")
                target("close_save")
                shot(variant, "close")
                input_event("click", *target("close_keep"))
                wait_for(proc, lambda: (data := state()) and data["prompt"] is None)
                input_event("key", "z", "cmd")
                wait_for(proc, lambda: (data := state()) and not data["dirty"])
                if at == 600 and variant == "small":
                    timeline = wait_for(proc, state)["geometry"]["timeline"]
                    input_event("scroll", 40, timeline["rows_y"][-2], 140)
                    wait_for(proc, lambda: (data := state()) and
                             data["geometry"]["timeline"]["track_scroll"] > timeline["track_scroll"])
                    shot(variant, "timeline-detail")
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=10)
            socket.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("project", type=pathlib.Path)
    parser.add_argument("reference", type=pathlib.Path)
    parser.add_argument("output", type=pathlib.Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    temp = pathlib.Path(tempfile.mkdtemp(prefix="plastic-r12-visual-", dir="/tmp"))
    print(f"Working copy: {temp}", flush=True)
    copy = temp / "mah4.plastic"
    shutil.copytree(args.project, copy, ignore=shutil.ignore_patterns(".plastic", ".revs"))
    media_cache = args.project / ".plastic" / "media"
    if media_cache.is_dir():
        shutil.copytree(media_cache, copy / ".plastic" / "media")
    manifest = copy / "project.json"
    data = json.loads(manifest.read_text())
    project = data["project"]
    for media in project["media"].values():
        if media.get("path") and not pathlib.Path(media["path"]).is_absolute():
            media["path"] = str((args.project / media["path"]).resolve())
    manifest.write_text(json.dumps(data))
    driver = temp / "drive"
    subprocess.run(["swiftc", "-O", "-suppress-warnings", ROOT / "tools/gui-proof/drive.swift", "-o", driver], check=True)
    for at in (600, 18):
        ticks = at * 705600000
        item = next(item for track in project["tracks"] if track["name"] == "Camera"
                    for item in track["items"] if item["start"] <= ticks < item["end"])
        capture(driver, copy, temp / "cache", args.output, at, item["id"])
    subprocess.run([
        "ffmpeg", "-nostdin", "-v", "error", "-i", args.reference,
        "-i", args.output / "plastic-18-default-unselected.png", "-filter_complex",
        "[0:v]scale=-2:740,setsar=1[ref];[1:v]scale=-2:740,setsar=1[plastic];[ref][plastic]hstack",
        "-frames:v", "1", "-update", "1", "-y", args.output / "reference-vs-plastic.png",
    ], check=True)


if __name__ == "__main__":
    main()
