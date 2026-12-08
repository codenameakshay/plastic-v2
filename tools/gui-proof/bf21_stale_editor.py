import hashlib
import json
import os
from pathlib import Path

import r5_gui_steps as r5
from ui_steps import UI


STEP = "bf21-stale-editor"
FUTURE_ATTR = "bf21_future_optical_tilt"
FUTURE_VALUE = 12.5
SOURCE_ATTR = "bf21SourceMetadata"
SOURCE_VALUE = {"stops": [1, None, {"label": "kept"}]}


def manifest(bundle):
    return bundle / "project.json"


def clip(project):
    return next(item for track in project["tracks"] for item in track["items"] if item["id"] == "clip")


def revision(data):
    return hashlib.sha256(data).hexdigest()[:12]


def publish(path, data):
    staged = path.with_suffix(".bf21-pending")
    staged.write_bytes(data)
    staged.replace(path)


def snapshot(proof, bundle):
    ident = max(proof.COMMAND_ID, int(proof.app().get("last_command") or 0)) + 1
    reply = bundle / ".plastic" / f"live-look-{ident}"
    reply.mkdir(mode=0o700)
    path = reply / "snapshot.json"
    path.touch(mode=0o600)
    state = proof.command("snapshot", wait_for_render=False)
    assert state["last_command"] == ident and not state.get("command_error"), state
    proof.wait_for(lambda: path.stat().st_size > 0)
    return json.loads(path.read_bytes())[1]


def durable_files(bundle):
    ignored = {"app.json", "command.json", "editor.log"}
    paths = []
    for path in bundle.rglob("*"):
        if not path.is_file():
            continue
        relative = path.relative_to(bundle)
        if relative.parts[:1] == (".plastic",):
            name = relative.name
            if name in ignored or name.startswith(".command-") or any(
                part.startswith("live-look-") for part in relative.parts
            ):
                continue
        paths.append(path)
    return {str(path.relative_to(bundle)): path.read_bytes() for path in sorted(paths)}


def canonical_files(bundle):
    """Snapshot project state while excluding editor-owned leases and caches."""
    paths = []
    for path in bundle.rglob("*"):
        if not path.is_file():
            continue
        relative = path.relative_to(bundle)
        if relative.parts == ("project.json",) or relative.parts == ("timeline.tsx",):
            paths.append(path)
        elif relative.parts[0] == ".revs":
            paths.append(path)
        elif relative.parts[0] == ".project-transaction.json" or relative.parts[0].startswith(
            ".timeline.tsx.txn-"
        ):
            paths.append(path)
    return {str(path.relative_to(bundle)): path.read_bytes() for path in sorted(paths)}


def exercise(proof):
    assert proof.CAPTURE_ONLY
    proof.PROJECT_NAME = "bf21-stale-editor.plastic"
    proof.AT = 0.5
    cli = proof.BIN / "plastic"
    successor = Path(os.environ["PLASTIC_BF21_NEXT_EDITOR"]).resolve(strict=True)
    assert not successor.samefile(proof.BIN / "plastic-preview")
    for binary in (proof.BIN / "plastic-preview", successor):
        assert proof.run(binary, "--r4-proof-capability", timeout=5).strip() == "r4-proof"
    bundle = proof.OUT / proof.PROJECT_NAME
    fixture = proof.OUT / "source.mp4"
    proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
              "testsrc2=s=320x180:r=30:d=2", "-c:v", "libx264", "-threads", "1", fixture, timeout=30)
    proof.run(cli, "new", fixture, "-o", bundle, timeout=30)

    editor = proof.Editor()
    try:
        initial = proof.app()["revision"]
        source = bundle / "timeline.tsx"
        original = source.read_text()
        existing = ("colorGrading=", "playbackDirection=", "playbackSpeed=", "borderRadius=")
        amended = "\n".join(line for line in original.splitlines() if not line.lstrip().startswith(existing))
        assert 'id="clip"' in amended
        amended = amended.replace('id="clip"', 'id="clip"\n        '
            'colorGrading={{"exposure":0.25}}\n        playbackDirection="reverse"\n        '
            'playbackSpeed={0.75}\n        borderRadius={17}\n        '
            f'{SOURCE_ATTR}={{{json.dumps(SOURCE_VALUE)}}}', 1)
        edited = proof.OUT / "legacy-attribute.tsx"
        edited.write_text(amended)
        proof.run(cli, "source", "apply", bundle, edited, timeout=30)
        current = revision(manifest(bundle).read_bytes())
        compatible_manifest = manifest(bundle).read_bytes()
        compatible_source = source.read_bytes()
        assert current != initial
        proof.wait_for(lambda: proof.app()["revision"] == current)
        saved = clip(proof.project())
        live = clip(snapshot(proof, bundle))
        for item in (saved, live):
            assert item["look"]["color"]["sliders"]["exposure"] == 0.25, item
            assert item["look"]["radius_px"] == 17, item
            assert item["speed"]["rate"] == 0.75 and item["speed"]["reverse"], item
            assert item["unsupported"][SOURCE_ATTR] == SOURCE_VALUE, item

        future = json.loads(manifest(bundle).read_bytes())
        clip(future["project"])["look"][FUTURE_ATTR] = FUTURE_VALUE
        future_bytes = json.dumps(future).encode()
        expected = revision(future_bytes)
        candidate = proof.OUT / "candidate.plastic"
        candidate.mkdir()
        manifest(candidate).write_bytes(future_bytes)
        projected = proof.run(cli, "source", "print", candidate, "--tsx", timeout=20)
        assert FUTURE_ATTR in projected and f"// plastic:rev {expected}" in projected
        publish(source, projected.encode())
        publish(manifest(bundle), future_bytes)

        blocked = proof.wait_for(lambda: state if (state := proof.app()).get("read_only") else None)
        assert blocked["revision"] == current and "Restart to update" in blocked["status"], blocked
        assert not blocked["dirty"], blocked
        captured = proof.OUT / "restart-to-update.png"
        editor.drive("shot", captured)
        vision = proof.OUT / "ocr-input.json"
        vision.write_text(json.dumps([captured.name]))
        labels = json.loads(proof.run("swift", proof.ROOT / "tools/vision/labels.swift", vision, timeout=60))
        assert any("restart to update" in text.lower() for text in labels[0]["text"]), labels
        untouched = durable_files(bundle)
        proof.command("reload")
        for action in ("add_title", "save", "undo", "redo"):
            state = proof.command("editor_action", action=action)
            assert state["read_only"] and not state["dirty"] and state["revision"] == current, state
            assert "read-only" in state.get("command_error", ""), state
        assert clip(snapshot(proof, bundle)) == live
        assert durable_files(bundle) == untouched

        # Once incompatible, returning the disk to the exact compatible bytes
        # must not make this process writable again or let Reload/Save adopt it.
        publish(source, compatible_source)
        publish(manifest(bundle), compatible_manifest)
        compatible_bytes = durable_files(bundle)
        proof.command("reload")
        state = proof.command("editor_action", action="save")
        assert state["read_only"] and state["revision"] == current, state
        assert durable_files(bundle) == compatible_bytes
        # Restore the future project for the successor process below.
        publish(source, projected.encode())
        publish(manifest(bundle), future_bytes)
        r5.close(UI(proof, editor))
    finally:
        editor.quit()

    assert durable_files(bundle) == untouched
    successor_state = canonical_files(bundle)
    editor = proof.Editor(executable=successor)
    try:
        ui = UI(proof, editor)
        state = r5.ready(ui)
        assert state["revision"] == expected and not state.get("read_only"), state
        successor_clip = clip(snapshot(proof, bundle))
        assert successor_clip["look"][FUTURE_ATTR] == FUTURE_VALUE, successor_clip
        assert canonical_files(bundle) == successor_state
        editor.drive("shot", proof.OUT / "successor-open.png")
        r5.close(ui)
    finally:
        editor.quit()
    assert canonical_files(bundle) == successor_state

    return {"compatible_reload_preserved_grade_rate_direction_radius_and_source_metadata": True,
            "rendered_restart_banner": True, "blocked_revision": expected,
            "live_revision_unchanged": current, "project_source_history_and_draft_unchanged": True,
            "successor_loaded_future_attribute": True,
            "old_editor_remained_sticky_read_only_after_compatible_restore": True}
