#!/usr/bin/env python3
"""Capture the Plastic design atlas from a below-desktop proof window."""

import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import shutil
import signal
import struct
import tempfile
import time
from unittest.mock import patch

import run as proof
import design_capture_fixture as fixture

PROJECT = "Coastline.plastic"
OMISSIONS = (
    "Native macOS menu bar menus, system sheets, and native file pickers. Opening one would leave the proof window.",
    "Generic pointer-hover and native first-responder states. The pointer never moves. The atlas includes the app’s split-preview hover and local search focus states.",
    "Transient first-frame loading and failed-open screens. The mailbox needs an open editor project.",
    "Live provider, export progress, and analysis results. Chat, export progress, and media insights use local fixture data.",
)


def review_root():
    return Path.home() / "Movies" / "plastic-review" / "design-9"


def prepare_output(requested, allowed):
    output = requested.expanduser().resolve()
    allowed = allowed.absolute()
    if not output.is_relative_to(allowed) or output == allowed or allowed.resolve() != allowed:
        raise RuntimeError(f"Choose a new capture directory under {allowed}")
    output.mkdir(parents=True, exist_ok=True)
    if any(output.iterdir()):
        raise RuntimeError(f"Capture directory is not empty: {output}")
    return output


def png_size(path):
    with path.open("rb") as stream:
        header = stream.read(24)
    if len(header) != 24 or header[:16] != b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR":
        raise RuntimeError(f"Not a PNG image: {path}")
    return struct.unpack(">II", header[16:])


def image_name(surface, state, scale):
    return re.sub(r"[^a-z0-9]+", "-", f"{surface}-{state}".lower()).strip("-") + f"-{scale}x.png"


def index_text(records, omissions):
    lines = [
        "# Plastic editor design captures", "",
        "Each pair uses one Retina window capture. The 2x image preserves the original pixels.",
        "The 1x image reduces it to one pixel per window point.", "",
        "| Surface | State | Scale | File | Pixels |", "| --- | --- | --- | --- | --- |",
    ]
    for record in records:
        w, h = record["pixels"]
        file = record["file"]
        lines.append(f"| {record['surface']} | {record['state']} | {record['scale']}x | [{file}]({file}) | {w} × {h} |")
    if omissions:
        lines += ["", "## Limits", "", *[f"- {reason}" for reason in omissions]]
    return "\n".join(lines) + "\n"


def wait_for_launch(driver):
    announced = False
    while True:
        idle = proof.desktop(driver)["hid_idle_seconds"]
        quiet = (proof.ROOT / ".local/quiet.flag").exists()
        free = shutil.disk_usage(proof.ROOT).free / 1024**3
        # Invisible mode (owner decision 2026-11-24): the proof window sits below the desktop
        # picture and never takes focus, so it may run while the owner works.
        invisible = os.environ.get("PLASTIC_GUI_INVISIBLE") == "1"
        if not quiet and (invisible or idle >= 600) and free >= max(33, proof.min_free_gib()):
            return
        if not announced:
            print("Waiting for the quiet flag, disk space, and 10 minutes of HID idle time.", flush=True)
            announced = True
        time.sleep(15)


def check_guard(sample, baseline, activations, pid=None, window=None):
    if sample["visible"]:
        raise RuntimeError(f"Proof window at or above the desktop level: {sample['visible']}")
    if sample["frontmost_pid"] != baseline or activations - {baseline}:
        raise RuntimeError("The frontmost app changed during the capture run.")
    if pid == baseline:
        raise RuntimeError("The proof editor is frontmost.")
    if window is not None and not any(
        entry == {"pid": pid, "window": window, "layer": sample["desktop_level"] - 1}
        for entry in sample["windows"]
    ):
        raise RuntimeError(f"Window {window} is not at the invisible proof level.")


def compile_helpers(scratch):
    cache = Path(os.environ.get("PLASTIC_GUI_SWIFT_MODULE_CACHE",
                               proof.ROOT / ".local/design-9/design-capture-swift-cache")).resolve()
    cache.mkdir(parents=True, exist_ok=True)
    driver, guard = scratch / "drive", scratch / "guard"
    for source, target in (("drive.swift", driver), ("design_capture_guard.swift", guard)):
        proof.run("swiftc", "-module-cache-path", cache, "-O", "-suppress-warnings",
                  proof.ROOT / "tools/gui-proof" / source, "-o", target, timeout=600)
    return driver, guard


class Capture:
    def __init__(self, out, scratch, driver, guard, baseline):
        self.out, self.scratch, self.driver, self.guard = out, scratch, driver, guard
        self.baseline = baseline
        self.pid = None
        self.records, self.checks = [], []
        # A failed state setup skips only that state; invisibility checks still stop the run.
        self.skipped, self.failed = [], None

    def sample(self, phase, window=None):
        sample = json.loads(proof.run(self.guard, self.pid or 0, timeout=10))
        proc, path = proof.ACTIVATIONS
        if proc.poll() is not None:
            raise RuntimeError("The activation watcher stopped.")
        activations = {int(pid) for pid in path.read_text().splitlines()[1:] if pid.isdecimal()}
        self.checks.append(dict(sample, phase=phase, activations=sorted(activations)))
        check_guard(sample, self.baseline, activations, self.pid, window)

    @contextmanager
    def editor(self, project, at):
        wait_for_launch(self.driver)
        self.sample("before launch")
        proof.PROJECT_NAME = project.name
        with (self.scratch / f"{project.stem}.log").open("w+") as log:
            editor = proof.EditorProcess(
                [proof.BIN / "plastic-preview", project, "--at", str(at), "--no-activate"],
                env=os.environ.copy(), socket_input=False, stdout=log, stderr=log,
            )
            self.pid = editor.pid
            try:
                def opened():
                    if editor.poll() is not None:
                        log.seek(0)
                        raise RuntimeError(f"Proof editor exited: {log.read().strip()}")
                    state = proof.app()
                    return state["pid"] == self.pid and state["renders"] > 0

                proof.wait_for(opened, seconds=60)
                self.sample("after launch")
                yield
            finally:
                editor.stop()
                self.pid = None
                self.sample("after close")

    def command(self, cmd, **fields):
        result = proof.send_command(cmd, **fields)
        if result["pid"] != self.pid or result.get("command_error"):
            if result["pid"] == self.pid:
                self.failed = self.failed or f"{cmd} {fields}: {result.get('command_error')}"
                return result
            raise RuntimeError(f"Mailbox command {cmd} {fields} failed: {result.get('command_error')}")
        return result

    def action(self, name, **fields):
        return self.command("editor_action", action=name, **fields)

    def press_control(self, name):
        return self.action("activate_control", control=name)

    def design(self, name):
        return self.press_control(f"design:{name}")

    def select(self, item):
        self.command("select", item=item)
        self.wait(lambda state: state["selection"] == item, f"selection {item}")

    def wait(self, condition, label, seconds=20):
        try:
            return proof.wait_for(lambda: (state if condition(state := proof.app()) else None), seconds)
        except AssertionError as error:
            state = proof.app()
            if state["pid"] == self.pid:
                self.failed = self.failed or f"no painted {label}"
                return None
            raise RuntimeError(f"No painted {label}. Status: {state['status']!r}. "
                               f"Targets: {', '.join(sorted(state['geometry']['targets']))}") from error

    def targets(self, *names, seconds=20):
        return self.wait(lambda state: set(names) <= state["geometry"]["targets"].keys(),
                         ", ".join(names), seconds)

    def pair(self, surface, state):
        if self.failed:
            self.skipped.append({"surface": surface, "state": state, "reason": self.failed})
            print(f"{surface} / {state}: not captured ({self.failed})", flush=True)
            self.failed = None
            return
        if (proof.ROOT / ".local/quiet.flag").exists():
            raise RuntimeError("The quiet flag was set during capture.")
        proof.require_free_space(self.out)
        _, _, width, height, window = map(int, proof.run(self.driver, "bounds", self.pid, timeout=10).split())
        native = self.scratch / "native.png"
        small = self.scratch / "small.png"
        name = f"{surface} / {state}"
        self.sample(f"before {name}", window)
        try:
            returned = proof.run(self.driver, "shot-independent", self.pid, native, window, timeout=15).strip()
        finally:
            self.sample(f"after {name}", window)
        if returned != str(window) or png_size(native) != (width * 2, height * 2):
            raise RuntimeError(f"{name} needs a native 2x window capture ({width * 2} × {height * 2}). "
                               f"Window {returned}, pixels {png_size(native)}. Use a Retina display.")
        proof.run("/usr/bin/sips", "-z", height, width, native, "--out", small, timeout=15)
        if png_size(small) != (width, height):
            raise RuntimeError(f"The 1x image has the wrong dimensions: {name}")
        for scale, staged in ((1, small), (2, native)):
            file = image_name(surface, state, scale)
            destination = self.out / file
            # Stage each validated image inside the run and publish without replacing any file.
            with destination.open("xb") as stream, staged.open("rb") as source:
                shutil.copyfileobj(source, stream)
            staged.unlink()
            self.records.append({"surface": surface, "state": state, "scale": scale, "file": file,
                                 "window": window, "pixels": [width * scale, height * scale]})
        print(f"{name}: 1x and 2x", flush=True)

    def write_result(self, fingerprint, mini, complete):
        receipt = {"complete": complete, "mode": "mini" if mini else "full",
                   "build": fingerprint, "captures": self.records, "checks": self.checks,
                   "not_captured": self.skipped}
        (self.out / "capture.json").write_text(json.dumps(receipt, indent=2) + "\n")
        text = index_text(self.records, () if mini else OMISSIONS)
        if self.skipped:
            text += "\n## Not captured\n\n" + "".join(f"- {s['surface']} / {s['state']}: {s['reason']}\n" for s in self.skipped)
        (self.out / "index.md").write_text(text)


def dashboard_and_editor(c, mini):
    c.design("dashboard-empty")
    c.targets("design:dashboard-empty")
    c.pair("Dashboard", "Empty library")
    if not mini:
        for action, target, label in (
            ("dashboard", "dashboard-populated", "Populated library"),
            ("dashboard-focus", "dashboard-focus", "Search focused"),
            ("dashboard-error", "dashboard-error", "Library error"),
        ):
            c.design(action)
            c.targets(f"design:{target}")
            c.pair("Dashboard", label)
    c.design("close-overlay")
    c.design("editor")
    c.wait(lambda state: state["frame"] == state["shown_frame"]
           and state["geometry"]["picture"] and not state["selection"], "editor picture")
    c.pair("Editor", "Main window")


def timeline_and_inspectors(c):
    c.targets("timeline_resize")
    c.pair("Timeline", "Idle")
    c.select("shot-a-clip")
    c.pair("Timeline", "Clip selected")
    c.design("trim")
    c.targets("timeline_edit_trim")
    c.pair("Timeline", "Mid-trim")
    c.design("abort-trim")
    c.design("snap-trim")
    c.targets("timeline_edit_snap")
    c.pair("Timeline", "Valid snap")
    c.design("abort-trim")
    c.design("split-hover")
    c.targets("timeline_edit_split")
    c.pair("Timeline", "Split preview hover")
    c.design("clear-split-hover")
    c.design("split-edge")
    c.targets("timeline_edit_split")
    c.pair("Timeline", "Split near window edge")
    c.design("clear-split-hover")
    c.command("proof_timeline", action="clip_menu", item="shot-a-clip")
    c.targets("clip_menu_hide")
    c.pair("Menus", "Timeline clip menu")
    c.design("close-menu")
    previous = proof.app()["zoom"]
    c.action("zoom", factor=1.8)
    c.wait(lambda state: state["zoom"] > previous, "timeline zoom")
    c.pair("Timeline", "Zoomed")
    c.action("zoom", factor=1 / 1.8)
    c.design("inspector")
    c.targets("clip_properties")
    c.pair("Inspector", "Video clip")
    c.press_control("colour_panel")
    c.targets("active_colour_panel")
    c.pair("Inspector", "Grade")
    c.select("coast-title")
    c.design("inspector")
    c.targets("title_font")
    c.pair("Inspector", "Text")
    c.select("sound-clip")
    c.targets("volume_increase")
    c.pair("Inspector", "Audio")
    c.press_control("caption_transcript")
    c.targets("transcript_caption_0")
    c.pair("Captions", "Transcript populated")
    c.select("opening-line")
    c.press_control("caption_transcript")
    c.targets("caption_style")
    c.press_control("caption_style")
    c.targets("active_caption_style")
    c.pair("Captions", "Style settings")
    c.press_control("caption_transcript")
    c.targets("transcript_caption_0")
    c.press_control("caption_transcribe")
    c.wait(lambda state: (state.get("status") or "").startswith("Transcription failed:"),
           "transcription error in the isolated home", seconds=60)
    c.pair("Captions", "Transcription error")


def media(c):
    c.design("media-library")
    c.targets("library_menu_0")
    c.wait(lambda state: "caption_transcribe" not in state["geometry"]["targets"], "library without transcript")
    c.pair("Media", "Populated library")
    c.design("library-focus")
    c.targets("library_search")
    c.pair("Media", "Search focused")
    c.design("editor")
    c.press_control("library_menu_0")
    c.targets("library_download")
    c.pair("Menus", "Media card menu")
    c.design("media-library")
    c.design("library-query")
    c.targets("library_results_0")
    c.pair("Media", "Query before insights")
    c.design("library-clear-query")
    for state, label in (("loading", "Insights loading"), ("empty", "Insights empty"),
                         ("results", "Insights with results"), ("error", "Insights error")):
        c.design(f"insights-{state}")
        c.pair("Media", label)
        if state == "results":
            c.design("library-query")
            c.targets("library_results_1", "library_menu_0")
            c.pair("Media", "Query after insights")
            c.design("library-clear-query")
    c.design("editor")


def chat(c, project):
    c.press_control("toggle_chat")
    c.targets("chat_input", "chat_example_0")
    def composer_geometry(state, send):
        targets = state["geometry"]["targets"]
        return tuple(targets[key] for key in ("chat_input", "chat_attach", send))

    initial = composer_geometry(c.targets("chat_input", "chat_attach", "chat_send"), "chat_send")
    c.pair("Chat", "Empty conversation")
    c.command("proof_chat", action="draft", text="Check the pacing of the opening sequence.")
    c.press_control("chat_send")
    s = c.targets("chat_stop", "chat_tool", "chat_queue_send")
    assert composer_geometry(s, "chat_queue_send") == initial
    c.pair("Chat", "Tool running")
    tool, = [name for name in s["geometry"]["targets"] if re.fullmatch(r"chat_tool_\d+", name)]
    c.press_control(tool)
    s = c.targets("chat_stop", f"chat_command_{tool.rsplit('_', 1)[1]}_0", "chat_queue_send")
    assert composer_geometry(s, "chat_queue_send") == initial
    c.pair("Chat", "Tool details expanded")
    c.press_control(tool)
    c.wait(lambda state: f"chat_command_{tool.rsplit('_', 1)[1]}_0" not in state["geometry"]["targets"],
           "collapsed tool command")
    sidecars = project / ".plastic"
    (sidecars / "design-capture-release").touch(exist_ok=False)
    s = c.targets("chat_send", "chat_assistant")
    assert composer_geometry(s, "chat_send") == initial
    c.pair("Chat", "Finished reply")
    c.command("proof_chat", action="draft", text="Check the missing voiceover.")
    c.press_control("chat_send")

    def has_error(state):
        return ("chat_send" in state["geometry"]["targets"] and any(
            "The voiceover file is missing" in file.read_text() for file in (sidecars / "chat").glob("*.json")))

    c.wait(has_error, "chat error")
    c.command("proof_chat", action="scroll", fraction=1)
    assert composer_geometry(c.targets("chat_send"), "chat_send") == initial
    assert "chat_latest" not in proof.app()["geometry"]["targets"]
    c.pair("Chat", "Error reply")
    c.command("proof_chat", action="scroll", fraction=0)
    c.targets("chat_latest")
    c.pair("Chat", "Scrolled back")
    c.press_control("chat_latest")
    c.wait(lambda state: "chat_latest" not in state["geometry"]["targets"], "jump returned to latest")
    c.press_control("toggle_chat")


def export_and_recipes(c):
    c.design("export-dialog")
    c.targets("export_go")
    c.pair("Export", "Export dialog")
    c.design("export-progress")
    c.targets("export_progress", "tab_export_progress")
    c.pair("Export", "Encoding progress")
    c.design("export-error")
    c.wait(lambda state: (state["export_result"] or {}).get("state") == "failed", "export error")
    c.pair("Export", "Error")
    c.action("dismiss_export")
    c.design("recipes")
    c.targets("design:recipes")
    c.pair("Recipes", "Browser")
    c.design("recipe-loading")
    c.targets("design:recipe-loading")
    c.pair("Recipes", "Detail loading")
    c.design("recipe-detail")
    state = c.wait(lambda state: {"design:recipe-ready", "design:recipe-error"}
                   & state["geometry"]["targets"].keys(), "recipe detail", seconds=120)
    if state and "design:recipe-error" in state["geometry"]["targets"]:
        c.pair("Recipes", "Detail error")
        raise RuntimeError("The bundled recipe preview did not render.")
    c.pair("Recipes", "Detail with preview")
    c.design("settings")
    c.targets("design:settings")
    c.pair("Settings", "Settings page")


def run_atlas(out, scratch, mini):
    proof.OUT = scratch / "library"
    proof.OUT.mkdir()
    (proof.OUT / "Coastline Deliverables").mkdir()
    proof.PROJECT_NAME = PROJECT
    for part in ("home", "tmp"):
        (scratch / part).mkdir()
    with proof.headless_browser(scratch):
        # Never inherit an input socket, provider credentials, or an agent config path.
        env = {**os.environ, "HOME": str(scratch / "home"), "TMPDIR": str(scratch / "tmp"),
               "PLASTIC_LIBRARY": str(proof.OUT), "PLASTIC_HOME": str(proof.ROOT),
               "PLASTIC_CODE_CACHE": str(scratch / "code-cache"), "PLASTIC_GUI_INVISIBLE": "1",
               "PLASTIC_PROOF_CAPTURE_ONLY": "1", "PLASTIC_PROOF_STDIN_LEASE": "1",
               "PLASTIC_DESIGN_CAPTURE": "1", "PLASTIC_PROOF_CHAT_FIXTURE": "1"}
        for name in ("PLASTIC_PROOF_INPUT_FD", "CODEX_HOME", "CLAUDE_CONFIG_DIR",
                     "XDG_CACHE_HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "PLASTIC_WRITER"):
            env.pop(name, None)
        with patch.dict(os.environ, env, clear=True):
            editor = proof.BIN / "plastic-preview"
            if proof.run(editor, "--r4-proof-capability", timeout=10).strip() != "r4-proof":
                raise RuntimeError("Build plastic-preview with PLASTIC_BUILD_R4_PROOF=1.")
            fingerprint = proof.run(editor, "--proof-build-fingerprint", timeout=10).strip()
            project = fixture.build(scratch)
            if not mini:
                for name, source in (("Harbor study", "Harbor crossing"), ("Tide notes", "Headland at dusk")):
                    fixture.cli("new", scratch / "sources" / f"{source}.mp4", "--out", proof.OUT / f"{name}.plastic")
            driver, guard = compile_helpers(scratch)
            proof.DRIVE = driver
            os.environ["PLASTIC_DESIGN_CAPTURE_DISPLAY"] = proof.run(guard, "--retina-display", timeout=10).strip()
            wait_for_launch(driver)
            baseline = proof.desktop(driver)["frontmost_pid"]
            c = Capture(out, scratch, driver, guard, baseline)
            complete = False
            try:
                with proof.watch_activations(driver, scratch / "activations.log"):
                    c.sample("start")
                    with c.editor(project, 3):
                        dashboard_and_editor(c, mini)
                        if not mini:
                            timeline_and_inspectors(c)
                            media(c)
                            chat(c, project)
                            export_and_recipes(c)
                    if not mini:
                        fixture.cli("project", "create", "Empty bin", "--out", proof.OUT / "Empty bin.plastic")
                        with c.editor(proof.OUT / "Empty bin.plastic", 0):
                            c.design("editor")
                            c.pair("Media", "Empty library")
                            c.press_control("caption_transcript")
                            c.targets("caption_transcribe")
                            c.pair("Captions", "Empty transcript")
                    c.sample("finish")
                complete = True
            finally:
                c.write_result(fingerprint, mini, complete)
            print(f"{len(c.records)} captures in {out}; 0 visible proof windows; focus unchanged.", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out_dir", type=Path)
    parser.add_argument("--mini", action="store_true", help="Capture the empty dashboard and editor main window.")
    parser.add_argument("--bin-dir", type=Path, default=proof.BIN,
                        help="Directory with the Plastic CLI and R4 proof editor.")
    args = parser.parse_args()
    proof.BIN = args.bin_dir.expanduser().resolve()
    for signum in proof.STOP_SIGNALS:
        signal.signal(signum, proof.interrupt_proof)
    scratch_root = proof.ROOT / ".local/design-9"
    scratch_root.mkdir(parents=True, exist_ok=True)
    out = prepare_output(args.out_dir, review_root())
    proof.require_free_space(scratch_root)
    with tempfile.TemporaryDirectory(prefix="dq-b0-capture-", dir=scratch_root) as scratch:
        run_atlas(out, Path(scratch).resolve(), args.mini)


if __name__ == "__main__":
    main()
