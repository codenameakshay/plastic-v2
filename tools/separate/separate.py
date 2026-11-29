"""On-device dialogue/music separation and de-echo for plastic, on python-audio-separator.

    separate.py setup <models_dir>
    separate.py run <input> <out_dir> <dialogue|deecho> <models_dir>

`run` prints one JSON object on stdout: {"dialogue": path|null, "music": path|null, "cleaned": path|null}.
Every output is a 48 kHz stereo pcm_s16le WAV with exactly the input's length (in 48 kHz samples), so it is
sample-aligned with the input. Progress and logs go to stderr.
"""

import json
import logging
import os
import subprocess
import sys
import tempfile

MODELS = {
    # BS-Roformer (viperx, vocals SDR 12.97): separates speech from a music bed.
    "dialogue": "model_bs_roformer_ep_317_sdr_12.9755.ckpt",
    # UVR VR-arch de-echo + de-reverb by FoxJoy.
    "deecho": "UVR-DeEcho-DeReverb.pth",
}
# Separator stem label (lowercased) -> our output key, per mode.
STEMS = {
    "dialogue": {"vocals": "dialogue", "instrumental": "music"},
    "deecho": {"no reverb": "cleaned"},
}
MODEL_RATE = 44100
# The model sees the mix 6 dB down and the stems come back up 6 dB, so no stem trips the separator's peak limiter.
HEADROOM = 2.0


def ffmpeg(*args):
    p = subprocess.run(["ffmpeg", "-nostdin", "-hide_banner", "-v", "error", "-y", *args], capture_output=True, text=True)
    if p.returncode != 0:
        raise SystemExit(f"ffmpeg failed: {p.stderr.strip()[-2000:]}")


def separator(models_dir, out_dir=None):
    from audio_separator.separator import Separator

    return Separator(
        log_level=logging.WARNING,
        model_file_dir=models_dir,
        output_dir=out_dir,
        output_format="WAV",
        # Peak normalisation only scales stems above 1.0; HEADROOM keeps them below it so stems keep the input's level.
        normalization_threshold=1.0,
        use_soundfile=True,
    )


def setup(models_dir):
    sep = separator(models_dir)
    for mode, model in MODELS.items():
        print(f"loading {mode} model {model}", file=sys.stderr, flush=True)
        sep.load_model(model)


def run(src, out_dir, mode, models_dir):
    if mode not in MODELS:
        raise SystemExit(f"unknown mode {mode}: use dialogue or deecho")
    os.makedirs(out_dir, exist_ok=True)
    import soundfile as sf

    with tempfile.TemporaryDirectory(prefix="plastic-separate-") as tmp:
        # The 48 kHz length is the alignment target; the model runs at 44.1 kHz on float input (stems inherit FLOAT).
        ref = os.path.join(tmp, "ref48.wav")
        ffmpeg("-i", src, "-map", "0:a:0", "-ac", "2", "-ar", "48000", "-c:a", "pcm_f32le", ref)
        n48 = sf.info(ref).frames
        if n48 == 0:
            raise SystemExit("input has no audio samples")
        model_in = os.path.join(tmp, "mix.wav")
        # One second of trailing silence: the VR (de-echo) model drops the last partial window (~500 samples), so
        # the pad absorbs that and the real tail survives. Start latency is zero for both models (impulse-tested).
        ffmpeg("-i", ref, "-af", f"volume={1 / HEADROOM},aresample={MODEL_RATE},apad=pad_len={MODEL_RATE}",
               "-c:a", "pcm_f32le", model_in)
        n44 = sf.info(model_in).frames - MODEL_RATE

        sep = separator(models_dir, os.path.join(tmp, "stems"))
        sep.load_model(MODELS[mode])
        print(f"separating ({mode}) on {sep.torch_device}", file=sys.stderr, flush=True)
        files = sep.separate(model_in)

        result = {"dialogue": None, "music": None, "cleaned": None}
        for f in files:
            path = f if os.path.isabs(f) else os.path.join(tmp, "stems", f)
            label = os.path.basename(path).split("_(", 1)[-1].split(")", 1)[0].lower()
            key = STEMS[mode].get(label)
            if key is None:
                continue
            got = sf.info(path)
            if got.samplerate != MODEL_RATE or got.frames < n44:
                raise SystemExit(f"model returned {got.frames} samples at {got.samplerate} Hz, expected {n44}+ at {MODEL_RATE}")
            out = os.path.join(out_dir, f"{key}.wav")
            # Back to 48 kHz and cut to the input's exact length (apad only guards a rounding shortfall).
            ffmpeg("-i", path, "-af", f"volume={HEADROOM},aresample=48000,apad=whole_len={n48},atrim=end_sample={n48}",
                   "-ac", "2", "-c:a", "pcm_s16le", out + ".tmp.wav")
            os.replace(out + ".tmp.wav", out)
            result[key] = out
        missing = [k for k in STEMS[mode].values() if result[k] is None]
        if missing:
            raise SystemExit(f"model gave no {missing} stem; got {files}")
        print(json.dumps(result))


if __name__ == "__main__":
    a = sys.argv[1:]
    if a[:1] == ["setup"] and len(a) == 2:
        setup(a[1])
    elif a[:1] == ["run"] and len(a) == 5:
        run(*a[1:])
    else:
        raise SystemExit(__doc__)
