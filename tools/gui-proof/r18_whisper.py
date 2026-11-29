"""Offline proof of first-run Whisper download, cancellation, retry and caption retention."""

import hashlib
import os
import re
from pathlib import Path

import r5_gui_steps as r5
from ui_steps import UI


STEP = "r18-whisper-setup"


def _caption(project, ident):
    return next(item for track in project["tracks"] for item in track["items"]
                if item["id"] == ident)


def exercise(proof):
    old_name, old_at = proof.PROJECT_NAME, proof.AT
    proof.PROJECT_NAME, proof.AT = "r18-whisper-setup.plastic", 1
    bundle = proof.OUT / proof.PROJECT_NAME
    bundle.mkdir()
    source = bundle / "source.mp4"
    r5.fixture(proof, source, tone=True)
    proof.run(proof.BIN / "plastic", "new", source, "-o", bundle)

    fixture = proof.OUT / "whisper-model-fixture.bin"
    fixture.write_bytes(b"offline-whisper-fixture\0" * 131_072)
    fixture_size = fixture.stat().st_size
    fixture_sha256 = hashlib.sha256(fixture.read_bytes()).hexdigest()
    ready = proof.OUT / "whisper-transfer-ready"
    release = proof.OUT / "whisper-transfer-release"
    wrapper = proof.OUT / "chat-bin" / "whisper-cli"
    wrapper.parent.mkdir(parents=True, exist_ok=True)
    wrapper.write_text("""#!/bin/sh
set -eu
prefix=
model=
while [ "$#" -gt 0 ]; do
    case "$1" in
        -of) shift; prefix=$1 ;;
        -m) shift; model=$1 ;;
    esac
    shift
done
test -n "$prefix"
if [ ! -f "$model" ]; then
    printf '%s\\n' "Whisper model not installed: $model" >&2
    exit 1
fi
printf '%s' '{"result":{"language":"en"},"transcription":[{"text":" offline transcript","offsets":{"from":0,"to":900}}]}' > "$prefix.json"
""")
    wrapper.chmod(0o700)

    ops = proof.OUT / "seed-caption.json"
    ops.write_text('[{"op":"insert","track":"Captions","item":{"id":"keep",'
                   '"type":"caption","name":"Keep edits","text":"Keep my edits",'
                   '"words":[],"start":0,"end":2822400000,'
                   '"style":{"preset":"classic","highlight":"#FFFFFF"}}}]')
    proof.run(proof.BIN / "plastic", "edit", bundle, "--ops", ops)
    before = proof.project()
    original = _caption(before, "keep")

    env_keys = ("PLASTIC_PROOF_WHISPER_FAKE", "PLASTIC_PROOF_WHISPER_SOURCE",
                "PLASTIC_PROOF_WHISPER_READY", "PLASTIC_PROOF_WHISPER_RELEASE",
                "PLASTIC_PROOF_WHISPER_SIZE", "PLASTIC_PROOF_WHISPER_SHA256")
    old_env = {key: os.environ.get(key) for key in env_keys}
    os.environ.update({
        "PLASTIC_PROOF_WHISPER_FAKE": "1",
        "PLASTIC_PROOF_WHISPER_SOURCE": str(fixture),
        "PLASTIC_PROOF_WHISPER_READY": str(ready),
        "PLASTIC_PROOF_WHISPER_RELEASE": str(release),
        "PLASTIC_PROOF_WHISPER_SIZE": str(fixture_size),
        "PLASTIC_PROOF_WHISPER_SHA256": fixture_sha256,
    })
    ui = None
    home = os.environ.get("HOME")
    model = (Path(home) / "Library/Application Support/plastic/models/ggml-large-v3-turbo-q5_0.bin"
             if home else None)
    model_existed_before = model.exists() if model else False
    try:
        assert model and not model_existed_before, "proof HOME unexpectedly contains a Whisper model"
        ui = UI(proof, proof.Editor())
        ui.wait(lambda: ui.app()["shown_frame"] == ui.app()["frame"])
        ui.click("rail_captions")
        ui.wait(lambda: "transcript_caption_0" in ui.targets())
        ui.click("caption_transcribe")
        ui.wait(lambda: "Whisper model not installed" in (ui.app().get("status") or ""), seconds=60)
        assert _caption(ui.project(), "keep") == original

        ui.click("caption_transcribe")
        ui.wait(lambda: ready.is_file())
        assert "caption_transcribe_cancel" in ui.targets()
        assert "Downloading local speech model" in (ui.app().get("status") or "")
        assert _caption(ui.project(), "keep") == original
        release.touch()
        progress = ui.wait(lambda: re.search(r"Downloading local speech model… ([1-9][0-9]?)%",
                                             ui.app().get("status") or ""))
        ui.ed.drive("click", *ui.targets()["caption_transcribe_cancel"], prime=False)
        ui.wait(lambda: "download canceled" in (ui.app().get("status") or "").lower())
        ui.wait(lambda: {"caption_transcribe", "transcript-whisper-retry", "notice_details"} <= ui.targets().keys())
        assert _caption(ui.project(), "keep") == original
        assert not model.exists(), "canceled transfer installed a partial model"
        ui.wait(lambda: not list(model.parent.glob(".ggml-large-v3-turbo-q5_0.bin.*.partial")), seconds=5)

        ready.unlink(missing_ok=True)
        release.unlink(missing_ok=True)
        ui.click("caption_transcribe")
        ui.wait(lambda: ready.is_file())
        release.touch()
        ui.wait(lambda: (ui.app().get("status") or "") == "Captions created", seconds=60)
        assert model.stat().st_size == fixture_size and hashlib.sha256(model.read_bytes()).hexdigest() == fixture_sha256
        assert ui.app()["dirty"]
        ui.ed.save()
        after = ui.project()
        retained = _caption(after, "keep")
        assert retained == original, "setup recovery changed the existing caption"
        caption_tracks = [track for track in after["tracks"] if track["kind"] == "caption"]
        assert len(caption_tracks) == 2, caption_tracks
        generated = [item for track in caption_tracks for item in track["items"] if item["id"] != "keep"]
        assert generated and all("offline transcript" in item["text"].lower() for item in generated), generated
        assert "transcript_caption_0" in ui.targets() and "transcript_caption_1" in ui.targets()
        ui.capture("whisper-setup-preserved-captions")
        return {"cancelled_partial_not_installed": True, "retry_completed_transcription": True,
                "progress_before_cancel_percent": int(progress.group(1)), "new_caption_count": len(generated),
                "existing_caption_id": retained["id"], "existing_caption_unchanged": True,
                "new_caption_track": caption_tracks[-1]["name"],
                "fixture_size": fixture_size,
                "fixture_sha256": fixture_sha256}
    finally:
        release.touch()
        if ui:
            ui.ed.quit()
        if model and not model_existed_before and model.exists():
            model.unlink()
        for key, value in old_env.items():
            if value is None:
                os.environ.pop(key, None)
            else:
                os.environ[key] = value
        proof.PROJECT_NAME, proof.AT = old_name, old_at
