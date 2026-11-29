"""Render and history proofs for project-wide caption actions."""

import re


def register(case, changed_pixels, ticks):
    @case("caption-transcribe-local")
    def transcribe(ui):
        out = ui.proof.OUT
        project = out / ui.proof.PROJECT_NAME
        speech = out / "spoken-fixture.aiff"
        ui.proof.run("say", "-v", "Samantha", "-o", speech,
                     "The quick brown fox jumps over the lazy dog.", timeout=25)
        ui.proof.run(ui.proof.BIN / "plastic", "media", "add",
                     project, speech, "--id", "spoken-fixture")
        duration = ui.project()["media"]["spoken-fixture"]["duration"]
        ui.seed({"op": "add_track", "id": "speech", "name": "Speech", "kind": "audio", "index": 1},
                {"op": "insert", "track": "speech", "item": {
                    "id": "speech-clip", "name": "Proof speech", "type": "audio",
                    "media": "spoken-fixture", "src_in": 0, "start": 0, "end": duration,
                    "gain": {"volume": 100},
                }},
                {"op": "add_track", "id": "hand-captions", "name": "Edited captions", "kind": "caption", "index": 0},
                {"op": "insert", "track": "hand-captions", "item": {
                    "id": "hand-caption", "name": "Existing caption", "type": "caption",
                    "text": "Keep my edits", "words": [], "start": 0, "end": 4 * ticks,
                    "style": {"preset": "classic", "position": "top", "highlight": "#FFFFFF"},
                }})
        before = ui.project()
        original = ui.frame("hand-caption", 1)
        ui.click("caption_transcript")
        ui.wait(lambda: "transcript_caption_0" in ui.targets())
        ui.click("caption_transcribe")
        ui.wait(lambda: ui.app()["status"] == "Transcribing speech locally…")
        # Dispatch immediately, before this short fixture finishes transcribing.
        x, y = ui.wait(lambda: ui.targets().get("caption_transcribe_cancel"), seconds=3)
        ui.ed.drive("click", x, y, prime=False)
        ui.wait(lambda: ui.app()["status"] == "Transcription canceled")
        assert not ui.app()["dirty"] and ui.project() == before
        assert changed_pixels(original, ui.frame("transcription-canceled", 1)) <= 3

        offline = speech.with_suffix(".offline")
        speech.rename(offline)
        try:
            ui.click("caption_transcribe")
            ui.wait(lambda: (ui.app()["status"] or "").startswith("Transcription failed:"))
        finally:
            offline.rename(speech)
        assert not ui.app()["dirty"] and ui.project() == before
        assert changed_pixels(original, ui.frame("transcription-failed", 1)) <= 3

        ui.click("caption_transcribe")

        def completed():
            status = ui.app().get("status") or ""
            assert not status.startswith("Transcription failed:"), status
            return status == "Captions created" and ui.app()["dirty"]

        ui.wait(completed, seconds=140)
        ui.ed.save()
        after = ui.project()
        assert "hand-caption" not in {item["id"] for track in after["tracks"] for item in track["items"]}
        assert next(track for track in after["tracks"] if track["kind"] == "caption")["id"] == "hand-captions"
        captions = [item for track in after["tracks"] for item in track["items"] if item["type"] == "caption"]
        spoken = " ".join(item["text"] for item in captions)
        assert re.search(r"\bquick brown fox\b", spoken, re.IGNORECASE), spoken
        assert all(item["words"] for item in captions), captions
        at = (captions[0]["start"] + captions[0]["end"]) / (2 * ticks)
        generated = ui.frame("transcribed", at)
        samples = {}

        def compare(label):
            samples[label] = changed_pixels(generated, ui.frame(f"transcribed-{label}", at))

        ui.check_history(before, after, observe=compare)
        assert samples["undo"] > 25 and samples["redo"] <= 3, samples
        return {"spoken": spoken, "caption_count": len(captions), "changed_pixels": samples,
                "canceled_and_failed_renders_unchanged": True}
