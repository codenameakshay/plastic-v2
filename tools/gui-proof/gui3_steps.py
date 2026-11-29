"""Mailbox-only evidence for the final workflow-critical editor cases."""

import json
import os
from pathlib import Path
import pwd
import shlex
import shutil
import subprocess

import app_steps
import r5_gui_steps as r5
from ui_steps import UI


CODE_MATTE = "code-matte-preview"
PRESET_SCOPE = "caption-preset-scope"
TRANSCRIBE = "caption-transcribe-local"
STYLE_COPY = "caption-style-effective"
NO_MATTE = "caption-behind-subject-no-matte"
NO_PERSON = "caption-subject-no-person"
PERSON = "caption-subject-person"


def control(ui, name):
    ui.wait(lambda: name in ui.targets())
    return r5.action(ui, "activate_control", control=name)


def reveal_inspector(ui, *names):
    names = set(names)
    for n in range(9):
        if names & ui.targets().keys():
            return
        r5.action(ui, "scroll_inspector", fraction=n / 8)
    assert names & ui.targets().keys(), f"Inspector never painted any of {sorted(names)}"


def inspector_control(ui, name):
    reveal_inspector(ui, name)
    return control(ui, name)


def start(proof, *, tone=False):
    out = proof.OUT
    r5.fixture(proof, out / "source.mp4", tone=tone)
    proof.run(proof.BIN / "plastic", "new", out / "source.mp4", "-o", out / proof.PROJECT_NAME)
    return UI(proof, proof.Editor())


def captions(ui, style):
    words = [{"text": "one", "start": 0, "end": r5.TICKS},
             {"text": "two", "start": r5.TICKS, "end": r5.TICKS * 2}]
    first = {"id": "first", "type": "caption", "name": "First",
             "start": r5.TICKS * 2, "end": r5.TICKS * 5, "text": "one two",
             "words": words, "style": dict(style, segments=[{
                 "text": "one two", "start": 0,
                 "end": r5.TICKS * 3, "words": words,
             }])}
    second = dict(first, id="second", name="Second", start=r5.TICKS * 5, end=r5.TICKS * 8)
    video = ui.video()["id"]
    ui.seed({"op": "add_track", "id": "captions", "name": "Captions", "kind": "caption", "index": 0},
            {"op": "insert", "track": "captions", "item": first},
            {"op": "insert", "track": "captions", "item": second},
            {"op": "set_track", "track": video, "locked": True})
    r5.cli(ui, "app", "select", app_steps.project_path(ui), "first")
    control(ui, "caption_style")


def preset_scope(proof):
    ui = start(proof)
    captions(ui, {"preset": "classic", "highlight": "#FFFFFF"})
    before = ui.project()
    original = [ui.item(id) for id in ("first", "second")]

    def pictures(label):
        result = []
        for at, channel in ((3, 0), (6, 2)):
            r5.seek(ui, at)
            result.append(r5.samples(ui, f"{label}-{at}", background_channel=channel))
        return result

    baseline = pictures("preset-before")
    control(ui, "caption_preset_next")
    both = r5.save(ui)
    assert all(ui.item(id)["style"]["preset"] == "subtitle" for id in ("first", "second"))
    for item in original:
        styled = ui.item(item["id"])
        assert styled["words"] == item["words"] and styled["style"]["segments"] == item["style"]["segments"]
    assert all(r5.changed_samples(a, b) > 5 for a, b in zip(baseline, pictures("preset-both")))
    control(ui, "caption_preset_undo")
    assert r5.save(ui) == before, "Undo changed the saved captions"
    assert pictures("preset-inline-undo") == baseline, "Undo changed the caption pixels"

    control(ui, "caption_subject_landmark")
    # Save and narrow the same edit: it must not add another history entry.
    all_subject = r5.save(ui)
    assert all(ui.item(id)["style"]["preset"] == "landmark" for id in ("first", "second"))
    assert all(ui.item(id)["unsupported"]["captionComposition"]["fallback"] == "front"
               for id in ("first", "second"))
    assert ui.video() == next(track for track in before["tracks"] if track["id"] == ui.video()["id"])
    subject = pictures("preset-subject")
    assert "caption_preset_only" in ui.targets(), "Saving this preset hid its scope control"
    control(ui, "caption_preset_only")
    one = r5.save(ui)
    assert ui.item("first")["style"]["preset"] == "landmark"
    assert ui.item("second")["style"]["preset"] == "classic"
    assert one != all_subject != both
    assert pictures("preset-only") == [subject[0], baseline[1]]
    assert r5.changed_samples(subject[0], baseline[0]) > 5
    def check_history(label):
        expected = baseline if label == "undo" else [subject[0], baseline[1]]
        assert pictures(f"preset-{label}") == expected, label

    r5.history(ui, before, one, check_history)
    return {"all": "landmark", "narrowed": "first only", "locked_video": "unchanged"}


def no_matte(proof):
    ui = start(proof)
    captions(ui, {"preset": "landmark", "highlight": "#FFFFFF"})
    before = ui.project()
    r5.seek(ui, 4)
    front = r5.samples(ui, "landmark-front")
    composition = {"mode": "behind-subject", "fallback": "front"}
    inspector_control(ui, "caption_subject_layer")
    after = r5.save(ui)
    assert ui.item("first")["unsupported"]["captionComposition"] == composition
    assert after["media"] == before["media"] and after["tracks"][-1] == before["tracks"][-1]
    r5.seek(ui, 3)
    r5.seek(ui, 4)
    assert r5.samples(ui, "landmark-behind-no-matte") == front

    def observe(label):
        assert r5.samples(ui, f"landmark-no-matte-{label}") == front

    r5.history(ui, before, after, observe)
    ui.seed({"op": "patch", "item": "first", "set": {"hidden": True}})
    assert r5.changed_samples(front, r5.samples(ui, "landmark-hidden-control")) > 15, "the reference caption never painted"
    return {"fallback_equal_to_front": True, "frame": ui.app()["shown_frame"]}


def subject_detection(proof, *, person):
    out = proof.OUT
    video = out / "source.mp4"
    fixture = proof.ROOT / "crates/plastic-render/tests/fixtures/source-matte-person.png"
    source = (["-loop", "1", "-framerate", "24", "-i", fixture, "-vf", "scale=320:180"] if person else
              ["-f", "lavfi", "-i", "color=blue:s=320x180:r=24"])
    proof.run("ffmpeg", "-nostdin", "-v", "error", *source, "-t", "1", "-c:v", "libx264",
              "-threads", "1", "-pix_fmt", "yuv420p", video, timeout=20)
    proof.run(proof.BIN / "plastic", "new", video, "-o", out / proof.PROJECT_NAME)
    gate_vision(proof)
    ui = UI(proof, proof.Editor())
    ui.seed({"op": "add_track", "id": "captions", "name": "Captions", "kind": "caption", "index": 0},
            {"op": "insert", "track": "captions", "item": {
                "id": "first", "type": "caption", "name": "First", "start": 0, "end": r5.TICKS,
                "text": "MMMMM", "words": [], "style": {"preset": "classic", "highlight": "#FFFFFF",
                    "overrides": {"font_size": 260, "text_color": "#FFFFFF"}, "position": "center"},
            }})
    r5.cli(ui, "app", "select", app_steps.project_path(ui), "first")
    control(ui, "caption_style")
    r5.seek(ui, .5)
    front = r5.samples(ui, "subject-front")
    before = ui.project()
    try:
        inspector_control(ui, "caption_subject_layer")
        ui.wait((out / "vision-started").is_file)
        r5.action(ui, "scroll_inspector", fraction=1)
        ui.wait(lambda: "caption_subject_detecting" in ui.targets())
        r5.capture(ui, "subject-detecting")
        (out / "vision-release").touch()
        target = "caption_subject_ready" if person else "caption_subject_no_person"
        ui.wait(lambda: target in ui.targets(), seconds=120)
        behind = r5.samples(ui, "subject-ready")
        delta = r5.changed_samples(front, behind)
        if person:
            before_white, after_white = (sum(min(pixel) >= 225 for pixel in shot) for shot in (front, behind))
            assert before_white > after_white > 0 and delta > 10, (before_white, after_white, delta)
        else:
            assert front == behind, delta
        after = r5.save(ui)
        assert ui.item("first")["unsupported"]["captionComposition"]["mode"] == "behind-subject"

        def observe(label):
            if label == "redo":
                # Undo removes the status row and clamps the scroll offset.
                r5.action(ui, "scroll_inspector", fraction=1)
                ui.wait(lambda: target in ui.targets(), seconds=120)
            assert r5.samples(ui, f"subject-{label}") == (front if label == "undo" else behind)

        r5.history(ui, before, after, observe)
        inspector_control(ui, "caption_subject_layer")
        r5.save(ui)
        assert ui.item("first")["unsupported"]["captionComposition"]["mode"] == "front"
        assert r5.samples(ui, "subject-brought-to-front") == front
        return {"detection": target, "composited_pixel_delta": delta, "undo_redo": True}
    finally:
        (out / "vision-release").touch()


def style_copy(proof):
    ui = start(proof)
    captions(ui, {"preset": "classic", "highlight": "#fff"})
    # Match the renderer's inherited classic style using different stored data.
    protected = {"source_segment_ids": ["destination"], "crop": {"left": .05}, "blend": "multiply"}
    words = [{"text": "Different", "start": 0, "end": r5.TICKS * 2}]
    ui.seed({"op": "patch", "item": "second", "set": {
        "text": "Different", "words": words,
        "style": {"position": "bottom", "highlight": "#FFFFFF",
                  "overrides": dict(protected, font_family="Inter", font_size=40, font_weight=500),
                  "segments": [{"text": "Different", "start": 0, "end": r5.TICKS * 3, "words": words}]},
    }}, {"op": "add_track", "id": "locked", "name": "Locked", "kind": "caption", "index": 1},
        {"op": "insert", "track": "locked", "item": dict(ui.item("second"), id="locked-caption", hidden=True)},
        {"op": "set_track", "track": "locked", "locked": True})
    apply = "caption_style_all"
    disabled = "caption_style_all_disabled"
    reveal_inspector(ui, apply, disabled)
    assert disabled in ui.targets() and apply not in ui.targets(), "Matching styles must disable Apply"
    r5.seek(ui, 6)
    baseline = r5.samples(ui, "matching-caption")
    ui.seed({"op": "patch", "item": "first", "set": {
        "unsupported": {"captionComposition": {"mode": "behind-subject", "fallback": "front"}},
        "style": {"position": "top", "transform": {"x": 16, "y": 20, "scale": 1.3, "rotation": 0},
                  "overrides": {"text_color": "#FF00FF", "text_decoration": "underline",
                                "source_segment_ids": ["source"], "crop": {"right": .1}, "blend": "screen"}},
    }})
    before = ui.project()
    second = ui.item("second")
    locked = ui.item("locked-caption")
    inspector_control(ui, apply)
    after = r5.save(ui)
    result = ui.item("second")
    assert result["words"] == second["words"] and result["style"]["segments"] == second["style"]["segments"]
    assert result["text"] == second["text"] and ui.item("locked-caption") == locked
    assert all(result["style"]["overrides"][key] == second["style"]["overrides"][key] for key in protected)
    assert result["style"]["transform"] == ui.item("first")["style"]["transform"]
    assert result["style"]["position"] == "top"
    assert result["unsupported"]["captionComposition"] == ui.item("first")["unsupported"]["captionComposition"]
    assert ui.app()["selection"] == "first"
    styled = r5.samples(ui, "copied-caption")
    assert r5.changed_samples(baseline, styled) > 30
    def check_history(label):
        reveal_inspector(ui, apply, disabled)
        expected, unexpected = (apply, disabled) if label == "undo" else (disabled, apply)
        assert expected in ui.targets() and unexpected not in ui.targets(), label
        assert r5.samples(ui, f"copied-caption-{label}") == (baseline if label == "undo" else styled), label

    r5.history(ui, before, after, check_history)
    # Rotation is applied by the compositor, not by the caption rasterizer.
    # A rotation-only difference must still enable the inspector action.
    turned = dict(result["style"]["transform"], rotation=32)
    ui.seed({"op": "patch", "item": "first", "set": {"style": {"transform": turned}}})
    inspector_control(ui, apply)
    r5.save(ui)
    assert ui.item("second")["style"]["transform"] == turned
    assert r5.changed_samples(styled, r5.samples(ui, "copied-rotation-only")) > 30
    return {"inherited_defaults_matched": True, "copied_transform": result["style"]["transform"],
            "rotation_only_copy": True, "locked_caption_and_destination_content_unchanged": True}


def login_home():
    return Path(pwd.getpwuid(os.getuid()).pw_dir)


def stage_whisper_model(proof):
    home = Path.home()
    # Doctor prints the model path even when its readiness checks fail. It
    # does not install anything. Skip unrelated third-party version probes.
    doctor = subprocess.run([proof.BIN / "plastic", "doctor", "--json"],
                            env=dict(os.environ, PATH="/usr/bin:/bin", PLASTIC_YT_DLP=str(home / "unused-yt-dlp")),
                            capture_output=True, text=True, timeout=15)
    if doctor.returncode not in (0, 1) or not doctor.stdout:
        raise RuntimeError(f"plastic doctor did not report the Whisper model path (exit {doctor.returncode}).")
    installed = Path(json.loads(doctor.stdout)["whisper_model"]["path"])
    relative = installed.relative_to(home)
    source_home = Path(os.environ.get("PLASTIC_GUI_SOURCE_HOME") or login_home())
    override = os.environ.get("PLASTIC_GUI3_WHISPER_MODEL")
    if override:
        model = source_home / override[2:] if override.startswith("~/") else Path(override)
        candidates = [model]
    else:
        candidates = [installed, source_home / relative]
        if source_home != (account_home := login_home()):
            candidates.append(account_home / relative)
    for model in candidates:
        if model.is_file() and os.access(model, os.R_OK):
            target = model.resolve(strict=True)
            if installed.resolve() != target:
                installed.parent.mkdir(parents=True, exist_ok=True)
                installed.symlink_to(target)
            return
    locations = ", ".join(map(str, dict.fromkeys(candidates)))
    raise RuntimeError(f"No readable Plastic Whisper model at {locations}. Install the model or set PLASTIC_GUI3_WHISPER_MODEL.")


def transcribe(proof):
    out = proof.OUT
    stage_whisper_model(proof)
    whisper = shutil.which("whisper-cli")
    if not whisper:
        raise RuntimeError("whisper-cli was not found on PATH. Install whisper-cli to run local transcription.")
    wrapper = out / "chat-bin" / "whisper-cli"
    wrapper.write_text(f"""#!/bin/zsh
set -euo pipefail
scratch="${{0:A:h:h}}"
if [[ ! -e "$scratch/whisper-started" ]]; then
    /bin/sleep 30 &
    helper=$!
    print -r -- "$$ $helper" > "$scratch/whisper-started"
    wait "$helper"
    exit 66
fi
if [[ ! -e "$scratch/whisper-success" ]]; then
    # Let the failed command return while its helper is still alive.
    /bin/sleep 30 </dev/null >/dev/null 2>&1 &
    print -r -- "$!" > "$scratch/whisper-failure-helper"
    print -u2 "GUI3 deliberate detector failure"
    exit 67
fi
exec {shlex.quote(whisper)} "$@"
""")
    wrapper.chmod(0o700)
    ui = start(proof)
    speech = out / "speech.aiff"
    proof.run("/usr/bin/say", "-v", "Samantha", "-o", speech,
              "The quick brown fox jumps over the lazy dog.", timeout=30)
    project = app_steps.project_path(ui)
    proof.run(proof.BIN / "plastic", "media", "add", project, speech, "--id", "speech")
    duration = ui.project()["media"]["speech"]["duration"]
    ui.seed({"op": "add_track", "id": "speech", "name": "Speech", "kind": "audio", "index": 1},
            {"op": "insert", "track": "speech", "item": {
                "id": "speech-clip", "type": "audio", "name": "Speech", "media": "speech",
                "start": 0, "end": duration, "src_in": 0, "gain": {"volume": 100},
            }},
            {"op": "add_track", "id": "captions", "name": "Edited captions", "kind": "caption", "index": 0},
            {"op": "insert", "track": "captions", "item": {
                "id": "keep", "name": "Keep edits", "type": "caption", "text": "Keep my edits", "words": [],
                "start": 0, "end": 4 * r5.TICKS, "style": {"preset": "classic", "highlight": "#FFFFFF"},
            }})
    before = ui.project()
    r5.seek(ui, 1)

    def painted_caption():
        pixels = r5.samples(ui, "transcribe-original")
        return pixels if sum(min(pixel) > 220 for pixel in pixels) >= 20 else None

    edited = ui.wait(painted_caption)
    control(ui, "caption_transcript")
    control(ui, "caption_transcribe")
    ui.wait((out / "whisper-started").is_file, seconds=30)
    ui.wait(lambda: ui.app()["status"] == "Transcribing speech…")
    def live_processes():
        rows = proof.run("/bin/ps", "-axo", "pid=,stat=", timeout=5).splitlines()
        return {int(pid) for pid, state in (row.split() for row in rows) if not state.startswith("Z")}

    owned = {int(pid) for pid in (out / "whisper-started").read_text().split()}
    assert len(owned) == 2 and owned <= live_processes(), owned
    control(ui, "caption_transcribe_cancel")
    ui.wait(lambda: ui.app()["status"] == "Transcription canceled")
    ui.wait(lambda: not (owned & live_processes()), seconds=5)
    assert not ui.app()["dirty"] and ui.project() == before
    assert r5.samples(ui, "transcribe-canceled") == edited
    control(ui, "caption_transcribe")
    ui.wait(lambda: (ui.app()["status"] or "").startswith("Transcription failed:"), seconds=30)
    failure_helper = int((out / "whisper-failure-helper").read_text())
    ui.wait(lambda: failure_helper not in live_processes(), seconds=5)
    assert not ui.app()["dirty"] and ui.project() == before
    assert r5.samples(ui, "transcribe-failed") == edited
    failed_targets = ui.targets()
    assert "caption_transcribe" in failed_targets, "failed transcript hid Retry"
    assert "transcript_caption_0" in failed_targets, "failed transcript hid the existing caption row"
    r5.capture(ui, "transcribe-error-with-existing-row")
    control(ui, "transcript_caption_0")
    ui.wait(lambda: (s := ui.app())["selection"] == "keep" and s["shown_frame"] == s["frame"] == 0)
    assert not ui.app()["dirty"] and ui.project() == before, "seeking an old row changed saved captions"
    (out / "whisper-success").touch()
    # Poll while sending the command, so neither the short initial stage nor
    # the final Creating stage can pass between consecutive witness calls.
    statuses = ["Preparing audio…", "Transcribing speech…", "Creating captions…"]
    inbox = project / ".plastic/command.json"
    state = ui.app()
    previous_failure = state["status"]
    command_id = (state["last_command"] or 0) + 1
    assert "caption_transcribe" in ui.targets() and not inbox.exists()
    pending = inbox.with_suffix(".transcribe")
    pending.write_text(json.dumps({"id": command_id,
                                   "pid": state["pid"], "cmd": "editor_action",
                                   "action": "activate_control", "control": "caption_transcribe"}))
    with proof.stable_desktop(proof.DRIVE, "start successful transcription", ui.ed.proc.pid):
        pending.replace(inbox)
        for expected in statuses:
            def observed():
                state = ui.app()
                if state["last_command"] != command_id:
                    return False
                status = state["status"] or ""
                if expected == statuses[0] and status == previous_failure:
                    return False
                assert status not in ("Captions created", "Transcription canceled"), (expected, status)
                assert not status.startswith(("Transcription failed:", "editor action rejected:")), status
                return status == expected
            ui.wait(observed, seconds=150)

    def created():
        status = ui.app()["status"] or ""
        assert not status.startswith("Transcription failed:"), status
        return status == "Captions created" and ui.app()["dirty"]

    ui.wait(created, seconds=150)
    after = r5.save(ui)
    built = next(t["items"] for t in after["tracks"] if t["id"] == "captions")
    assert built and all(item["id"] != "keep" and item["words"] for item in built)
    spoken = " ".join(item["text"] for item in built)
    assert "quick brown fox" in spoken.lower(), spoken
    at = (built[0]["start"] + built[0]["end"]) / (2 * r5.TICKS)
    r5.seek(ui, at)
    generated = r5.samples(ui, "transcribe-generated")

    def history_picture(label):
        painted = r5.samples(ui, f"transcribe-{label}")
        delta = r5.changed_samples(painted, generated)
        assert delta > 10 if label == "undo" else delta == 0, (label, delta)

    r5.history(ui, before, after, history_picture)
    clone = out / "progress.plastic"
    shutil.copytree(project, clone, ignore=shutil.ignore_patterns(".plastic"))
    cli = subprocess.run([proof.BIN / "plastic", "transcribe", clone, "--captions", "--language", "auto"],
                         env=dict(os.environ, PLASTIC_TRANSCRIBE_PROGRESS="1"),
                         capture_output=True, text=True, timeout=90)
    (out / "transcription-progress.log").write_text(cli.stderr)
    assert cli.returncode == 0, cli.stderr
    events = [json.loads(line) for line in cli.stderr.splitlines() if line.startswith("{")]
    stages = [event["stage"] for event in events if event.get("event") == "transcription.stage"]
    assert stages == ["prepare", "transcribe", "create"], stages
    return {"speech": spoken, "cli_stages": stages, "editor_stages": statuses,
            "canceled_processes_exited": sorted(owned), "failed_helper_exited": failure_helper,
            "cancel_and_failure_preserve_caption_pixels": True}


def gate_vision(proof, *, record_source=False):
    # Compile before the editor's detection deadline. The gate delays installing
    # the exact helper the editor requested, not inference or encoding.
    out = proof.OUT
    source = proof.ROOT / "tools/matte/matte.swift"
    real = out / "vision-real"
    cache = os.environ.get("PLASTIC_GUI_SWIFT_MODULE_CACHE") or out / "vision-modules"
    proof.run("/usr/bin/swiftc", "-O", "-suppress-warnings", source,
              "-module-cache-path", cache, "-o", real, timeout=120)
    assert real.is_file() and os.access(real, os.X_OK)
    compiler = out / "chat-bin" / "swiftc"
    helper = real
    if record_source:
        detector = out / "vision-run"
        detector.write_text(f"""#!/bin/zsh
set -euo pipefail
scratch={shlex.quote(str(out))}
print -r -- "$1" >> "$scratch/vision-sources"
exec "$scratch/vision-real" "$@"
""")
        detector.chmod(0o700)
        helper = detector
    compiler.write_text("""#!/bin/zsh
set -euo pipefail
scratch="${0:A:h:h}"
[[ $# == 7 && $1 == -O && $2 == -suppress-warnings && $4 == -module-cache-path && $6 == -o ]]
""" + f"/usr/bin/cmp \"$3\" {shlex.quote(str(source))}\n" + """
: > "$scratch/vision-started"
for _ in {1..1200}; do
    if [[ -f "$scratch/vision-release" ]]; then
        """ + f'exec /bin/cp {shlex.quote(str(helper))} "$7"' + """
    fi
    /bin/sleep 0.1
done
print -u2 "GUI3 matte build gate timed out waiting for $scratch/vision-release"
exit 1
""")
    compiler.chmod(0o700)


def saved_code_matte(project, before, source):
    saved = json.loads((project / "project.json").read_bytes())
    old, new = before["project"], saved["project"]
    track_ids = {track["id"] for track in old["tracks"]}
    added_tracks = [track for track in new["tracks"] if track["id"] not in track_ids]
    assert len(added_tracks) == 1, f"expected one saved cutout track, got {len(added_tracks)}"
    added, = added_tracks
    matte, = added["items"]
    assert added["muted"] and matte["media"] == source["media"], added
    look = matte["look"]
    assert look["matte_binding"] == {"clip": source["id"], "from": 0, "to": source["end"]}, look
    matte_id = look["matte"]["media"]
    assert matte_id not in old["media"]
    media = new["media"].pop(matte_id)
    path = (project / media["path"]).resolve(strict=True)
    assert path.is_relative_to(project.resolve() / "mattes") and path.stat().st_size > 0, path
    new["tracks"].remove(added)
    assert saved == before, "matte preparation changed more than the bound cutout"
    return path


def code_matte(proof):
    out = proof.OUT
    person = proof.ROOT / "crates/plastic-render/tests/fixtures/source-matte-person.png"
    video = out / "person.mp4"
    proof.run("ffmpeg", "-nostdin", "-v", "error", "-loop", "1", "-framerate", "24",
              "-i", person, "-vf", "scale=320:180", "-t", "2", "-c:v", "libx264",
              "-threads", "1", "-pix_fmt", "yuv420p", video, timeout=20)
    project = out / proof.PROJECT_NAME
    proof.run(proof.BIN / "plastic", "new", video, "-o", project, timeout=20)
    graphic = out / "green.tsx"
    graphic.write_text("export default ({width, height}) => <div style={{width, height, background:'lime'}} />;")
    proof.run(proof.BIN / "plastic", "graphic", project, graphic, "--at", "0", "--duration", "2", timeout=60)
    blue = out / "blue.mp4"
    proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi",
              "-i", "color=blue:s=320x180:r=24:d=2", "-c:v", "libx264",
              "-threads", "1", "-pix_fmt", "yuv420p", blue, timeout=20)
    proof.run(proof.BIN / "plastic", "media", "add", project, blue, "--id", "blank")
    gate_vision(proof, record_source=True)
    ui = UI(proof, proof.Editor())
    graphic_id = next(i["id"] for tr in ui.project()["tracks"] for i in tr["items"] if i["type"] == "code")
    source = ui.video()["items"][0]
    media = ui.project()["media"]
    person_path = (project / media[source["media"]]["path"]).resolve(strict=True)
    blank_path = (project / media["blank"]["path"]).resolve(strict=True)
    try:
        r5.seek(ui, .5)
        ui.seed({"op": "patch", "item": graphic_id, "set": {
            "unsupported": {"captionComposition": {"mode": "behind-subject", "fallback": "front"}},
        }})
        r5.ready(ui)
        ui.wait((out / "vision-started").is_file)

        def pixels(name):
            shot = r5.capture(ui, name)
            x, y, w, h = ui.geometry()["picture"]
            return [shot.rgb(x + w * u / 320, y + h * (180 - v) / 180)
                    for u, v in ((150, 95), (55, 90))]

        def green(rgb):
            # Window captures can carry the display profile rather than sRGB.
            return rgb[1] > 180 and rgb[1] - max(rgb[0], rgb[2]) > 110

        def painted(name, expected, seconds=30):
            last = None

            def sample():
                nonlocal last
                last = pixels(name)
                return last if tuple(map(green, last)) == expected else None

            try:
                return ui.wait(sample, seconds=seconds)
            except AssertionError as error:
                raise AssertionError(f"{name}: expected green pixels {expected}, got {last}") from error

        # The app sidecar can acknowledge an edit before the captured frame
        # includes the graphic. Wait for the expected pixels before release.
        front = painted("code-matte-fallback", (True, True))
        # Supersede the person revision before its blocked detector can run.
        ui.seed({"op": "patch", "item": source["id"], "set": {"media": "blank"}})
        assert r5.ready(ui)["shown_frame"] == 12
        (out / "vision-release").touch()
        sources = out / "vision-sources"
        def detected_sources():
            return [Path(path).resolve() for path in sources.read_text().splitlines()]

        ui.wait(lambda: blank_path in detected_sources(), seconds=120)
        assert detected_sources() == [blank_path], "the canceled revision ran Vision"
        painted("code-matte-new-revision-before-person", (True, True))

        # A third revision restores the person. It must get a new cutout
        # without changing any authored media or tracks.
        expected = json.loads((project / "project.json").read_bytes())
        [expected_source] = [item for track in expected["project"]["tracks"]
                             for item in track["items"] if item["id"] == source["id"]]
        assert expected_source["media"] == "blank"
        expected_source["media"] = source["media"]
        ui.seed({"op": "patch", "item": source["id"], "set": {"media": source["media"]}})

        ready = painted("code-matte-ready", (False, True), seconds=120)
        assert ui.app()["frame"] == ui.app()["shown_frame"] == 12
        assert not ui.app()["dirty"]
        matte = saved_code_matte(project, expected, source)
        assert detected_sources() == [blank_path, person_path]

        # A prepared mask must also disappear immediately when its source is
        # replaced by a no-person source on a newer revision at the same frame.
        ui.seed({"op": "patch", "item": source["id"], "set": {"media": "blank"}})
        r5.ready(ui)
        newest = painted("code-matte-replaced-source", (True, True))
        return {"before": front, "after": ready, "newest": newest, "frame": 12,
                "obsolete_revision_canceled": True, "saved_matte": matte.name,
                "authored_manifest_unchanged": True}
    finally:
        (out / "vision-release").touch()


CASES = {CODE_MATTE: code_matte, PRESET_SCOPE: preset_scope, STYLE_COPY: style_copy,
         TRANSCRIBE: transcribe, NO_MATTE: no_matte,
         NO_PERSON: lambda proof: subject_detection(proof, person=False),
         PERSON: lambda proof: subject_detection(proof, person=True)}
NAMES = set(CASES)


def run(proof, name):
    assert proof.CAPTURE_ONLY
    proof.require_workflow_idle()
    assert proof.run(proof.BIN / "plastic-preview", "--r4-proof-capability").strip() == "r4-proof"
    proof.step(name, None, lambda: (True, CASES[name](proof)), suite="gui3")
    raise RuntimeError(f"GUI3 proof did not record {name}")
