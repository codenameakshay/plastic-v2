#!/usr/bin/env python3
"""Capture the same real project and selection before and after the dock pass."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

from capture_reference import EDITOR, ROOT, drive, wait_for
from input_socket import InputSocket


def capture(editor, driver, project, cache, out, at, selected, timeline_detail):
    context = project / ".plastic" / "app.json"
    inbox = context.with_name("command.json")
    socket = InputSocket()
    with (out / f"editor-{at}.log").open("w") as log:
        proc = socket.launch(
            [editor, project, "--at", str(at)], cwd=ROOT, stdout=log, stderr=log,
            env={**os.environ, "PLASTIC_CODE_CACHE": str(cache)},
        )
        try:
            def input_event(*args):
                return drive(driver, proc, socket, *args)

            def state():
                data = json.loads(context.read_text())
                return data if data["pid"] == proc.pid and data["frame"] == data["shown_frame"] else None

            def click(target):
                position = wait_for(proc, lambda: (state() or {}).get("geometry", {}).get("targets", {}).get(target))
                input_event("click", *position)

            def shot(label):
                file = out / f"plastic-{at}-{label}.png"
                input_event("shot", file)
                data = wait_for(proc, state)
                file.with_suffix(".json").write_text(json.dumps(data["geometry"], indent=2))
                print(file, data["geometry"]["picture"], flush=True)

            serial = (wait_for(proc, state)["last_command"] or 0) + 1
            pending = inbox.with_suffix(".tmp")
            pending.write_text(json.dumps({"id": serial, "cmd": "select", "item": selected}))
            pending.replace(inbox)
            wait_for(proc, lambda: (data := state()) and data["last_command"] == serial
                     and data["selection"] == selected and data["renders"] > data["command_renders"])
            for size in [(1280, 900), (840, 560)]:
                label = f"{size[0]}x{size[1]}"
                input_event("resize", *size)
                wait_for(proc, lambda: (data := state()) and data["geometry"]["viewport"] == list(size))
                input_event("move", size[0] / 2, size[1] / 2)
                shot(label + "-closed")
                click("toggle_chat")
                wait_for(proc, lambda: (data := state()) and "chat_input" in data["geometry"]["targets"])
                shot(label + "-chat")
                click("toggle_chat")
                wait_for(proc, lambda: (data := state()) and "chat_input" not in data["geometry"]["targets"])
                if size[0] == 840:
                    click("toggle_inspector")
                    wait_for(proc, lambda: (data := state()) and "clip_properties" in data["geometry"]["targets"])
                    shot(label + "-inspector")
                    if timeline_detail and at == 600:
                        click("colour_panel")
                        wait_for(proc, lambda: (data := state()) and "colour_0_slider" in data["geometry"]["targets"])
                        input_event("move", size[0] / 2, size[1] / 2)
                        shot(label + "-colour")
                        click("toggle_inspector")
                        input_event("key", "m")
                        edit = wait_for(proc, lambda: (data := state()) and data["dirty"] and data["geometry"]["timeline"])
                        shot(label + "-marker-edit-zoom")
                        input_event("text", "-")
                        wait_for(proc, lambda: (data := state()) and data["geometry"]["timeline"]["zoom"] < edit["zoom"])
                        shot(label + "-marker-wide-zoom")
                        click("timeline_fit")
                        wait_for(proc, lambda: (data := state()) and data["geometry"]["timeline"]["zoom"] < 1)
                        input_event("move", size[0] / 2, size[1] / 2)
                        shot(label + "-marker-fit")
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=10)
            socket.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("project", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--editor", type=Path, default=EDITOR)
    parser.add_argument("--timeline-detail", action="store_true")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(prefix="plastic-r14-shots-", dir="/tmp") as tmp:
        temp = Path(tmp)
        project = temp / "p.plastic"
        subprocess.run(["cp", "-R", args.project, project], check=True)
        data = json.loads((project / "project.json").read_text())["project"]
        driver = temp / "drive"
        subprocess.run(["swiftc", "-O", "-suppress-warnings", ROOT / "tools/gui-proof/drive.swift", "-o", driver], check=True)
        for at in (18, 600):
            ticks = at * 705600000
            selected = next(item["id"] for track in data["tracks"] if track["name"] == "Camera"
                            for item in track["items"] if item["start"] <= ticks < item["end"])
            capture(args.editor.resolve(), driver, project, temp / "cache", args.output, at, selected, args.timeline_detail)


if __name__ == "__main__":
    main()
