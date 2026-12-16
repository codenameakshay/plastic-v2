#!/usr/bin/env python3
"""Generate a self-contained synthetic .plastic benchmark project matching a real long-form tutorial project.

Creates deterministic 1080p30 HEVC/H.264 camera media, 48kHz stereo WAV audio,
a 132x132 brand logo PNG, and a .plastic bundle with:
  - Video (Camera): contiguous cuts alternating scale 1.0/1.12, flip_x, color sliders
  - V4 (Code graphics): ~82% coverage across chains with assets.cam circular PiP bubble,
    SVG #houseGrade filter, drift, sparkle, damped springs -> static holds, discrete cue
    reveals, rolling counters, SVG stroke animations, and Inter + Menlo typography
  - Captions: bold preset captions with word-level timings
  - critical-frames.json: deterministic frame indices for buckets A-F verification

Usage:
  python3 tools/export-bench/gen_synthetic.py --out /tmp/plastic-bench-baseline/synth-60s.plastic --duration 60
  python3 tools/export-bench/gen_synthetic.py --out /tmp/plastic-bench-baseline/synth-788s.plastic --preset full
"""

import argparse
import json
import math
import shutil
import subprocess
import sys
from pathlib import Path

FLICKS_PER_SEC = 705_600_000


def flicks(sec: float) -> int:
    return int(round(sec * FLICKS_PER_SEC))


def make_code_source(chain_idx: int, chain_dur: float, pieces: list, seed: int) -> str:
    """Return a pure HTML/CSS/SVG React component (0 imports, clean plastic lint)
    reproducing a real project's shared code-kit patterns."""
    chain_json = json.dumps({
        "D": round(chain_dur, 4),
        "face": {"x": 865, "y": 557, "size": 502},
        "pieces": pieces,
        "modes": [{"t": 0.0, "bub": False}, {"t": 0.0, "bub": True}, {"t": round(max(0.5, chain_dur - 0.7), 4), "bub": False}],
    })
    accents = ["#ff894b", "#6ba6f5", "#5dcf79", "#e46c97", "#f2c14e", "#9b8cf5"]
    accent1 = accents[chain_idx % len(accents)]
    accent2 = accents[(chain_idx + 2) % len(accents)]
    has_sparkle = (chain_idx % 3) != 2  # ~67% of chains have sparkle breathing
    title_text = f"Pipeline Stage {chain_idx + 1:02d}: Motion & Hold Stress"
    stat_a = 120 + (chain_idx * 37) % 850
    stat_b = 12 + (chain_idx * 19) % 86

    return f'''export default function Graphic({{ time, width, height, assets }}) {{
  const CHAIN = {chain_json};
  const C = {{
    base: '#0b0e15', raised: '#141925', overlay: '#1c2230',
    hair: 'rgba(255,255,255,0.08)', hair2: 'rgba(255,255,255,0.16)',
    text: '#f3f5fa', dim: '#a3abbd', faint: '#687086',
    a1: '{accent1}', a2: '{accent2}',
  }};
  const F = 'Inter, sans-serif';
  const M = 'Menlo, monospace';
  const BUB = {{ cx: 1738, cy: 898, r: 150 }};
  const OPTICAL = {{ x: 860, y: 470 }};
  const clamp = (x, a = 0, b = 1) => Math.max(a, Math.min(b, x));
  const eOut = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const eIO = (x) => {{ const t = clamp(x); return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2; }};
  const p = (t0, d = 0.45) => eOut((time - t0) / d);
  const spring = (t0, {{ d = 0.65, bounce = 0.14 }} = {{}}) => {{
    const x = time - t0;
    if (x <= 0) return 0;
    const w = 10 / Math.max(0.15, d);
    const z = clamp(1 - bounce * 2.2, 0.35, 0.95);
    const wd = w * Math.sqrt(1 - z * z);
    return 1 - Math.exp(-z * w * x) * (Math.cos(wd * x) + (z / Math.sqrt(1 - z * z)) * Math.sin(wd * x));
  }};
  const ent = (t0, {{ y = 18, d = 0.55, sp = false }} = {{}}) => {{
    const k = sp ? spring(t0, {{ d }}) : p(t0, d);
    const op = clamp((time - t0) / Math.min(0.28, d), 0, 1);
    return {{ opacity: op, transform: `translate3d(0, ${{((1 - k) * y).toFixed(3)}}px, 0)` }};
  }};
  const drift = (t0, t1, amt = 0.018) => 1 + amt * clamp((time - t0) / Math.max(0.5, t1 - t0), 0, 1);
  const roll = (target, t0, d = 0.7) => {{
    const k = eOut((time - t0) / d);
    return Math.round(target * k).toString();
  }};

  // Camera bubble shrink-in (0..0.55s), steady bubble, grow-out (D-0.7..D)
  const CAM_D = 0.55;
  const shrinkK = eIO(time / CAM_D);
  const growK = time >= CHAIN.D - 0.7 ? eIO((time - (CHAIN.D - 0.7)) / CAM_D) : 0;
  const bubK = clamp(shrinkK - growK, 0, 1);

  const curW = 1920 + (BUB.r * 2 - 1920) * bubK;
  const curH = 1080 + (BUB.r * 2 - 1080) * bubK;
  const curX = (BUB.cx - BUB.r) * bubK;
  const curY = (BUB.cy - BUB.r) * bubK;
  const curR = BUB.r * bubK;

  // Discrete cues spaced across chain so we get clear holds + crisp cue edges
  const cue1 = 0.6;
  const cue2 = 2.4;
  const cue3 = 5.2;
  const cue4 = 8.0;
  const cue5 = 11.5;

  const push = drift(0.6, Math.max(2.0, CHAIN.D - 0.7), 0.018);
  const vx = OPTICAL.x + (960 - OPTICAL.x) / push;
  const vy = OPTICAL.y + (540 - OPTICAL.y) / push;
  const worldTx = `translate3d(${{(960 - vx * push).toFixed(3)}}px, ${{(540 - vy * push).toFixed(3)}}px, 0) scale(${{push.toFixed(5)}})`;

  // Progress bar + SVG dashoffset
  const barK = time < cue2 ? 0 : time < cue3 ? 0.42 * p(cue2, 0.65) : 0.42 + 0.46 * p(cue3, 0.75);
  const dashLen = 620;
  const dashOff = dashLen * (1 - p(cue2 + 0.15, 0.85));

  // Typing log line at cue3
  const logFull = "bench: frame-exact composite verified @ 60fps";
  const logChars = time < cue3 ? 0 : Math.min(logFull.length, Math.floor((time - cue3) * 42));
  const sparkOp = {'(0.62 + 0.38 * Math.sin(time * 2.6))' if has_sparkle else '0.85'};

  // Instant swap at cue4 (tests 1-frame edge accuracy)
  const badgeLabel = time < cue4 ? "PHASE A · WARMUP" : time < cue5 ? "PHASE B · ACTIVE" : "PHASE C · HOLD";
  const badgeTone = time < cue4 ? C.a1 : C.a2;

  const houseLut = "0.000 0.036 0.088 0.155 0.233 0.320 0.413 0.509 0.605 0.699 0.789 0.873 0.946 1.000";

  return (
    <div style={{{{ position: 'absolute', inset: 0, background: C.base, fontFamily: F, color: C.text, overflow: 'hidden', WebkitFontSmoothing: 'antialiased' }}}}>
      <svg width="0" height="0" style={{{{ position: 'absolute' }}}}>
        <defs>
          <filter id="houseGrade" colorInterpolationFilters="sRGB">
            <feComponentTransfer>
              <feFuncR type="table" tableValues={{houseLut}} />
              <feFuncG type="table" tableValues={{houseLut}} />
              <feFuncB type="table" tableValues={{houseLut}} />
            </feComponentTransfer>
          </filter>
        </defs>
      </svg>

      {{/* Faint background grid */}}
      <div style={{{{
        position: 'absolute', inset: 0, opacity: 0.35 * bubK,
        backgroundImage: 'linear-gradient(rgba(255,255,255,0.035) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.035) 1px, transparent 1px)',
        backgroundSize: '64px 64px', transform: worldTx, transformOrigin: '0 0',
      }}}} />

      {{/* Screen-pinned header + brand badge */}}
      <div style={{{{ position: 'absolute', left: 96, top: 72, right: 96, opacity: bubK }}}}>
        <div style={{{{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}}}>
          <div style={{{{ display: 'flex', alignItems: 'center', gap: 16 }}}}>
            <span style={{{{ padding: '8px 18px', borderRadius: 999, background: C.overlay, border: `1px solid ${{badgeTone}}`, color: badgeTone, fontFamily: M, fontSize: 24, fontWeight: 600 }}}}>
              {{badgeLabel}}
            </span>
            <span style={{{{ fontSize: 28, color: C.dim, fontWeight: 500 }}}}>CHAIN #{chain_idx + 1:02d} · SEED {seed}</span>
          </div>
          <div style={{{{ display: 'flex', alignItems: 'center', gap: 12 }}}}>
            <img src={{assets.logo.url}} style={{{{ width: 44, height: 44, borderRadius: 22 }}}} />
            <span style={{{{ fontSize: 26, color: C.dim, fontWeight: 500 }}}}>@PlasticBench</span>
          </div>
        </div>
        <div style={{{{ marginTop: 22, fontSize: 64, fontWeight: 600, letterSpacing: '-0.03em', lineHeight: 1.08, ...ent(cue1, {{ y: 16, d: 0.5 }}) }}}}>
          {title_text}
        </div>
      </div>

      {{/* World layer (subtle continuous drift) */}}
      <div style={{{{ position: 'absolute', inset: 0, transform: worldTx, transformOrigin: '0 0', opacity: bubK }}}}>
        {{/* Stat card 1 (spring entry -> long static hold) */}}
        <div style={{{{
          position: 'absolute', left: 96, top: 260, width: 640, height: 250,
          background: C.raised, borderRadius: 28, padding: '28px 34px',
          boxShadow: `inset 0 0 0 1px ${{C.hair2}}, 0 24px 56px -24px rgba(0,0,0,0.7)`,
          ...ent(cue1 + 0.15, {{ y: 24, d: 0.65, sp: true }}),
        }}}}>
          <div style={{{{ fontSize: 28, color: C.dim, fontWeight: 500 }}}}>EFFECTIVE CODE THROUGHPUT</div>
          <div style={{{{ marginTop: 12, fontSize: 112, fontWeight: 600, letterSpacing: '-0.04em', fontVariantNumeric: 'tabular-nums', color: C.a1 }}}}>
            {{roll({stat_a}, cue1 + 0.25, 0.75)}}<span style={{{{ fontSize: 44, color: C.dim, marginLeft: 12 }}}}>fps</span>
          </div>
          <div style={{{{ marginTop: 10, fontSize: 26, color: C.faint }}}}>Static hold begins after t = {{(cue1 + 1.0).toFixed(1)}}s</div>
        </div>

        {{/* Stat card 2 + SVG sparkline */}}
        <div style={{{{
          position: 'absolute', left: 776, top: 260, width: 680, height: 250,
          background: C.raised, borderRadius: 28, padding: '28px 34px',
          boxShadow: `inset 0 0 0 1px ${{C.hair2}}, 0 24px 56px -24px rgba(0,0,0,0.7)`,
          ...ent(cue2, {{ y: 20, d: 0.6, sp: true }}),
        }}}}>
          <div style={{{{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}}}>
            <span style={{{{ fontSize: 28, color: C.dim, fontWeight: 500 }}}}>DEDUP RATIO</span>
            <span style={{{{ fontSize: 32, fontWeight: 600, color: C.a2, fontVariantNumeric: 'tabular-nums' }}}}>{{roll({stat_b}, cue2 + 0.1, 0.6)}}%</span>
          </div>
          <svg width="612" height="128" viewBox="0 0 612 128" style={{{{ marginTop: 18 }}}}>
            <path d="M 8 108 C 96 104, 150 86, 224 72 C 310 56, 390 28, 604 16" fill="none" stroke={{C.hair}} strokeWidth="6" strokeLinecap="round" />
            <path d="M 8 108 C 96 104, 150 86, 224 72 C 310 56, 390 28, 604 16" fill="none" stroke={{C.a2}} strokeWidth="6" strokeLinecap="round" strokeDasharray={{dashLen}} strokeDashoffset={{dashOff}} />
          </svg>
        </div>

        {{/* Terminal log & progress bar (cue3 -> cue5) */}}
        <div style={{{{
          position: 'absolute', left: 96, top: 556, width: 1360, height: 274,
          background: '#090c12', borderRadius: 26, padding: '26px 32px',
          boxShadow: `inset 0 0 0 1px ${{C.hair}}, 0 26px 56px -26px rgba(0,0,0,0.7)`,
          ...ent(cue2 + 0.25, {{ y: 18, d: 0.55 }}),
        }}}}>
          <div style={{{{ display: 'flex', alignItems: 'center', gap: 12, fontFamily: M, fontSize: 28, color: C.dim }}}}>
            <span style={{{{ width: 14, height: 14, borderRadius: 7, background: C.a1, opacity: sparkOp, display: 'inline-block' }}}} />
            <span>export-bench · deterministic render verification</span>
          </div>
          <div style={{{{ marginTop: 22, fontFamily: M, fontSize: 32, color: C.text, height: 44, whiteSpace: 'pre' }}}}>
            {{logFull.slice(0, logChars)}}
          </div>
          <div style={{{{ marginTop: 34, height: 30, borderRadius: 15, background: C.overlay, overflow: 'hidden', boxShadow: `inset 0 0 0 1px ${{C.hair}}` }}}}>
            <div style={{{{ height: '100%', width: `${{(barK * 100).toFixed(2)}}%`, borderRadius: 15, background: `linear-gradient(90deg, ${{C.a1}}, ${{C.a2}})` }}}} />
          </div>
          <div style={{{{ marginTop: 18, display: 'flex', justifyContent: 'space-between', fontFamily: M, fontSize: 24, color: C.faint }}}}>
            <span>0.0s</span>
            <span style={{{{ opacity: time >= cue4 ? 1 : 0.25, color: time >= cue4 ? C.a2 : C.faint }}}}>CUE @ {{cue4.toFixed(1)}}s</span>
            <span>{{CHAIN.D.toFixed(1)}}s</span>
          </div>
        </div>
      </div>

      {{/* Presenter circular PiP camera via assets.cam */}}
      <div style={{{{
        position: 'absolute', left: curX, top: curY, width: curW, height: curH,
        borderRadius: curR, overflow: 'hidden',
        boxShadow: bubK > 0.05 ? `0 0 0 3px ${{C.hair2}}, 0 18px 40px rgba(0,0,0,0.65)` : 'none',
      }}}}>
        <img
          src={{assets.cam.url}}
          style={{{{
            position: 'absolute', left: 0, top: 0, width: '100%', height: '100%',
            objectFit: 'cover', transform: 'scaleX(-1)', filter: 'url(#houseGrade)',
          }}}}
        />
      </div>
    </div>
  );
}}
'''


def run_ffmpeg(args: list[str]) -> None:
    cmd = ["ffmpeg", "-nostdin", "-v", "error", "-y", *args]
    res = subprocess.run(cmd, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"ffmpeg failed ({' '.join(cmd)}):\n{res.stderr}")


def generate_media(media_dir: Path, source_duration: float) -> tuple[Path, Path, Path]:
    media_dir.mkdir(parents=True, exist_ok=True)
    cam_mov = media_dir / "synth-camera.mov"
    cam_wav = media_dir / "camera-compressed.wav"
    logo_png = media_dir / "logo.png"

    # 1080p30 bt709 H.264/HEVC synthetic camera with moving pattern + frame counter feel
    # Keep source short enough to generate in ~1-3s; clips loop/offset cleanly within it.
    run_ffmpeg([
        "-f", "lavfi", "-i", f"testsrc2=size=1920x1080:rate=30:duration={source_duration:.3f}",
        "-c:v", "libx264", "-preset", "ultrafast", "-crf", "20",
        "-pix_fmt", "yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709",
        "-g", "30", "-an",
        str(cam_mov),
    ])

    # 48kHz stereo 24-bit PCM speech-like modulated audio (fast native lavfi, <0.2s)
    run_ffmpeg([
        "-f", "lavfi", "-i", f"sine=frequency=220:sample_rate=48000:duration={source_duration:.3f}",
        "-f", "lavfi", "-i", f"sine=frequency=440:sample_rate=48000:duration={source_duration:.3f}",
        "-filter_complex", "[0:a]volume=0.14[a0];[1:a]volume=0.07[a1];[a0][a1]amix=inputs=2:normalize=0,aformat=channel_layouts=stereo",
        "-c:a", "pcm_s24le",
        str(cam_wav),
    ])

    # 132x132 deterministic brand logo PNG
    run_ffmpeg([
        "-f", "lavfi", "-i", "color=c=#6ba6f5:s=132x132:d=0.04",
        "-vf", "drawbox=x=18:y=18:w=96:h=96:color=#0b0e15@0.9:t=fill,drawbox=x=36:y=36:w=60:h=60:color=#ff894b:t=fill",
        "-frames:v", "1",
        str(logo_png),
    ])
    return cam_mov, cam_wav, logo_png


def build_project(out_dir: Path, duration: float, fps_out: int = 60) -> dict:
    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir(parents=True)
    media_dir = out_dir / "media"

    # Generate reusable synthetic source (cap at 120s so even 788s project generates in <4s)
    src_dur = min(max(duration + 10.0, 30.0), 120.0)
    cam_mov, cam_wav, logo_png = generate_media(media_dir, src_dur)

    color_grade = {
        "sliders": {
            "exposure": 0.0, "brightness": 0.0, "contrast": 8.0, "highlights": -6.0,
            "shadows": 4.0, "temperature": -12.0, "tint": 2.0, "saturation": -4.0,
            "vibrance": 0.0, "gamma": 1.0,
        }
    }

    # Build V1 contiguous camera cuts (~5.0s average, alternating scale 1.0 and 1.12)
    cam_items = []
    cut_times = []
    t = 0.0
    idx = 0
    while t < duration - 1e-6:
        seg = 3.8 + ((idx * 17) % 27) * 0.1  # 3.8s .. 6.4s
        end = min(duration, t + seg)
        if duration - end < 1.0:
            end = duration
        src_in = (idx * 4.3) % max(1.0, src_dur - (end - t) - 1.0)
        punch = (idx % 2) == 1
        cam_items.append({
            "id": f"cam-{idx:03d}",
            "name": f"cam {idx:03d}",
            "start": flicks(t),
            "end": flicks(end),
            "type": "video",
            "media": "camera",
            "src_in": flicks(src_in),
            "audio": {"volume": 100},
            "audio_source": "camera-compressed",
            "look": {
                "transform": {"x": 0.0, "y": 5.0 if punch else 0.0, "scale": 1.12 if punch else 1.0, "rotation": 0.0, "flip_x": True},
                "crop": {"top": 0.0, "right": 0.0, "bottom": 0.0, "left": 0.0},
                "radius_px": 0.0,
                "opacity": 1.0,
                "color": color_grade,
            },
        })
        if idx > 0:
            cut_times.append(t)
        t = end
        idx += 1

    # Build V4 code chains covering ~82% of timeline:
    # Start with ~4.5s cam-only intro (or proportional), then alternating chain (~14-45s) & ~3s cam-only gaps
    chains_spec = []
    if duration <= 75.0:
        # 60s preset: 0..4.5s cam-only, 4.5..24.5s chain 0 (20s), 24.5..28.0s cam-only,
        # 28.0..45.0s chain 1 (17s), 45.0..47.5s cam-only, 47.5..59.5s chain 2 (12s) -> 49.0s/60s = 81.7%!
        scale = duration / 60.0
        raw_spans = [(4.5, 24.5), (28.0, 45.0), (47.5, 59.5)]
        chains_spec = [(round(a * scale, 3), round(b * scale, 3)) for a, b in raw_spans]
    else:
        # Full ~788s preset: 15 chains covering ~81.7% (matching the reference project)
        n_chains = 15
        intro = 18.0
        outro = 12.0
        usable = duration - intro - outro
        slot = usable / n_chains
        gap = slot * 0.14
        cur = intro
        for _ in range(n_chains):
            chains_spec.append((round(cur, 3), round(cur + slot - gap, 3)))
            cur += slot

    media = {
        "camera": {
            "name": cam_mov.name,
            "path": f"media/{cam_mov.name}",
            "type": "video",
            "width": 1920,
            "height": 1080,
            "duration": flicks(src_dur),
            "has_audio": False,
        },
        "camera-compressed": {
            "name": cam_wav.name,
            "path": f"media/{cam_wav.name}",
            "type": "audio",
            "duration": flicks(src_dur),
        },
        "logo": {
            "name": logo_png.name,
            "path": f"media/{logo_png.name}",
            "type": "image",
            "width": 132,
            "height": 132,
        },
    }

    v4_items = []
    critical = {
        "A_anim_start": [],
        "B_mid_anim": [],
        "C_cue_edges": [],
        "D_static_holds": [],
        "E_pip_composite": [],
        "F_cam_only_and_cuts": [],
    }

    def add_frame(bucket: str, sec: float, note: str):
        f = max(0, min(int(round(duration * fps_out)) - 1, int(round(sec * fps_out))))
        critical[bucket].append({"frame": f, "sec": round(f / fps_out, 4), "note": note})

    # Bucket F: camera-only intro + V1 cuts
    add_frame("F_cam_only_and_cuts", 0.5, "cam-only intro")
    add_frame("F_cam_only_and_cuts", 2.0, "cam-only mid intro")
    for ct in cut_times[:4]:
        for df, lbl in [(-1, "cut-1"), (0, "cut"), (1, "cut+1")]:
            add_frame("F_cam_only_and_cuts", ct + df / fps_out, f"V1 {lbl} @ {ct:.2f}s")

    code_seq = 0
    for c_idx, (c_start, c_end) in enumerate(chains_spec):
        c_dur = c_end - c_start
        # Slice chain at every overlapping V1 camera clip (like the reference project)
        slices = []
        for ci in cam_items:
            cs = ci["start"] / FLICKS_PER_SEC
            ce = ci["end"] / FLICKS_PER_SEC
            ov0 = max(c_start, cs)
            ov1 = min(c_end, ce)
            if ov1 - ov0 > 0.05:
                cam_in = (ci["src_in"] / FLICKS_PER_SEC) + (ov0 - cs)
                slices.append((ov0, ov1, cam_in, ci["look"]["transform"]["scale"], ci["look"]["transform"]["y"]))

        pieces = [[round(s[0] - c_start, 4), round(s[1] - c_start, 4), s[3], s[4]] for s in slices]
        src = make_code_source(c_idx, c_dur, pieces, seed=100 + c_idx)

        for s_idx, (ov0, ov1, cam_in, _, _) in enumerate(slices):
            mid = f"code-synth-{code_seq:03d}"
            code_seq += 1
            local_in = ov0 - c_start
            media[mid] = {
                "name": f"v4-c{c_idx+1:02d}-{s_idx:02d}.tsx",
                "path": "",
                "type": "code",
                "source": src,
                "width": 1920,
                "height": 1080,
                "assets": {
                    "cam": {"media": "camera", "in": round(cam_in, 4), "loop": False},
                    "logo": "logo",
                },
            }
            v4_items.append({
                "id": f"v4-c{c_idx+1:02d}-{s_idx:02d}",
                "name": f"c{c_idx+1:02d} {s_idx:02d}",
                "start": flicks(ov0),
                "end": flicks(ov1),
                "type": "code",
                "media": mid,
                "src_in": flicks(local_in),
                "look": {
                    "transform": {"x": 0.0, "y": 0.0, "scale": 1.0, "rotation": 0.0, "flip_x": False},
                    "crop": {"top": 0.0, "right": 0.0, "bottom": 0.0, "left": 0.0},
                    "radius_px": 0.0,
                    "opacity": 1.0,
                },
            })

        # Sample critical buckets for first 2 chains (keeps verification fast & thorough)
        if c_idx < 2:
            # A: clip start +0, +1, +2
            for df in (0, 1, 2):
                add_frame("A_anim_start", c_start + df / fps_out, f"chain {c_idx} start+{df}f")
            # E: PiP shrink-in mid (0.28s), steady bubble (4.0s), grow-out mid (D-0.42s)
            add_frame("E_pip_composite", c_start + 0.28, f"chain {c_idx} PiP shrink mid")
            add_frame("E_pip_composite", c_start + min(4.0, c_dur - 1.0), f"chain {c_idx} PiP steady")
            add_frame("E_pip_composite", c_end - 0.42, f"chain {c_idx} PiP grow-out mid")
            # B: mid-animations (spring @ 0.85s, SVG dash @ 2.75s, typing @ 5.6s)
            for dt, lbl in [(0.85, "spring+roll mid"), (2.75, "svg+bar mid"), (5.6, "typing+bar mid")]:
                if dt < c_dur - 0.8:
                    add_frame("B_mid_anim", c_start + dt, f"chain {c_idx} {lbl}")
            # C: discrete cue edges (cue4=8.0s -1/0/+1f, clip_end - 1f)
            if 8.2 < c_dur:
                for df, lbl in [(-1, "cue4-1f"), (0, "cue4"), (1, "cue4+1f")]:
                    add_frame("C_cue_edges", c_start + 8.0 + df / fps_out, f"chain {c_idx} {lbl}")
            add_frame("C_cue_edges", c_end - 1 / fps_out, f"chain {c_idx} end-1f")
            # D: static holds (after cue1/cue2/cue4 settle)
            for dt, lbl in [(1.8, "hold after cue1"), (4.5, "hold after cue2"), (10.2, "hold after cue4")]:
                if dt < c_dur - 0.8:
                    add_frame("D_static_holds", c_start + dt, f"chain {c_idx} {lbl}")

    # Build Captions track (~2.4s each)
    caption_items = []
    ct = 0.25
    c_i = 0
    phrases = [
        ["Benchmarking", "plastic", "export", "pipeline", "throughput"],
        ["Every", "frame", "must", "match", "pixel", "for", "pixel"],
        ["Camera", "bubble", "and", "motion", "graphics", "composite"],
        ["Static", "holds", "and", "discrete", "cue", "edges"],
    ]
    while ct < duration - 0.8:
        words_txt = phrases[c_i % len(phrases)]
        dur_c = min(2.2, duration - ct - 0.2)
        step = dur_c / len(words_txt)
        words = [
            {"text": w, "start": flicks(i * step), "end": flicks((i + 1) * step)}
            for i, w in enumerate(words_txt)
        ]
        caption_items.append({
            "id": f"cap-{c_i:03d}",
            "name": "",
            "start": flicks(ct),
            "end": flicks(ct + dur_c),
            "type": "caption",
            "text": " ".join(words_txt),
            "style": {
                "preset": "bold",
                "position": None,
                "transform": {"x": 0.0, "y": 0.0, "scale": 1.0, "rotation": 0.0, "flip_x": False},
                "opacity": 1.0,
                "highlight": "#FFD23F",
                "overrides": {
                    "font_size": 38.0, "font_family": None, "font_weight": None, "italic": None,
                    "text_color": None, "text_decoration": None,
                    "background_color": "#3a3f4b", "background_opacity": 0.75,
                    "shadow_color": None, "shadow_blur": None, "shadow_x": None, "shadow_y": None,
                    "line_height": None, "offset_y": None,
                },
            },
            "words": words,
        })
        ct += 2.5
        c_i += 1

    project_doc = {
        "format": "plastic-project",
        "version": 1,
        "project": {
            "id": f"synth-bench-{int(duration)}s",
            "name": f"Synthetic Motion-Graphics Benchmark ({int(duration)}s)",
            "canvas": {"width": 1920, "height": 1080, "fps": 30, "sample_rate": 48000},
            "media": media,
            "tracks": [
                {"id": "Captions", "name": "Captions", "kind": "caption", "visible": True, "muted": False, "items": caption_items},
                {"id": "V4", "name": "V4 graphics", "kind": "video", "visible": True, "muted": True, "items": v4_items},
                {"id": "Video", "name": "Camera", "kind": "video", "visible": True, "muted": False, "items": cam_items},
            ],
        },
    }
    (out_dir / "project.json").write_text(json.dumps(project_doc, indent=2) + "\n")

    code_sec = sum((it["end"] - it["start"]) / FLICKS_PER_SEC for it in v4_items)
    summary = {
        "project": str(out_dir),
        "duration_s": duration,
        "frames_60fps": int(round(duration * fps_out)),
        "code_sec": round(code_sec, 3),
        "code_coverage_pct": round(100.0 * code_sec / duration, 2),
        "v4_items": len(v4_items),
        "chains": len(chains_spec),
        "cam_items": len(cam_items),
        "caption_items": len(caption_items),
        "critical_frames": critical,
    }
    (out_dir / "critical-frames.json").write_text(json.dumps(summary, indent=2) + "\n")
    return summary


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out", required=True, type=Path, help="Output .plastic directory path")
    ap.add_argument("--preset", choices=["fast", "full"], help="fast=60s (3600f), full=787.84s (47271f)")
    ap.add_argument("--duration", type=float, default=None, help="Override duration in seconds")
    args = ap.parse_args()

    if args.duration is not None:
        dur = args.duration
    elif args.preset == "full":
        dur = 787.84
    else:
        dur = 60.0

    summary = build_project(args.out.resolve(), dur)
    print(json.dumps({k: v for k, v in summary.items() if k != "critical_frames"}, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
