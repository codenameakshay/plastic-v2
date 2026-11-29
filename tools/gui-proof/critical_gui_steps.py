"""Render and history checks for the workflow-critical GUI batch."""

import hashlib
import json
import os
import shutil
import stat
import subprocess
import tempfile
import time
from pathlib import Path

from app_steps import cli, displayed, mcp, project_path


TRASH_FAILURE = "project-trash-no-unlink-fallback"
TRASH_RECOVERY = "project-trash-restore"
PROJECT_CREATE_OPEN = "project-create-open"
PROJECT_CREATE_SCREENSHOT = "cli-created-window.png"


def assert_project_windows(native, projects):
    # /var is a symlink to /private/var on macOS: compare resolved paths.
    expected = sorted((pid, os.path.realpath(path, strict=True)) for pid, path in projects)
    assert len({path for _, path in expected}) == len(expected), ("expected distinct projects", expected)
    pids = {pid for pid, _ in expected}
    windows = [(state["pid"], os.path.realpath(state["project"], strict=True)) for state in native["windows"]
               if state["pid"] in pids]
    assert sorted(windows) == expected, (windows, expected)


def capture_created_project(proof, opened):
    from ui_steps import CapturedWindow

    pid = opened["pid"]
    pending = proof.OUT / "cli-created-window.pending.png"
    with proof.stable_desktop(proof.DRIVE, "created project window", pid):
        window_id = int(proof.run(proof.DRIVE, "window-id", pid, timeout=5))
        captured = int(proof.run(proof.DRIVE, "shot-independent", pid, pending, window_id, timeout=15))
        assert window_id > 0 and captured == window_id, (window_id, captured)
    picture = CapturedWindow(pending, opened["geometry"]["viewport"])
    x, y, w, h = opened["geometry"]["picture"]
    blank = picture.rgb(x + w / 4, y + h / 4)
    assert max(blank) < 32 and len(set(picture.pixels)) > 8, ("expected a drawn empty project", blank)
    pending.replace(proof.OUT / PROJECT_CREATE_SCREENSHOT)
    return window_id


def trash_failure(proof):
    original, copy, identity, before = trash_fixture(proof)
    policy = '(version 1)(allow default)(deny process-exec (literal "/usr/bin/trash"))'
    command = ["/usr/bin/sandbox-exec", "-p", policy, proof.BIN / "plastic", "project", "rm", copy]
    for args, message in (([], "pass --yes"), (["--yes"], "Operation not permitted")):
        check_trash_copy(copy, identity)
        result = subprocess.run([*command, *args], capture_output=True, text=True, timeout=10)
        assert result.returncode != 0 and message in result.stderr, result
        check_trash_copy(copy, identity)
        assert bundle_contents(copy) == bundle_contents(original) == before, "denial changed the bundle"
    return True, {"confirmed_trash_denied": True, "fixture_inode": identity[1], "fixture_intact": True}


def bundle_contents(root):
    assert stat.S_ISDIR(root.lstat().st_mode), f"not a project directory: {root}"
    entries = {}

    def visit(folder):
        for path in sorted(folder.iterdir()):
            mode = path.lstat().st_mode
            relative = path.relative_to(root).as_posix()
            if stat.S_ISDIR(mode):
                entries[relative] = None
                visit(path)
            else:
                assert stat.S_ISREG(mode), f"expected a regular file in disposable project: {path}"
                with path.open("rb") as stream:
                    entries[relative] = hashlib.file_digest(stream, "sha256").hexdigest()

    visit(root)
    return entries


def directory_identity(path):
    metadata = path.lstat()
    assert stat.S_ISDIR(metadata.st_mode), f"expected a real project directory: {path}"
    return metadata.st_dev, metadata.st_ino


def check_trash_copy(copy, identity):
    assert copy.resolve(strict=True) == copy, f"refusing to trash a redirected path: {copy}"
    assert directory_identity(copy) == identity, f"refusing to trash a replaced project: {copy}"


def trash_fixture(proof):
    # OUT has already passed the runner's scratch-output validation. Allocate
    # a new private directory rather than choosing a project from the library.
    assert proof.OUT.resolve(strict=True) == proof.OUT, f"refusing a redirected output directory: {proof.OUT}"
    scratch = Path(tempfile.mkdtemp(prefix="trash-case-", dir=proof.OUT))
    original = scratch / "Original.plastic"
    copy = scratch / f"plastic-{scratch.name}.plastic"
    proof.run(proof.BIN / "plastic", "project", "create", "Trash fixture", "--out", original, timeout=10)
    assert original.resolve(strict=True) == original, f"refusing to copy a redirected project: {original}"
    payload = original / "proof-data"
    payload.mkdir()
    (payload / "empty").mkdir()
    (payload / "bytes.bin").write_bytes(b"plastic Trash proof\x00\xff")
    before = bundle_contents(original)
    shutil.copytree(original, copy, symlinks=True)
    assert "project.json" in before and bundle_contents(copy) == before
    return original, copy, directory_identity(copy), before


def trash_recovery(proof):
    original, copy, identity, before = trash_fixture(proof)
    scratch_identity = directory_identity(copy.parent)
    trash = Path(proof.run(proof.DRIVE, "trash-root", 0, copy, timeout=10).strip())
    assert trash.is_absolute(), f"macOS Trash path must be absolute: {trash}"
    trash = trash.resolve(strict=True)
    trash_identity = directory_identity(trash)
    assert trash_identity[0] == identity[0], "macOS Trash must be on the copy's volume"
    assert not copy.is_relative_to(trash) and not trash.is_relative_to(copy.parent), "Trash overlaps the fixture"
    moved = trash / copy.name
    assert not os.path.lexists(moved), f"Trash already contains the unique proof name: {moved}"
    check_trash_copy(copy, identity)
    try:
        receipt = json.loads(proof.run(proof.BIN / "plastic", "project", "rm", copy, "--yes", timeout=20))
        assert receipt == {"trashed": str(copy)}, receipt
        assert not os.path.lexists(copy), "the confirmed removal left the copy in its original location"
        assert directory_identity(moved) == identity, "the Trash item is not the copied project"
        assert bundle_contents(moved) == before, "the Trash item has different contents"
    finally:
        if not os.path.lexists(copy) and os.path.lexists(moved):
            assert copy.parent.resolve(strict=True) == copy.parent, "the restore directory was redirected"
            assert directory_identity(copy.parent) == scratch_identity, "the restore directory changed"
            assert directory_identity(trash) == trash_identity, "the Trash directory changed"
            assert directory_identity(moved) == identity, f"cannot restore our copy from {moved}"
            moved.rename(copy)

    assert not os.path.lexists(moved) and directory_identity(copy) == identity, "the project did not return from Trash"
    assert bundle_contents(copy) == bundle_contents(original) == before, "restored bundle differs from the original"
    return True, {"native_trash": True, "restored": True, "bundle_inode": identity[1], "contents": before}


def reveal_request(ui, path, editor_pid):
    proof = ui.proof
    library = proof.OUT / "record-reveal.dylib"
    proof.run("/usr/bin/clang", "-Wall", "-Wextra", "-Werror", "-dynamiclib",
              proof.ROOT / "tools/gui-proof/critical-gui-record-reveal.c", "-o", library, timeout=20)
    binary = (proof.BIN / "plastic").resolve()
    witness = proof.OUT / "requested-reveal.txt"
    allowed = " ".join(f"(literal {json.dumps(str(program))})"
                       for program in ("/usr/bin/env", "/usr/bin/true", binary))
    sandbox = ["/usr/bin/sandbox-exec", "-p", "(version 1)(allow default)(deny appleevent-send)"
               f"(deny process-exec (require-not (require-any {allowed})))"]
    command = [binary, "project", "reveal", path]
    with proof.stable_desktop(proof.DRIVE, "Finder reveal request", editor_pid):
        # Fail closed even if library injection is unavailable. Do not let
        # this CLI process execute /usr/bin/open or send Finder an event.
        blocked = subprocess.run([*sandbox, *command], capture_output=True, text=True, timeout=10)
        assert blocked.returncode == 1 and "Operation not permitted" in blocked.stderr, blocked
        result = json.loads(proof.run(*sandbox, "/usr/bin/env", f"DYLD_INSERT_LIBRARIES={library}",
                                      f"PLASTIC_GUI_REVEAL_REQUEST={witness}", *command, timeout=10))
        assert result["revealed"] == str(path), result
    assert witness.read_text().splitlines() == ["/usr/bin/open", "/usr/bin/open", "-R", str(path.resolve())]


def focus_request(proof):
    folder = proof.OUT / "focus-request"
    folder.mkdir()
    bundle = folder / "Focus target.plastic"
    binary = proof.BIN / "plastic"
    proof.run(binary, "project", "create", "Focus target", "--out", bundle, timeout=15)
    sidecar = bundle / ".plastic"
    sidecar.mkdir(exist_ok=True)
    # A non-AppKit PID and a CLI without a sibling editor cannot focus a real editor.
    (sidecar / "app.json").write_text(json.dumps({"pid": os.getpid()}))
    cli_copy = folder / "plastic"
    shutil.copy2(binary, cli_copy)
    swift = folder / "swift"
    shutil.copyfile(proof.ROOT / "tools/gui-proof/critical-gui-record-focus.sh", swift)
    swift.chmod(0o700)
    witness = folder / "requested-focus.txt"
    env = dict(os.environ, PATH=str(folder), PLASTIC_GUI_FOCUS_REQUEST=str(witness))
    with proof.stable_desktop(proof.DRIVE, "editor focus request"):
        opened = json.loads(proof.run(cli_copy, "project", "open", bundle, "--focus", env=env, timeout=10))
    assert opened["already_open"] and opened["project"] == str(bundle), opened
    assert witness.read_text().splitlines() == ["focus", str(os.getpid()), str(bundle)]
    return {"native_request": "focus", "project": bundle.name, "sent_to_desktop": False}


def register(case, expect_export_finished, decode_sample, export_large, start_encoding, file_export_frame, ticks):
    @case("library-source-audio-and-scrub")
    def audio_preview(ui):
        proof = ui.proof
        duration = 30
        midpoint = duration / 2
        path = proof.OUT / "standalone-tone.wav"
        proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                  f"sine=frequency=660:sample_rate=48000:duration={duration}", "-c:a", "pcm_s16le", path)
        cli(ui, "media", "add", project_path(ui), path, "--id", "source-audio")
        ui.click("rail_2")
        ui.select_library_media("source-audio")
        before = ui.project()
        frame = ui.app()["frame"]
        ui.click("library_source_open")
        def painted_source():
            current = ui.app()
            return current if current["source_preview"] and "library_source_scrub" in current["geometry"]["targets"] else None

        painted = ui.wait(painted_source)
        state = painted["source_preview"]
        assert state["media"] == "source-audio" and state["shown"] is None and state["muted"], state
        x, y = painted["geometry"]["targets"]["library_source_scrub"]

        def progress_pixel(label):
            r, g, b = ui.capture(label).rgb(x - 22, y)
            return b - r > 60 and g - r > 25

        assert not progress_pixel("audio-at-start")
        ui.ed.drive("click", x, y)
        ui.wait(lambda: abs(ui.app()["source_preview"]["time"] - midpoint) < 0.25)
        assert progress_pixel("audio-after-scrub"), "the source scrubber did not paint the seek"
        ui.ed.drive("drag", x, y, x + 24, y)
        ui.wait(lambda: ui.app()["source_preview"]["time"] > midpoint + 0.5)
        ui.ed.drive("click", x, y)
        ui.wait(lambda: abs(ui.app()["source_preview"]["time"] - midpoint) < 0.25)
        ui.click("library_source_mute")
        ui.wait(lambda: not ui.app()["source_preview"]["muted"])
        ui.click("library_source_speed")
        ui.wait(lambda: ui.app()["source_preview"]["speed"] == 1.25)
        play = ui.targets()["library_source_play"]
        ui.ed.drive("click", *play, prime=False)
        ui.wait(lambda: (state := ui.app()["source_preview"])["playing"] and state["time"] > midpoint + 0.4)
        ui.ed.drive("click", *play, prime=False)
        paused = ui.wait(lambda: state if not (state := ui.app()["source_preview"])["playing"] else None)
        assert midpoint + 0.4 < paused["time"] < duration and paused["shown"] is None, paused
        time.sleep(0.2)
        assert paused["time"] == ui.app()["source_preview"]["time"]
        ui.click("library_source_mute")
        ui.wait(lambda: ui.app()["source_preview"]["muted"])
        ui.click("library_source_expand")
        ui.wait(lambda: ui.app()["source_preview"]["expanded"])
        ui.key("e", "cmd", "shift")
        ui.wait(lambda: ui.app()["prompt"] == "Export frame path")
        ui.key("escape")
        ui.wait(lambda: ui.app()["prompt"] is None and ui.app()["source_preview"]["expanded"])
        ui.key("escape")
        ui.wait(lambda: not ui.app()["source_preview"]["expanded"])
        ui.click("library_source_close")
        ui.wait(lambda: ui.app()["source_preview"] is None and "library_source_scrub" not in ui.targets())
        assert ui.project() == before and not ui.app()["dirty"] and ui.app()["frame"] == frame
        return {"duration": duration, "paused_at": paused["time"], "source_scrubber_painted": True}

    @case("viewer-toolbar-export-frame")
    def viewer_toolbar(ui):
        return file_export_frame(ui, lambda: ui.click("viewer_export_frame"))

    @case(PROJECT_CREATE_OPEN)
    def create_open(ui):
        proof = ui.proof
        path = project_path(ui)
        name = "GUI proof project"
        created = path.with_name(f"{name}.plastic")
        original = displayed(ui, ui.app()["frame"])
        with proof.open_via_cli(created, "project", "create", name, "--out", created, "--open") as pid:
            opened = ui.wait(lambda: state if (state := cli(ui, "app", "context", created))["running"]
                             and state["pid"] == pid and state["renders"] > 0
                             and state["geometry"]["picture"] else None, seconds=20)
            assert opened["project"] == str(created) and not opened["dirty"], opened
            assert opened["item_count"] == 0 and pid != original["pid"], opened
            window_id = capture_created_project(proof, opened)
            shown = cli(ui, "project", "show", created)
            assert shown["name"] == name and shown["path"] == str(created) and shown["duration"] == 0, shown
            listing = cli(ui, "project", "list", "--root", proof.OUT)
            record = next(row for row in listing["projects"] if row["path"] == str(created))
            assert record["name"] == name and record["id"] and record["modified"] > 0, record
            assert record["media_count"] == 0 and record["duration"] == 0, record
            for native in (cli(ui, "app", "context", timeout=35), mcp(ui, "app_context", project=False)):
                assert_project_windows(native, [(original["pid"], path), (pid, created)])
            for alias in ("project", "app"):
                with proof.open_via_cli(created, alias, "open", created, existing_pid=pid):
                    assert cli(ui, "app", "context", created)["pid"] == pid
            assert displayed(ui, original["frame"])["pid"] == original["pid"]
            reveal_request(ui, created, pid)
        assert not cli(ui, "app", "context", created)["running"]
        return {"new_window_pid": pid, "new_window_id": window_id, "original_window_pid": original["pid"], "name": name,
                "finder_request": ["/usr/bin/open", "-R", str(created)], "sent_to_finder": False}

    @case("app-focus-request")
    def record_focus(ui):
        return focus_request(ui.proof)

    @case("export-project-tab-progress")
    def tab_progress(ui):
        from ui_steps import CapturedWindow

        dest = export_large(ui)
        assert "tab_export_progress" not in ui.targets()
        initial = ui.capture("tab-idle")
        start_encoding(ui)
        encoding = ui.wait(lambda: (state := ui.app())["exporting"]
                           and 15 <= state["exporting"]["percent"] <= 65
                           and state["geometry"]["targets"].get("tab_export_progress") and state, seconds=90)
        x, y = encoding["geometry"]["targets"]["tab_export_progress"]
        assert not dest.exists(), "export published before sampling the project tab"
        progress_path = ui.proof.OUT / "tab-exporting.png"
        ui.ed.drive("shot", progress_path)
        path = project_path(ui)
        for state in (cli(ui, "app", "context", path), mcp(ui, "app_context")):
            job = state["exporting"]
            assert state["pid"] == ui.ed.proc.pid and job and job["out"] == str(dest), state
        progress = CapturedWindow(progress_path, encoding["geometry"]["viewport"])

        def blue_samples(capture):
            return sum((b - r > 60 and g - r > 25)
                       for r, g, b in (capture.rgb(x + dx, y) for dx in range(-21, 22)))

        assert blue_samples(initial) == 0
        filled = blue_samples(progress)
        assert 4 <= filled <= 43, (filled, encoding["exporting"])
        expect_export_finished(ui, dest)
        ui.wait(lambda: "tab_export_progress" not in ui.targets())
        assert blue_samples(ui.capture("tab-finished")) == 0
        assert len(decode_sample(dest, 1)) > 0
        return {"progress_percent": encoding["exporting"]["percent"], "tab_blue_samples": filled}

    @case("export-missing-media-folder")
    def relink_folder(ui):
        out = ui.proof.OUT
        project = out / ui.proof.PROJECT_NAME
        old = out / "original-media"
        moved = out / "moved-media"
        wrong = out / "wrong-media"
        for folder in (old, moved, wrong):
            folder.mkdir()
        names = ("opening.mp4", "ending.mp4")

        def solid(path, color):
            ui.proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                         f"color={color}:s=320x180:r=24:d=2", "-c:v", "libx264", "-threads", "1",
                         "-pix_fmt", "yuv420p", path)

        for i, (name, color) in enumerate(zip(names, ("red", "blue"))):
            solid(old / name, color)
            ident = f"folder-{i}"
            ui.proof.run(ui.proof.BIN / "plastic", "media", "add", project, old / name, "--id", ident)
            ui.proof.run(ui.proof.BIN / "plastic", "media", "relink", project, ident, old / name)
        source = ui.video()["items"][0]
        ui.seed(
            {"op": "patch", "item": source["id"], "set": {"media": "folder-0", "end": 2 * ticks, "audio": None}},
            {"op": "insert", "track": ui.video()["id"], "item": dict(source, id="ending", media="folder-1",
                                                                  start=2 * ticks, end=4 * ticks, src_in=0, audio=None)},
        )
        before = ui.project()
        assert all(before["media"][f"folder-{i}"]["path"] == str((old / name).resolve())
                   for i, name in enumerate(names))
        for name in names:
            (old / name).rename(moved / name)
            shutil.copyfile(ui.proof.ROOT / "crates/plastic-render/tests/fixtures/source-matte-person.png", wrong / name)
        replacement_bytes = {name: (moved / name).read_bytes() for name in names}
        dest = project.with_suffix(".mp4")
        ui.click("title_export")
        ui.click("export_go")
        ui.click("export_relink_folder")
        ui.wait(lambda: ui.app()["prompt"] == "Replacement folder path")
        ui.key("escape")
        ui.wait(lambda: ui.app()["prompt"] is None and "export_relink_folder" in ui.targets())
        assert ui.project() == before and not ui.app()["dirty"] and not dest.exists()

        ui.click("export_relink_folder")
        ui.ed.dialog_text("../wrong-media")
        ui.wait(lambda: "No matching media" in (ui.app()["status"] or ""))
        assert ui.project() == before and not ui.app()["dirty"] and not dest.exists()

        ui.click("export_relink_folder")
        ui.ed.dialog_text("../moved-media")
        ui.wait(lambda: "export_relink_folder" not in ui.targets() and ui.app()["dirty"])
        ui.key("z", "cmd")
        ui.wait(lambda: "export_relink_folder" in ui.targets() and not ui.app()["dirty"])
        ui.key("z", "cmd", "shift")
        ui.wait(lambda: "export_relink_folder" not in ui.targets() and ui.app()["dirty"])
        ui.ed.save()
        after = ui.project()
        for i, name in enumerate(names):
            assert after["media"][f"folder-{i}"]["path"] == str(moved / name)
        ui.click("export_retry")
        expect_export_finished(ui, dest)

        def check_pixels(path, at, channel):
            pixels = decode_sample(path, at)
            rgb = [round(sum(pixels[i::3]) / len(pixels[i::3]), 1) for i in range(3)]
            assert rgb[channel] > 180 and all(rgb[i] < 60 for i in range(3) if i != channel), rgb
            return rgb

        export = [check_pixels(dest, 0, 0), check_pixels(dest, 3, 2)]
        duration = float(ui.proof.run("ffprobe", "-v", "error", "-show_entries", "format=duration",
                                      "-of", "csv=p=0", dest).strip())
        assert abs(duration - 4) < 0.05, duration
        ui.ed.close_export_result()
        for name in names:
            solid(old / name, "lime")

        def observe(label):
            for i, at in enumerate((0, 3)):
                frame = ui.render(f"relink-folder-{label}-{i}", at)
                check_pixels(frame, 0, 1 if label == "undo" else 2 * i)

        ui.check_history(before, after, observe=observe)
        assert {name: (moved / name).read_bytes() for name in names} == replacement_bytes
        return {"relinked": list(names), "export_seconds": duration, "export_rgb": export}
