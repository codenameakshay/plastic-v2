#!/usr/bin/env python3
"""Zero-dependency seamless-loop stereo soundtrack builder for endless-zoom.
Works for ANY number of worlds and ANY duration/BPM/mood.

Usage:
  python3 build_audio.py --duration 30 --out master_audio.wav --bpm 120 --mood evening --weights 3.6,3.5,2.2,...
  python3 build_audio.py --duration 18 --out audio.wav --sched sched.json --mood daylight --bpm 108
"""
import argparse, json, math, random, struct, wave
from pathlib import Path

SR = 48000


def main():
    ap = argparse.ArgumentParser(description="Synthesize a seamless-loop Shepard-Risset + soft beat + passing-air WAV.")
    ap.add_argument("--duration", type=float, default=30.0, help="Total duration in seconds (default 30.0)")
    ap.add_argument("--out", "-o", required=True, help="Output 48 kHz stereo WAV path")
    ap.add_argument("--bpm", type=float, default=120.0, help="Tempo in BPM (default 120)")
    ap.add_argument("--mood", choices=("evening", "daylight", "noir", "vivid"), default="evening")
    ap.add_argument("--weights", help="Comma-separated per-world durations in seconds")
    ap.add_argument("--sched", help="Optional JSON list of {hold, move} entries (uses hold+move as weights)")
    ap.add_argument("--worlds", type=int, default=8, help="Equal-split world count when neither --weights nor --sched is given")
    args = ap.parse_args()

    dur = max(2.0, args.duration)
    n_samples = int(round(SR * dur))
    if args.sched:
        entries = json.loads(Path(args.sched).read_text())
        weights = [max(0.1, float(e.get("hold", 0)) + float(e.get("move", 1))) for e in entries]
    elif args.weights:
        weights = [max(0.1, float(v)) for v in args.weights.split(",")]
    else:
        weights = [1.0] * max(1, args.worlds)

    wsum = sum(weights)
    seg = [0.0]
    for w in weights:
        seg.append(seg[-1] + w / wsum)
    n_worlds = len(weights)

    if args.mood == "daylight":
        chords = [[261.63, 329.63, 392.00, 493.88], [220.00, 261.63, 329.63, 392.00], [174.61, 220.00, 261.63, 329.63]]
        chime_pool = [523.25, 659.25, 783.99, 1046.50, 440.00]
    elif args.mood == "noir":
        chords = [[110.00, 130.81, 164.81, 196.00], [98.00, 116.54, 146.83, 174.61]]
        chime_pool = [220.00, 329.63, 261.63, 392.00]
    elif args.mood == "vivid":
        chords = [[196.00, 246.94, 293.66, 369.99], [164.81, 196.00, 246.94, 329.63], [146.83, 185.00, 220.00, 293.66]]
        chime_pool = [587.33, 739.99, 880.00, 1174.66]
    else:
        chords = [
            [174.61, 220.00, 261.63, 329.63],
            [146.83, 174.61, 220.00, 261.63],
            [116.54, 174.61, 220.00, 293.66],
            [130.81, 196.00, 220.00, 261.63],
        ]
        chime_pool = [220.0, 587.33, 1046.5, 493.88, 349.23, 880.0, 392.0, 659.25]

    chords = [[(round(f * dur) / dur, 0.35 / dur) for f in c] for c in chords]
    chimes = [round(chime_pool[i % len(chime_pool)] * dur) / dur for i in range(n_worlds)]

    rng_l, rng_r = random.Random(101), random.Random(202)
    sin, exp, tanh = math.sin, math.exp, math.tanh
    two_pi = 2.0 * math.pi
    ln2 = math.log(2.0)

    lp1_l = lp1_r = lp2_l = lp2_r = hp_prev_l = hp_prev_r = hi_lp_l = hi_lp_r = 0.0
    oct_base, oct_rate, base_f, c_oct = 7, 2.0 / dur, 48.0, 3.15
    inv_2sig2 = 0.5 / (1.45 * 1.45)
    beat_dur = 60.0 / max(40.0, args.bpm)
    clen = dur / len(chords)
    half_d = dur * 0.5

    buf = bytearray(n_samples * 4)
    pack_into = struct.pack_into
    clamp_i16 = lambda x: -32767 if x < -32767 else (32767 if x > 32767 else int(x))

    for i in range(n_samples):
        t = i / SR
        tn = t / dur
        sh_l = sh_r = 0.0
        for k in range(oct_base):
            u = (k + t * oct_rate) % oct_base
            phase = two_pi * base_f * ((2.0 ** u) - 1.0) / (oct_rate * ln2)
            d = u - c_oct
            env = exp(-d * d * inv_2sig2)
            if u < 0.45:
                env *= u / 0.45
            elif u > oct_base - 0.45:
                env *= (oct_base - u) / 0.45
            amp = env * 0.056
            sh_l += amp * (sin(phase) + 0.22 * sin(phase * 1.5))
            sh_r += amp * (sin(phase + 0.30) + 0.22 * sin(phase * 1.5 + 0.42))

        pl = pr = 0.0
        for ci, chord in enumerate(chords):
            cc = (ci + 0.5) * clen
            dist = abs(((t - cc + half_d) % dur) - half_d)
            if dist < clen * 0.72:
                w = 1.0 - dist / (clen * 0.72)
                we = w * w * (3.0 - 2.0 * w) * 0.030
                for ni, (f0, df) in enumerate(chord):
                    ang = two_pi * f0 * t + ni * 0.7
                    pl += sin(ang) * we
                    pr += sin(ang + two_pi * df * t + 0.4) * we

        bt = t % beat_dur
        kenv = exp(-bt * 12.0) * (1.0 - exp(-bt * 220.0))
        kick = sin(two_pi * (46.0 * bt + 2.4 * (1.0 - exp(-bt * 26.0)))) * kenv * 0.28
        duck = 1.0 - 0.16 * exp(-bt * 6.5)

        wl, wr = rng_l.uniform(-1.0, 1.0), rng_r.uniform(-1.0, 1.0)
        lp1_l += 0.032 * (wl - lp1_l)
        lp1_r += 0.032 * (wr - lp1_r)
        lp2_l += 0.11 * (wl - lp2_l)
        lp2_r += 0.11 * (wr - lp2_r)
        mid_l, mid_r = lp2_l - lp1_l, lp2_r - lp1_r
        hp_l, hp_r = wl - hp_prev_l, wr - hp_prev_r
        hp_prev_l, hp_prev_r = wl, wr
        hi_lp_l += 0.42 * (hp_l - hi_lp_l)
        hi_lp_r += 0.42 * (hp_r - hi_lp_r)

        ht = (t + beat_dur * 0.5) % beat_dur
        henv = exp(-ht * 42.0) * (1.0 - exp(-ht * 300.0)) * 0.048
        pan = 0.5 + 0.3 * sin(two_pi * t / 4.0)
        hat_l = hi_lp_l * henv * (1.0 - 0.55 * pan)
        hat_r = hi_lp_r * henv * (0.45 + 0.55 * pan)

        amb_l = amb_r = 0.0
        for wi in range(n_worlds):
            s0, s1 = seg[wi], seg[wi + 1]
            center = 0.5 * (s0 + s1)
            half = 0.68 * (s1 - s0)
            sd = ((tn - center + 0.5) % 1.0) - 0.5
            ad = abs(sd)
            if ad < half:
                u = 1.0 - ad / half
                env = u * u * (3.0 - 2.0 * u)
                nl, nr = (lp1_l * 2.5, lp1_r * 2.5) if wi % 3 == 0 else ((hi_lp_l * 0.65, hi_lp_r * 0.65) if wi % 3 == 1 else (mid_l * 1.8, mid_r * 1.8))
                bal = (sd / half) * (0.28 if wi % 2 == 0 else -0.28)
                amb_l += nl * env * 0.085 * (1.0 - bal)
                amb_r += nr * env * 0.085 * (1.0 + bal)
            dp = ((tn - (s1 % 1.0) + 0.5) % 1.0) - 0.5
            if abs(dp) < 0.048:
                wg = exp(-(dp / 0.015) ** 2)
                ch = sin(two_pi * chimes[wi] * t) * wg * 0.028
                wh = exp(-(dp / 0.022) ** 2) * 0.14
                amb_l += ch * (0.9 + 0.15 * (wi % 2)) + mid_l * wh
                amb_r += ch * (1.05 - 0.15 * (wi % 2)) + mid_r * wh

        left = tanh(((sh_l + pl) * duck + kick * 0.90 + hat_l + amb_l) * 1.15) * 0.78
        right = tanh(((sh_r + pr) * duck + kick * 0.90 + hat_r + amb_r) * 1.15) * 0.78
        pack_into("<hh", buf, i * 4, clamp_i16(left * 32767.0), clamp_i16(right * 32767.0))

    # Circular 24 ms loop-seam smooth to sample 0 -> exact (0, 0) wrap diff
    data = list(struct.unpack(f"<{n_samples * 2}h", buf))
    n_fade = min(int(0.024 * SR), n_samples // 4)
    l0, r0 = data[0], data[1]
    for i in range(n_fade):
        idx = n_samples - n_fade + i
        u = (i + 1) / n_fade
        u = u * u * (3.0 - 2.0 * u)
        data[idx * 2] = int(round(data[idx * 2] * (1.0 - u) + l0 * u))
        data[idx * 2 + 1] = int(round(data[idx * 2 + 1] * (1.0 - u) + r0 * u))

    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(out_path), "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(2)
        wf.setframerate(SR)
        wf.writeframes(struct.pack(f"<{len(data)}h", *data))
    print(f"Wrote {out_path} ({dur:.2f}s, 48kHz stereo, seam_diff=({data[-2]-data[0]}, {data[-1]-data[1]}))")


if __name__ == "__main__":
    main()
