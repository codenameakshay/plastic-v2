"""Render the fixture on two Plastic canvases, then index the PNGs."""

import argparse
import json
import os
from pathlib import Path
import select
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent / "fixture"))
from deck import FPS, MOTION, ROOT, graphics
from project import FLICKS_PER_SECOND, build, sample_project


ASPECTS = (("16:9", "16x9", 1920, 1080), ("9:16", "9x16", 1080, 1920))
KEYS = (("entrance", 1), ("hold", 4), ("end", 7))
PHONE = (390, 693)
LOOK_BATCH = 8
# The production worker retries captures for 30, 60 and 120 seconds. Allow
# it to finish those attempts, including the fresh page before the last try.
FRAME_REPLY_SECS = 260


class CodeSamples:
    """Use one production code-render worker for the whole evidence run."""

    def __init__(self, work, env):
        self.work = work
        self.env = env
        self.process = None

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def close(self):
        if self.process is None:
            return
        process, self.process = self.process, None
        process.stdin.close()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            # Playwright handles SIGINT and stops its detached browser.
            process.send_signal(signal.SIGINT)
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=5)
        finally:
            process.stdout.close()

    def reply(self, timeout, operation):
        if not select.select([self.process.stdout], [], [], timeout)[0]:
            self.close()
            raise TimeoutError(f"Code renderer did not reply to {operation} within {timeout}s")
        line = self.process.stdout.readline()
        if not line:
            self.close()
            raise ValueError("Code renderer closed before replying")
        result = json.loads(line)
        if not result.get("ok"):
            message = result.get("error", "Code renderer failed without a diagnostic")
            if message.startswith(("page.setContent: Timeout ", "browser.newPage: Timeout ")):
                self.close()
                raise TimeoutError(message)
            raise ValueError(message)
        return result

    def request(self, op, timeout, **args):
        process = self.process
        process.stdin.write(json.dumps({"op": op, **args}).encode() + b"\n")
        process.stdin.flush()
        operation = f"{op} at {args['time']:.3f}s" if op == "frame" else op
        return self.reply(timeout, operation)

    def draw(self, folder, row, media, source_in):
        print(f"Sampling {folder.parent.name}/{row.id}", flush=True)
        if media["assets"]:
            raise ValueError("Fixture code samples do not support media assets")
        try:
            return self.draw_once(folder, row, media, source_in)
        except TimeoutError as error:
            print(f"{row.id}: {error}; retrying on a fresh worker", file=sys.stderr, flush=True)
            return self.draw_once(folder, row, media, source_in)

    def draw_once(self, folder, row, media, source_in):
        if self.process is None:
            self.process = subprocess.Popen(
                ["node", str(ROOT / "tools/code-render/render.mjs")],
                cwd=self.work, env=self.env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            )
            try:
                if not self.reply(45, "startup").get("ready"):
                    raise ValueError("Code renderer did not send ready")
            except (OSError, ValueError):
                self.close()
                raise
        self.request("open", 90, source=media["source"],
                     width=media["width"], height=media["height"], assets={})
        paths = []
        for sample in row.samples:
            # Match export's PNG capture path rather than the slower preview
            # screenshot. The intermediate still is decoded by Plastic Look.
            path = folder / f"{row.id}-{sample}.fast.png"
            seconds = (source_in + sample * (FLICKS_PER_SECOND // FPS)) / FLICKS_PER_SECOND
            self.request("frame", FRAME_REPLY_SECS, time=seconds, out=str(path))
            expect_size(path, (media["width"], media["height"]))
            paths.append(path)
        self.request("close", 15)
        return paths


def png_size(path):
    with path.open("rb") as file:
        header = file.read(24)
    if header[:16] != b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR" or len(header) != 24:
        raise ValueError(f"Invalid PNG: {path}")
    return struct.unpack(">II", header[16:])


def expect_size(path, size):
    actual = png_size(path)
    if actual != size:
        raise ValueError(f"{path.name}: expected {size}, got {actual}")


def wait_for_disk(scratch_base, out, gib):
    reported = False
    while ((scratch_base / "quiet.flag").exists()
           or min(shutil.disk_usage(p).free for p in (scratch_base, out)) < gib * 1024**3):
        if not reported:
            print(f"Waiting for the quiet flag to clear and {gib} GiB free.", file=sys.stderr, flush=True)
            reported = True
        time.sleep(15)


def runner(work):
    env = {**os.environ, "PLASTIC_HOME": str(ROOT), "PLASTIC_CODE_WORKERS": "1"}
    for key, name in {
        "HOME": "home", "TMPDIR": "tmp", "PLASTIC_LIBRARY": "library",
        "PLASTIC_CODE_CACHE": "code-cache", "XDG_CACHE_HOME": "cache",
    }.items():
        env[key] = str(work / name)
        Path(env[key]).mkdir()
    bin_path = os.environ.get("PLASTIC_BIN")
    if bin_path:
        bin_path = str(Path(bin_path).expanduser().resolve(strict=True))
    else:
        bin_path = next((str(path) for path in (ROOT / "target/release/plastic", ROOT / "target/debug/plastic")
                         if path.is_file()), shutil.which("plastic"))
    if not bin_path:
        raise ValueError("Build plastic from this checkout and set PLASTIC_BIN to its executable.")
    chrome = Path(env["PLASTIC_CHROME"]).expanduser().resolve(strict=True)
    if not os.access(chrome, os.X_OK):
        raise ValueError(f"Chromium is not executable: {chrome}")
    env["PLASTIC_CHROME"] = str(chrome)

    def run(program, *args, timeout=240):
        command = [program, *map(str, args)]
        result = subprocess.run(command, cwd=work, env=env, capture_output=True, text=True, timeout=timeout)
        if result.returncode:
            raise ValueError(f"{' '.join(command)} failed ({result.returncode}):\n{result.stderr}{result.stdout}")
        return result.stdout

    def plastic(*args):
        timeout = 900 if args[0] in ("source", "export", "look") else 240
        return json.loads(run(bin_path, "--json", *args, timeout=timeout))

    def ffmpeg(*args):
        run("ffmpeg", "-nostdin", "-v", "error", "-filter_threads", "1", *args)

    return plastic, ffmpeg, CodeSamples(work, env)


def sample_native(scratch, project, placements, plastic):
    # Floor decimal sample times so Look's frame ceiling selects the intended frame.
    at = [f"{start + (1000 * n // FPS) / 1000:.3f}"
          for row, start in placements for n in row.samples]
    result = plastic("look", project, "--fresh", "--at", ",".join(at), "--out", scratch)
    if result["rendered_state"] != "saved":
        raise ValueError("Plastic did not render the saved fixture.")
    if result["matte_fallbacks"]:
        raise ValueError(f"Plastic fell back to captions in front: {result['matte_fallbacks']}")
    frames = result["frames"]
    if [frame["at"] for frame in frames] != list(map(float, at)):
        raise ValueError("Plastic did not return all requested frames in order.")
    result = {}
    offset = 0
    for row, _ in placements:
        result[row.id] = dict(zip(row.samples, frames[offset:offset + len(row.samples)], strict=True))
        offset += len(row.samples)
    return result


def render_graphic(scratch, dest, row, frames, width, height, ffmpeg):
    for frame in frames.values():
        if frame["warnings"]:
            raise ValueError(f"{frame['at']}s: {frame['warnings']}")
        expect_size(Path(frame["frame"]), (width, height))
    # Native look --sheet uses a 480px-wide tile. That is 853 1/3px high
    # in portrait, and FFmpeg can round the scale above the pad height.
    tile_w, tile_h = (432, 768) if width < height else (480, 270)
    files = []
    for name, label, samples in (("contact", "Contact sheet", row.frames),
                                  ("entrance-contact", "Entrance detail", row.entrance)):
        if not samples:
            continue
        sheet = scratch / f"{name}.png"
        for index, n in enumerate(samples):
            (scratch / f"{name}-{index}.png").symlink_to(frames[n]["frame"])
        ffmpeg("-framerate", "1", "-i", scratch / f"{name}-%d.png",
               "-vf", f"scale={tile_w}:{tile_h}:flags=lanczos,tile=4x2:padding=4:margin=4:color=0x13181d",
               "-frames:v", "1", "-threads", "1", "-update", "1", sheet)
        expect_size(sheet, (4 * tile_w + 20, 2 * tile_h + 12))
        files.append((sheet.name, label, samples))

    keys = (*KEYS, ("late", 5)) if row.kind == "caption" else (*KEYS, ("exit", 6))
    if row.id == "bar-race":
        keys += (("rank-commit", 2), ("rank-next", 3))
    if row.id == "code-diff":
        keys += (("before-edit", 1), ("after-edit", 2))
    if row.id == "equation-derivation":
        keys += (("step-two", 3), ("step-three", 5))
    for phase, i in keys:
        shutil.copyfile(frames[row.frames[i]]["frame"], scratch / f"{phase}.png")
        files.append((f"{phase}.png", phase.capitalize(), (row.frames[i],)))
        if width < height:
            phone = scratch / f"{phase}-phone.png"
            ffmpeg("-i", scratch / f"{phase}.png", "-vf", f"scale={PHONE[0]}:{PHONE[1]}:flags=lanczos",
                   "-frames:v", "1", "-threads", "1", "-update", "1", phone)
            expect_size(phone, PHONE)
            files.append((phone.name, f"{phase.capitalize()} · phone", (row.frames[i],)))
    if row.id in ("line-chart", "area-chart", "plot-annotations", "function-plot"):
        gray = scratch / "hold-grayscale.png"
        ffmpeg("-i", scratch / "hold.png", "-vf", "hue=s=0", "-frames:v", "1", "-threads", "1", "-update", "1", gray)
        expect_size(gray, (width, height))
        files.append((gray.name, "Hold · grayscale", (row.frames[4],)))
        if width < height:
            gray_phone = scratch / "hold-grayscale-phone.png"
            ffmpeg("-i", gray, "-vf", f"scale={PHONE[0]}:{PHONE[1]}:flags=lanczos",
                   "-frames:v", "1", "-threads", "1", "-update", "1", gray_phone)
            expect_size(gray_phone, PHONE)
            files.append((gray_phone.name, "Hold · grayscale phone", (row.frames[4],)))
    if row.id == "bar-race":
        for name, i in (("rank-commit", 2), ("rank-next", 3)):
            gray = scratch / f"{name}-grayscale.png"
            ffmpeg("-i", scratch / f"{name}.png", "-vf", "hue=s=0", "-frames:v", "1",
                   "-threads", "1", "-update", "1", gray)
            files.append((gray.name, f"{name} · grayscale", (row.frames[i],)))
    dest.mkdir(parents=True)
    for file, _, _ in files:
        shutil.copyfile(scratch / file, dest / file)
    return files


def write_index(out, records, gaps):
    lines = [
        "# Graphics review", "",
        "Read contact sheets left to right, then top to bottom.",
        "Times below are seconds from the start of each graphic at 30 fps.",
        "End frames sample the last frame of each review window.",
        "Exit frames sample the fade in progress; caption Late frames sample the second speech hold.",
        "The camera plate and its silhouette matte are synthetic. They do not test person detection.",
        "The phone frames are 390 × 693 downscales of the portrait keyframes.",
        "The review pack contains stills, not playback evidence.", "",
    ]
    for row, aspect, folder, start, files in records:
        lines.extend([
            f"## {row.name} · {aspect}", "",
            f"Source: `{row.source}`. Project starts at {start:.3f} s.",
        ])
        if row.note:
            lines.append(row.note)
        lines.extend(["", "| File | Sample | Time (s) |", "| --- | --- | --- |"])
        for name, phase, frames in files:
            seconds = ", ".join(f"{n / FPS:.3f}" for n in frames)
            lines.append(f"| [{name}]({folder}/{name}) | {phase} | {seconds} |")
        lines.append("")
    if gaps:
        lines.extend(["## Render gaps", "", *[f"- {item}" for item in gaps], ""])
    (out / "index.md").write_text("\n".join(lines))


def render(out, only):
    rows = graphics(only)
    catalog = [entry for name in ("catalog-v2.json", "catalog.json")
               for entry in json.loads((MOTION / "templates" / name).read_text())]
    scratch_base = ROOT / ".local"
    scratch_base.mkdir(exist_ok=True)
    if out.exists() and (not out.is_dir() or any(out.iterdir())):
        raise ValueError(f"Choose a new or empty output directory: {out}")
    out.mkdir(parents=True, exist_ok=True)
    wait_for_disk(scratch_base, out, 60)
    records, gaps = [], []
    with tempfile.TemporaryDirectory(prefix="design-review-", dir=scratch_base) as tmp:
        work = Path(tmp).resolve()
        plastic, ffmpeg, sidecar = runner(work)
        if plastic("motion", "list")["templates"] != catalog:
            raise ValueError("The Plastic binary does not match the checkout's motion template catalog.")
        with sidecar:
            for aspect, slug, width, height in ASPECTS:
                wait_for_disk(scratch_base, out, 60)
                print(f"Building fixture for {aspect}", flush=True)
                project, placements, saved = build(work / slug, aspect, width, height, rows, plastic, ffmpeg)
                samples, sample_gaps = sample_project(project, placements, saved, sidecar.draw)
                for offset in range(0, len(placements), LOOK_BATCH):
                    wait_for_disk(scratch_base, out, 60)
                    batch = placements[offset:offset + LOOK_BATCH]
                    ready = [(row, start) for row, start in batch if row.id not in sample_gaps]
                    with tempfile.TemporaryDirectory(dir=work) as native:
                        native_frames, batch_error = {}, None
                        if ready:
                            try:
                                native_frames = sample_native(Path(native), samples, ready, plastic)
                            except (OSError, ValueError, subprocess.TimeoutExpired) as error:
                                batch_error = str(error)
                        for row, start in batch:
                            folder = f"{slug}/{row.id}"
                            print(f"Rendering {folder}", flush=True)
                            try:
                                if error := sample_gaps.get(row.id) or batch_error:
                                    raise ValueError(error)
                                with tempfile.TemporaryDirectory(dir=work) as frames:
                                    files = render_graphic(Path(frames), out / folder, row,
                                                           native_frames[row.id], width, height, ffmpeg)
                            except (OSError, ValueError, subprocess.TimeoutExpired) as error:
                                line = f"`{folder}`: {error}"
                                print(line, file=sys.stderr, flush=True)
                                gaps.append(" ".join(line.split()))
                            else:
                                records.append((row, aspect, folder, start, files))
                write_index(out, records, gaps)
    write_index(out, records, gaps)
    count = sum(len(record[-1]) for record in records)
    on_disk = sum(path.is_file() for path in out.rglob("*"))
    if count + 1 != on_disk:
        raise ValueError(f"Index lists {count + 1} files, but the output contains {on_disk}.")
    print(f"{out}: {count} PNGs and index.md ({len(gaps)} render gaps)", flush=True)
    return not gaps


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out_dir", type=Path)
    parser.add_argument("--only", action="append", default=[], metavar="GRAPHIC",
                        help="render only this graphic; repeat to select multiple fixture items")
    args = parser.parse_args()
    if len(set(args.only)) != len(args.only):
        parser.error("Select each fixture item at most once.")
    try:
        return 0 if render(args.out_dir.expanduser().resolve(), args.only) else 1
    except (OSError, ValueError, subprocess.TimeoutExpired) as error:
        print(f"Graphics review failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
