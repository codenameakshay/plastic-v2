"""Round-17 transcript and Insights recovery proof at wide and compact sizes."""

from pathlib import Path

import r5_gui_steps as r5
import u3_media_timeline as u3
from ui_steps import UI


STEP = "r17-analysis-recovery"


def _capture_sizes(ui, prefix, require_targets, copy=None):
    original = ui.geometry()["viewport"]
    evidence = {}
    try:
        for name, size in (("wide", (1280, 901)), ("compact", (840, 560))):
            ui.ed.drive("resize", *size)
            ui.wait(lambda: ui.geometry()["viewport"] == list(size))
            if prefix.startswith("r17-transcript") and "caption_transcribe" not in ui.targets():
                ui.click("rail_captions")
            if prefix.startswith("r17-insights") and "library_insights_back" not in ui.targets():
                ui.click("toggle_library")
            path = ui.proof.OUT / f"{prefix}-{name}.png"
            ui.ed.drive("shot", path)
            if copy:
                assert copy in ui.targets(), (prefix, name, "recovery text is clipped")
            require_targets(name)
            evidence[name] = list(size)
    finally:
        ui.ed.drive("resize", *original)
        ui.wait(lambda: ui.geometry()["viewport"] == original)
    return evidence


def exercise(proof):
    """Check setup errors, retained transcript rows, and speech-only Insights retry."""
    bundle = proof.OUT / proof.PROJECT_NAME
    bundle.mkdir()
    source = bundle / "analysis-source.mp4"
    r5.fixture(proof, source, tone=True)
    ui = u3.owned_clip(proof, source)
    retry_release = proof.OUT / "insight-retry-release"
    model = (Path.home() / "Library/Application Support/plastic/models/"
             / "ggml-large-v3-turbo-q5_0.bin")
    assert not model.exists(), "isolated proof HOME unexpectedly contains a Whisper model"
    model.parent.mkdir(parents=True, exist_ok=True)

    # Seed an existing row so setup failures cannot replace or hide user captions.
    ops = proof.OUT / "seed-caption.json"
    ops.write_text('[{"op":"insert","track":"Captions","item":{"id":"keep",'
                   '"type":"caption","name":"Keep edits","text":"Keep my edits",'
                   '"words":[],"start":705600000,"end":2822400000,'
                   '"style":{"preset":"classic","highlight":"#FFFFFF"}}}]')
    proof.run(proof.BIN / "plastic", "edit", bundle, "--ops", ops)
    ui.wait(lambda: any(item["id"] == "keep" for track in ui.project()["tracks"]
                        for item in track["items"]))
    missing_source = bundle / "analysis-source-offline.mp4"
    ui.click("rail_captions")
    ui.wait(lambda: "transcript_caption_0" in ui.targets())
    ui.click("caption_transcribe")
    ui.wait(lambda: "Whisper model not installed" in (ui.app().get("status") or ""), seconds=60)

    def transcript_ready(name):
        targets = ui.targets()
        assert "transcript_caption_0" in targets and "caption_transcribe" in targets, (name, targets)
        assert "Whisper model not installed" in (ui.app().get("status") or "")

    try:
        transcript_sizes = _capture_sizes(
            ui, "r17-transcript-model-missing", transcript_ready, "transcript-whisper-setup")
        # The action on this recovery card downloads the local model now; the
        # cancellable download and retry are exercised by r18-whisper-setup.

        ui.ed.quit()
        ui = UI(proof, proof.Editor())
        ui.wait(lambda: ui.app()["shown_frame"] == ui.app()["frame"])
        source.rename(missing_source)
        ui.click("rail_captions")
        ui.wait(lambda: "caption_transcribe" in ui.targets())
        ui.click("caption_transcribe")
        ui.wait(lambda: (s := ui.app().get("status") or "")
                and "missing" in s.lower() and "Whisper model not installed" not in s, seconds=60)

        def transcript_media_missing(name):
            targets = ui.targets()
            status = ui.app().get("status") or ""
            assert "transcript_caption_0" in targets and "caption_transcribe" in targets, (name, targets)
            assert "missing" in status.lower() and "Whisper model not installed" not in status, status

        media_sizes = _capture_sizes(
            ui, "r17-transcript-media-missing", transcript_media_missing, "transcript-media-relink")
        missing_source.rename(source)
        ui.click("transcript_caption_0")
        ui.wait(lambda: ui.app()["selection"] == "keep" and ui.app()["shown_frame"] == 24)

        # First exercise the Insights setup state with no model, but keep the media online.
        # A failing speech analyzer must not evict successfully analyzed Visual hits.
        wrapper = proof.OUT / "chat-bin" / "whisper-cli"
        wrapper.parent.mkdir(parents=True, exist_ok=True)
        wrapper.write_text("""#!/bin/sh
scratch=${0%/chat-bin/whisper-cli}
touch "$scratch/insight-retry-started"
i=0
while [ ! -e "$scratch/insight-retry-release" ] && [ "$i" -lt 240 ]; do
    /bin/sleep 0.05
    i=$((i + 1))
done
printf '%s\\n' 'Deliberate Speech analysis failure' >&2
exit 1
""")
        wrapper.chmod(0o700)
        media_id = next(ident for ident, media in ui.project()["media"].items()
                        if Path(media["path"]).name == source.name)
        ui.ed.input.event("insights_fixture", media=media_id)
        retry = f"insight-retry-{media_id}-speech"
        visual_rows = {f"insight-segment_{index}" for index in range(3)}
        ui.wait(lambda: retry in ui.targets() and visual_rows <= ui.targets().keys())

        def insight_ready(name):
            targets = ui.targets()
            rows = {target for target in targets if target.startswith("insight-segment_")}
            assert retry in targets and rows <= visual_rows, (name, targets)
            if name == "wide":
                assert rows == visual_rows, (name, targets)
            assert f"insight-retry-{media_id}-visual" not in targets, targets

        insight_sizes = _capture_sizes(ui, "r17-insights-model-missing", insight_ready, "insights-whisper-setup")

        # The retry action is Speech-scoped. Keep the analyzer blocked so rows can be
        # checked while work is in flight, then verify they remain after its failure.
        visual_cache = bundle / ".plastic/transcripts/visual"
        assert not visual_cache.exists()
        ui.click(retry)
        ui.wait(lambda: retry in ui.targets() and visual_rows <= ui.targets().keys())
        insight_retry_sizes = _capture_sizes(
            ui, "r17-insights-model-missing-after-retry", insight_ready, "insights-whisper-setup")

        model.touch()
        ui.click(retry)
        try:
            ui.wait((proof.OUT / "insight-retry-started").is_file, seconds=15)
            def insight_pending(name):
                targets = ui.targets()
                assert retry not in targets, (name, targets)
                if name == "wide":
                    assert visual_rows <= targets.keys(), (name, targets)
            _capture_sizes(ui, "r17-insights-retry-pending", insight_pending)
        finally:
            retry_release.touch()
        ui.wait(lambda: retry in ui.targets() and visual_rows <= ui.targets().keys(), seconds=30)
        assert not visual_cache.exists(), "Speech retry ran the Visual analyzer"
        _capture_sizes(ui, "r17-insights-retry-failed", insight_ready)

        # A missing source is a distinct actionable condition in Insights as well.
        source.rename(missing_source)
        ui.click(retry)
        insight_media_sizes = _capture_sizes(
            ui, "r17-insights-media-missing", insight_ready, "insights-media-relink")
        missing_source.rename(source)
    finally:
        retry_release.touch()
        model.unlink(missing_ok=True)
        if missing_source.exists() and not source.exists():
            missing_source.rename(source)
        ui.ed.quit()

    return {"transcript_model_missing": transcript_sizes,
            "transcript_model_setup_action": "download model; exercised offline in r18-whisper-setup",
            "transcript_media_missing": media_sizes,
            "insights_partial_results": insight_sizes,
            "insights_model_missing_after_retry": insight_retry_sizes,
            "insights_media_missing": insight_media_sizes,
            "visible_layout_verified": True,
            "speech_retry_preserved_visual_rows": True,
            "insights_media_missing_distinguished": True}
