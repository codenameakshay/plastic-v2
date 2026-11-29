#!/usr/bin/env python3
"""Save As one file and capture both imported projects' first painted picture.

Run with a fresh scratch HOME, PLASTIC_LIBRARY and output directory, using
release binaries from this worktree. This proof never sends input to any window.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path

from critical_gui_steps import reveal_request
from types import SimpleNamespace
from ui_steps import CapturedWindow

STEP = "project-open-copy-pixels"


def contents(path):
    return {str(p.relative_to(path)): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in path.rglob("*") if p.is_file()}


def exercise(proof):
    out = proof.OUT
    cli = proof.BIN / "plastic"
    outside = out / "outside-library"
    outside.mkdir()
    bundle, archive = (outside / name for name in ("Outside.plastic", "Share.plasticproj"))
    video = out / "stripes.mp4"
    proof.run("ffmpeg", "-nostdin", "-loglevel", "error", "-f", "lavfi",
              "-i", "color=red:s=320x180:r=24:d=1", "-vf",
              "drawbox=x=160:y=0:w=160:h=180:color=blue:t=fill",
              "-an", "-c:v", "libx264", "-pix_fmt", "yuv420p", video, timeout=30)
    proof.run(cli, "new", video, "--out", bundle, timeout=30)
    source = contents(bundle)
    original_id = json.loads((bundle / "project.json").read_text())["project"]["id"]
    packaged = json.loads(proof.run(cli, "--json", "project", "save-as", bundle, archive, timeout=30))
    assert archive.is_file() and archive.read_bytes().startswith(b"PK\x03\x04"), packaged
    assert packaged["missing"] == [] and packaged["unresolved_after_reopen"] == [], packaged
    archived = archive.read_bytes()

    # The saved file must retain the footage after the original media is unavailable.
    records = []
    for provided, name in [(bundle, "Outside"), (archive, "Share")]:
        if provided == archive:
            video.rename(out / "source-unavailable.mp4")
        imported = Path(os.environ["PLASTIC_LIBRARY"]).resolve() / f"{name}.plastic"
        with proof.open_via_cli(imported, "project", "open", provided) as pid:
            app_path = imported / ".plastic" / "app.json"

            def displayed():
                state = json.loads(app_path.read_text())
                if (state["pid"] == pid and state["frame"] == state["shown_frame"]
                        and state["item_count"] == 1 and state["geometry"].get("picture")):
                    return state

            state = proof.wait_for(displayed, seconds=30)
            manifest = json.loads((imported / "project.json").read_text())["project"]
            assert manifest["id"] != original_id
            media = (imported / next(iter(manifest["media"].values()))["path"]).resolve()
            assert media.is_relative_to(imported) and media.is_file(), media
            assert media.read_bytes() == (video if provided == bundle else out / "source-unavailable.mp4").read_bytes()
            image = out / f"{name}-window.png"
            with proof.stable_desktop(proof.DRIVE, name, pid):
                proof.run(proof.DRIVE, "shot-independent", pid, image, timeout=15)
            frame = CapturedWindow(image, state["geometry"]["viewport"])
            x, y, w, h = state["geometry"]["picture"]
            red = frame.rgb(x + w / 4, y + h / 2)
            blue = frame.rgb(x + 3 * w / 4, y + h / 2)
            assert red[0] > 170 and max(red[1:]) < 90, red
            assert blue[2] > 170 and max(blue[:2]) < 90, blue
            if provided == bundle:
                reveal_request(SimpleNamespace(proof=proof), imported, pid)
            records.append({"imported": str(imported), "id": manifest["id"],
                            "pid": pid, "frame": state["shown_frame"], "red": red, "blue": blue})
    assert records[0]["id"] != records[1]["id"], records
    assert contents(bundle) == source and archive.read_bytes() == archived
    return {"copies": records, "finder_request": "recorded; not sent to Finder"}


def main():
    import run as proof

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    if not __debug__:
        parser.error("assertions must be enabled")
    scratch = (proof.ROOT / ".local").resolve()
    proof.OUT = args.out.resolve()
    paths = {"output": proof.OUT}
    for key in ("HOME", "PLASTIC_LIBRARY"):
        if not os.environ.get(key):
            parser.error(f"set {key} to an empty scratch directory")
        paths[key] = Path(os.environ[key]).resolve()
    for key, path in paths.items():
        if path == scratch or not path.is_relative_to(scratch):
            parser.error(f"{key} must be a scratch directory under .local")
        if any(path.is_relative_to(other) for name, other in paths.items() if name != key):
            parser.error("output, HOME and PLASTIC_LIBRARY must not overlap")
        if key != "output" and (not path.is_dir() or any(path.iterdir())):
            parser.error(f"{key} must be an empty scratch directory")
    proof.OUT.mkdir(exist_ok=True)
    if any(proof.OUT.iterdir()):
        parser.error("output directory must be empty")
    proof.CAPTURE_ONLY = True
    proof.ONLY = STEP
    proof.DRIVE = proof.OUT / "drive"
    os.environ["PLASTIC_GUI_MIN_IDLE_SECONDS"] = "600"
    os.environ["PLASTIC_GUI_MIN_FREE_GIB"] = "60"
    proof.require_free_space(proof.OUT)
    proof.compile_driver(proof.DRIVE)
    proof.require_hid_idle(os.environ)
    with proof.watch_activations(proof.DRIVE, proof.OUT / "activation-pids.log"):
        with proof.stable_desktop(proof.DRIVE, STEP) as desktop:
            result = exercise(proof)
    result["desktop"] = desktop
    (proof.OUT / "report.json").write_text(json.dumps(result, indent=2) + "\n")
    print(f"PASS {STEP}: {len(result['copies'])} independently loaded and rendered copies")


if __name__ == "__main__":
    main()
