"""Prove that the editor applies the actual locally separated audio."""

import array
import math
import os
from pathlib import Path

import gui3_steps
import r5_gui_steps as r5
import u3_media_timeline as u3


def setup(proof):
    supplied = os.environ.get("PLASTIC_W2_SEPARATION_FIXTURE")
    runtime = Path("Library/Application Support/plastic/separation")
    source_home = os.environ.get("PLASTIC_GUI_SOURCE_HOME")
    assert supplied or source_home, "no source HOME for the separation runtime"
    source = Path(supplied) if supplied else Path(source_home) / runtime
    dest = Path.home() / runtime
    assert (source / "ready").is_file() and (source / "venv/bin/python").is_file(), (
        "run plastic audio separate --setup or set PLASTIC_W2_SEPARATION_FIXTURE "
        "to an installed scratch separation runtime"
    )
    dest.parent.mkdir(parents=True, exist_ok=True)
    proof.run("/bin/cp", "-cR", source.resolve(strict=True), dest, timeout=240)


def samples(proof, source, label):
    raw = proof.OUT / f"{label}.f32"
    proof.run("ffmpeg", "-nostdin", "-v", "error", "-i", source, "-t", "3",
              "-ac", "1", "-ar", "8000", "-c:a", "pcm_f32le", "-f", "f32le", raw)
    return array.array("f", raw.read_bytes())


def stem_content(samples, speech):
    # The fixture mixes known speech with two sustained tones.
    assert len(samples) == len(speech) == 24000
    energy = sum(value * value for value in samples)
    correlation = sum(x * y for x, y in zip(samples, speech)) / math.sqrt(
        energy * sum(value * value for value in speech))
    tones = math.sqrt(sum(sum(x * wave(i * hz * math.tau / 8000) for i, x in enumerate(samples)) ** 2
                          for hz in (185, 277) for wave in (math.sin, math.cos))) * 2 / len(samples)
    return correlation, tones


def separation(proof, split):
    setup(proof)
    bundle = proof.OUT / proof.PROJECT_NAME
    bundle.mkdir()
    speech = bundle / "speech.aiff"
    proof.run("/usr/bin/say", "-o", speech,
              "There is music behind this speech. Only this voice should remain after removing the music.")
    source = bundle / "speech-and-music.mp4"
    proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
              "color=blue:s=320x180:r=24:d=6",
              "-i", speech, "-f", "lavfi", "-i",
              "aevalsrc=0.3*sin(2*PI*185*t)+0.2*sin(2*PI*277*t):s=48000:d=6",
              "-filter_complex", "[1:a]volume=1.4[v];[v][2:a]amix=duration=longest:normalize=0[a]",
              "-map", "0:v", "-map", "[a]", "-t", "6", "-c:v", "libx264",
              "-threads", "2", "-pix_fmt", "yuv420p", "-c:a", "aac", source)
    ui = u3.owned_clip(proof, source)
    item = ui.video()["items"][0]["id"]
    speed = {"rate": 0.875, "source_end": 6 * r5.TICKS, "reverse": False}
    ui.seed({"op": "trim_start", "item": item, "start": r5.TICKS},
            {"op": "patch", "item": item, "set": {"audio": {"volume": 75}, "speed": speed}})
    before = ui.project()
    clip = ui.item(item)
    assert clip["speed"] == speed
    r5.seek(ui, 2)
    picture = ui.frame("before-separation", 2).pixels
    rms = u3.measure(ui, "original-mix", 2)
    u3.timeline_action(ui, "clip_menu", item=item)
    gui3_steps.control(ui, "timeline_split_vocals" if split else "timeline_remove_music")
    ui.wait(lambda: ui.app()["dirty"] or (ui.app()["status"] or "").startswith("Audio processing failed"), seconds=150)
    assert ui.app()["dirty"], ui.app()["status"]
    after = r5.save(ui)
    updated = ui.item(item)
    names = {id: media["name"] for id, media in after["media"].items()}

    if split:
        assert updated["audio"] is None and updated["media"] == clip["media"]
        tracks = [track for track in after["tracks"] if track["id"] not in {t["id"] for t in before["tracks"]}]
        assert len(tracks) == 2 and {t["kind"] for t in tracks} == {"audio"}
        sounds = [track["items"][0] for track in tracks]
        assert {names[sample["media"]] for sample in sounds} == {"vocals.wav", "no_vocals.wav"}
        for stem in sounds:
            assert all(stem[field] == clip[field] for field in ("start", "end", "src_in", "speed"))
            assert stem["gain"] == clip["audio"]
    else:
        assert names[updated["audio_source"]] == "no_music.wav"
        assert updated["media"] == clip["media"] and updated["audio"] == clip["audio"]
        assert updated["src_in"] == clip["src_in"] and updated["speed"] == clip["speed"]
        assert len(after["tracks"]) == len(before["tracks"])
    speech_reference = samples(proof, speech, "reference-voice")
    _, mixed_tones = stem_content(samples(proof, source, "reference-mix"), speech_reference)
    assert mixed_tones > 0.2
    for media_id in set(after["media"]) - set(before["media"]):
        wav = bundle / after["media"][media_id]["path"]
        assert wav.is_file() and wav.read_bytes()[:4] == b"RIFF"
        corr, tones = stem_content(samples(proof, wav, names[media_id]), speech_reference)
        if names[media_id] == "no_vocals.wav":
            assert abs(corr) < 0.25 and tones > 0.65 * mixed_tones, (corr, tones)
        else:
            assert corr > 0.75 and tones < 0.25 * mixed_tones, (corr, tones)
    processed = u3.measure(ui, "processed-mix", 2)
    assert rms > 0.06
    if split:
        assert 0.45 * rms < processed < 1.25 * rms, (rms, processed)
    else:
        assert 0.005 < processed < rms * 0.88, (rms, processed)
    assert ui.frame("after-separation", 2).pixels == picture
    r5.capture(ui, "separation-complete")

    def observe(phase):
        expected = rms if phase == "undo" else processed
        assert abs(u3.measure(ui, f"{phase}-separation", 2) - expected) < 0.003
        assert ui.frame(f"{phase}-separation-picture", 2).pixels == picture

    r5.history(ui, before, after, observe)
    r5.close(ui)
    return {"trim_and_gain_preserved": True, "original_mix_replaced": True,
            "input_rms": rms, "processed_rms": processed, "undo_redo_rendered": True}


CASES = {
    "w2-remove-background-music": lambda proof: separation(proof, False),
    "w2-separate-vocals": lambda proof: separation(proof, True),
}
