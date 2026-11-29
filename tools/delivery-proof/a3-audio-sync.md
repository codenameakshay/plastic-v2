# A3 source-audio sync proof

The mah4 copy at `5f90363` matched the original 48 kHz voice at every
checkpoint. The full-duration check used all 995 planned audio segments,
`mix_to_wav`, and Plastic's H.264/AAC MP4 encoder with blank picture frames.
The file contained 153,050 video frames at 60 fps and 122,440,000 mixed
audio samples. Both streams started at zero. This verifies the
full-duration audio path, not the picture content of the original A3 file.

Each range used `plastic render --from T --to T+4 --size 320x180 --no-mattes`
on the unmodified project copy. The verifier uses each audible Voice item's
in-point, speed, and linked audio source (`audioSrc` in TSX). It compares
the two waveforms inside the item, away from cuts. For pitch-preserving
retimes, the reported source sample is the nominal source coordinate.
Positive lag means that the export audio is late.

| Checkpoint | Source sample at checkpoint | Full lag (samples) | Range lag (samples) |
| --- | ---: | ---: | ---: |
| 0:02 | 558384 | 0 | 0 |
| 0:30 | 5911056 | 0 | 0 |
| 10:00 | 63204720 | 0 | 0 |
| 21:00 | 114067440 | 0 | 0 |
| 33:00 | 165766176 | 0 | 0 |
| 42:00 | 207468240 | 0 | 0 |
| 21:15 (old A3 checkpoint) | 115788576 | 0 | 0 |
| 41:40 (old A3 checkpoint) | 205942656 | 0 | 0 |

On the same full MP4, the old input-side `ffmpeg -ss T -t 4 -i …` command
skipped 768, 0, and 512 native-rate samples at 0:30, 21:15, and 41:40.
At 8 kHz, the old comparison reported 16.0, 0.0, and 10.625 ms. The
last value reflects the 8 kHz resolution. The new verifier decodes
from the start and counts samples after AAC priming. It does not use
a second render as the reference. No mixer change or bisection was needed.

Three 15–25 s, 600-frame ProRes HQ exports matched byte for byte with CPU
rasterization in Chromium headless shell revision 1255. Each export used a
fresh code cache. Their SHA-256 is:
`686251dee216d025b83cee9af5c2ea94c23d840ea3345db2c10f427bafb4578b`.

To measure a completed full export, pass the saved project copy and MP4:

```sh
tools/delivery-proof/a3-job.sh sync "$project" "$full_mp4"
```

To measure a four-second range export, pass the original source WAV
and the timeline time where the range starts:

```sh
python3 -I tools/delivery-proof/a3_sync.py "$project" "$voice_wav" \
  "$range_mp4" --range --at 30
```

The verifier fails if any measured lag exceeds one sample. The synthetic
Cargo verifier requires exactly zero at a known onset near the start and
at a later onset, in both the full and range muxes:
`cargo:plastic-render::av_sync::full_and_range_aac_match_source_at_zero_samples`.

`a3-job.sh start` copies the mah4 project snapshot and starts a detached
export with an isolated home and cache. `a3-job.sh watch` uses that same
home and publishes proof only after the frame count, durations, and lag pass.
The proof and scratch overrides must stay below `.local/proofs` and
`.local/tmp-verify`, respectively. Start a new job if the saved receipt
predates the isolated home.
