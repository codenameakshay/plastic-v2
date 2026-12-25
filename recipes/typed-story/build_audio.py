#!/usr/bin/env python3
"""Reusable exact-sync audio builder for `reel.typed-story`.
Reads a JSON config OR extracts `const CONFIG = {...};` directly from a `typed-story.tsx` file.
Computes the EXACT same schedule as `typed-story.tsx` (char-by-char, `replace` tail-backspace steps,
and `voiceMode` spoken phrase groups), writes `<out>.schedule.json`, and mixes any CC0/CC-BY or
`plastic music` `.wav`/`.mp3` files found in `--assets` into a 48 kHz stereo WAV.

Usage:
  python3 build_audio.py --config work/typed-story.tsx --assets ./audio/raw --out master.wav [--total 48.0]
  python3 build_audio.py --config work/config.json --assets ./audio/raw --out master.wav [--total 12.0]
"""
import argparse, array, json, math, os, random, re, shutil, subprocess, sys, wave

SR = 48000

def clamp(v, lo, hi):
    return lo if v < lo else (hi if v > hi else v)

def load_config(path):
    if path.endswith((".tsx", ".ts", ".jsx", ".js")):
        src = open(path, encoding="utf-8").read()
        m = re.search(r"const CONFIG = (\{.*?\n  \});", src, re.S)
        if not m:
            m = re.search(r"const CONFIG = (\{.*?\});", src, re.S)
        if not m:
            raise SystemExit(f"Could not find `const CONFIG = {{ ... }};` in {path}")
        if not shutil.which("node"):
            raise SystemExit("Reading a .tsx config needs node. Install Node.js, or pass a JSON config.")
        js = f"console.log(JSON.stringify(({m.group(1)})));"
        out = subprocess.check_output(["node", "-e", js], text=True)
        return json.loads(out)
    return json.load(open(path, encoding="utf-8"))

def build_typing_script(entry, voice_mode=False):
    ops = []
    is_voice = bool(voice_mode) and not entry.get("forceCharTyping")
    typos = entry.get("typos") or []
    base_speed = 9.5 if entry.get("slow") else entry.get("typeSpeed") or 14.5
    del_speed = 13.0 if entry.get("slow") else 24.0

    def add_text(s, spd):
        if is_voice:
            words = [w for w in str(s or "").split(" ") if w]
            i = 0
            while i < len(words):
                take = 1 if (i == 0 or i + 2 > len(words)) else (2 if len(words[i]) <= 4 else 1)
                grp = ("" if i == 0 else " ") + " ".join(words[i:i + take])
                ops.append(("type", grp, 0.18 + take * 0.14))
                i += take
        else:
            for i, ch in enumerate(s):
                jit = ((i * 37 + ord(ch) * 13) % 100) / 100.0
                mult = 1.28 if ch == " " else 0.78 + jit * 0.48
                ops.append(("type", ch, mult / spd))

    def add_back(cnt, spd):
        for i in range(cnt):
            ops.append(("back", "", (1.35 if i == 0 else 0.88) / spd))

    # Optional inline tail-replace mode: keeps `prefix`, types `wrong`, pauses, deletes `wrong`, types `right`!
    repl = entry.get("replace")
    if isinstance(repl, dict):
        add_text(str(repl.get("prefix") or ""), base_speed)
        wrong = str(repl.get("wrong") or "")
        add_text(wrong, base_speed)
        ops.push if False else ops.append(("pause", "", float(repl.get("pause") or 0.65)))
        if len(wrong) > 0:
            add_back(len(wrong), del_speed * (0.78 if entry.get("slow") else 1.0))
        if repl.get("pauseAfter"):
            ops.append(("pause", "", float(repl["pauseAfter"])))
        add_text(str(repl.get("right") or ""), base_speed * 0.88)
        return ops, sum(o[2] for o in ops) or 0.5

    for tp in typos:
        if tp.get("appendAfterText"):
            continue
        add_text(str(tp.get("type") or ""), base_speed * 1.05)
        ops.append(("pause", "", float(tp.get("pause") or 0.36)))
        if (tp.get("back") or 0) > 0:
            add_back(int(tp["back"]), del_speed)
        if tp.get("pauseAfter"):
            ops.append(("pause", "", float(tp["pauseAfter"])))

    txt = str(entry.get("text") or "")
    hes = entry.get("hesitate")
    if hes and len(txt) > 3:
        sp = int(clamp(round(len(txt) * float(hes["at"])), 1, len(txt) - 1))
        add_text(txt[:sp], base_speed)
        ops.append(("pause", "", float(hes.get("pause") or 0.48)))
        add_text(txt[sp:], base_speed * 0.86)
    else:
        add_text(txt, base_speed)

    for tp in typos:
        if not tp.get("appendAfterText"):
            continue
        add_text(str(tp.get("type") or ""), base_speed)
        ops.append(("pause", "", float(tp.get("pause") or 0.42)))
        if (tp.get("back") or 0) > 0:
            add_back(int(tp["back"]), del_speed * 0.82)
        if tp.get("pauseAfter"):
            ops.append(("pause", "", float(tp["pauseAfter"])))

    return ops, sum(o[2] for o in ops) or 0.5

def compute_schedule(cfg):
    entries = cfg.get("story") or [{"text": ""}]
    story_dur = float(cfg.get("duration", 46.2))
    if cfg.get("showEndingInside"):
        story_dur = max(2.0, story_dur - min(2.0, float(cfg.get("endingDuration", 1.8))))
    mode = cfg.get("mode", "search")
    is_composer = (mode == "composer")
    voice_mode = bool(cfg.get("voiceMode", False))

    weights = []
    for idx, e in enumerate(entries):
        if isinstance(e.get("duration"), (int, float)) and e["duration"] > 0:
            weights.append(float(e["duration"]))
            continue
        base = float(e.get("weight", 1.0))
        chars = len(str(e.get("text") or ""))
        tchars = sum(len(str(tp.get("type") or "")) * 1.1 + (tp.get("back") or 0) * 0.55 + float(tp.get("pause") or 0.3) * 14 for tp in e.get("typos") or [])
        if isinstance(e.get("replace"), dict):
            r = e["replace"]
            chars = len(str(r.get("prefix") or "")) + len(str(r.get("right") or ""))
            tchars += len(str(r.get("wrong") or "")) * 1.65 + float(r.get("pause") or 0.65) * 14
        has_res = bool(e.get("result"))
        g = 0.5 + (chars + tchars) * (0.095 if e.get("slow") else 0.056) + (1.55 if has_res else 0.72) + (0.45 if idx == 0 else 0.0)
        weights.append(max(2.1, g * (0.65 + 0.35 * base)))

    tot_w = sum(weights) or 1.0
    sched = []
    cur = 0.0
    for idx, e in enumerate(entries):
        dur = (weights[idx] / tot_w) * story_dur
        has_res = bool(e.get("result"))
        is_open = idx == 0
        is_last = idx == len(entries) - 1
        lead = float(e["leadIdle"]) if "leadIdle" in e else (min(0.68, dur * 0.16) if is_open else min(0.24, dur * 0.08))
        ops, total_op = build_typing_script(e, voice_mode=voice_mode)
        res_kind = e["result"].get("kind") if has_res else None
        if has_res:
            default_res = 1.85 if res_kind == "map" else (2.15 if is_composer else 1.55)
            reserve = min(dur * 0.50, max(1.25, float(e.get("holdResult") or default_res)))
        else:
            default_fld = 1.9 if is_last else 0.72
            reserve = min(dur * 0.52, max(0.62, float(e.get("holdField") or default_fld)))
        click_win = min(0.50, dur * 0.14) if has_res else 0.0
        avail = max(0.42, dur - lead - click_win - reserve)
        sc = avail / total_op

        t_acc = cur + lead
        keys = []
        for kind, s, dt in ops:
            if kind in ("type", "back"):
                keys.append({"t": round(t_acc, 4), "kind": kind, "str": s})
            t_acc += dt * sc

        submit = cur + lead + avail + click_win * 0.52 if has_res else None
        punch = submit + (0.14 if is_composer else 0.22) if has_res else None
        sched.append({
            "id": e.get("id", f"e{idx+1}"),
            "index": idx,
            "date": e.get("date", ""),
            "light": e.get("light", ""),
            "text": e.get("text", ""),
            "start": round(cur, 4),
            "end": round(cur + dur, 4),
            "dur": round(dur, 4),
            "typeStart": round(cur + lead, 4),
            "typeEnd": round(cur + lead + avail, 4),
            "submit": round(submit, 4) if submit is not None else None,
            "punch": round(punch, 4) if punch is not None else None,
            "sound": e.get("sound", ""),
            "slow": bool(e.get("slow", False)),
            "musicDip": bool(e.get("musicDip", False)),
            "musicBloom": bool(e.get("musicBloom", False)),
            "keys": keys,
        })
        cur += dur
    return sched, story_dur

def load_stereo(path, tmp_dir):
    wp = os.path.join(tmp_dir, f"_tmp_{os.path.basename(path)}.wav")
    subprocess.run(["nice", "ffmpeg", "-y", "-loglevel", "error", "-i", path, "-ac", "2", "-ar", str(SR), "-sample_fmt", "s16", wp], check=True)
    with wave.open(wp, "rb") as w:
        raw = w.readframes(w.getnframes())
    os.remove(wp)
    a = array.array("h")
    a.frombytes(raw)
    inv = 1.0 / 32768.0
    n = len(a) // 2
    return array.array("f", (a[2*i] * inv for i in range(n))), array.array("f", (a[2*i+1] * inv for i in range(n)))

def find_asset(assets_dir, stem):
    if not assets_dir or not os.path.isdir(assets_dir):
        return None
    for ext in (".wav", ".mp3", ".m4a", ".ogg", ".flac"):
        p = os.path.join(assets_dir, stem + ext)
        if os.path.exists(p):
            return p
    return None

def mix_in(mixL, mixR, src, start_s, n_total, gain=1.0, pan=0.0, fade_in=0.01, fade_out=0.04, speed=1.0, src_in=0.0, src_dur=None, env_pts=None):
    sL, sR = src
    n_src = len(sL)
    i0 = int(round(src_in * SR))
    if i0 >= n_src:
        return
    i1 = n_src if src_dur is None else min(n_src, i0 + int(round(src_dur * SR)))
    seg_len = i1 - i0
    if seg_len <= 0:
        return
    out_len = max(1, int(round(seg_len / speed)))
    fi = max(1, int(round(fade_in * SR)))
    fo = max(1, int(round(fade_out * SR)))
    ang = (clamp(pan, -1.0, 1.0) + 1.0) * math.pi / 4.0
    gl = gain * math.cos(ang) * 1.15
    gr = gain * math.sin(ang) * 1.15
    pos = int(round(start_s * SR))
    a = max(0, pos)
    b = min(n_total, pos + out_len)
    if b <= a:
        return
    ev_i = 0
    ev_n = len(env_pts) if env_pts else 0
    for j in range(a, b):
        local = j - pos
        t_abs = j / SR
        if speed == 1.0:
            vl = sL[i0 + local]; vr = sR[i0 + local]
        else:
            p = i0 + local * speed; pi = int(p)
            if pi >= n_src - 1:
                vl = sL[-1]; vr = sR[-1]
            else:
                frac = p - pi
                vl = sL[pi] + (sL[pi+1] - sL[pi]) * frac
                vr = sR[pi] + (sR[pi+1] - sR[pi]) * frac
        e = 1.0
        if local < fi: e *= local / fi
        rem = out_len - 1 - local
        if rem < fo: e *= rem / fo
        if ev_n > 0:
            while ev_i < ev_n - 2 and t_abs > env_pts[ev_i+1][0]:
                ev_i += 1
            x0, y0 = env_pts[ev_i]; x1, y1 = env_pts[ev_i+1]
            e *= y0 if t_abs <= x0 else (y1 if t_abs >= x1 else y0 + (y1 - y0) * ((t_abs - x0) / max(1e-6, x1 - x0)))
        mixL[j] += vl * gl * e
        mixR[j] += vr * gr * e

def extract_keystrokes(typing_src):
    sL, sR = typing_src
    n = len(sL)
    step = int(SR * 0.008)
    rms_list = []
    for i in range(0, n - step, step):
        acc = 0.0
        for k in range(i, i + step, 4):
            m = 0.5 * (sL[k] + sR[k])
            acc += m * m
        rms_list.append((i, math.sqrt(acc / (step / 4))))
    if not rms_list:
        vals = [0.0]
    else:
        vals = sorted(v for _, v in rms_list)
    thr = max(vals[int(len(vals) * 0.90)] * 0.72, 0.015)
    peaks = []
    last_i = -SR
    for r_i in range(1, len(rms_list) - 1):
        i, v = rms_list[r_i]
        if v > thr and v >= rms_list[r_i-1][1] and v >= rms_list[r_i+1][1] and (i - last_i) > int(SR * 0.16):
            s = max(0, i - int(SR * 0.006))
            e = min(n, s + int(SR * 0.072))
            cL = array.array("f", sL[s:e]); cR = array.array("f", sR[s:e])
            pk = max(max(abs(x) for x in cL), max(abs(x) for x in cR), 1e-6)
            sc = 0.85 / pk
            for k in range(len(cL)):
                cL[k] *= sc; cR[k] *= sc
            peaks.append((cL, cR)); last_i = i
    if len(peaks) < 4:
        rng = random.Random(7); L = int(SR * 0.042)
        for f0 in [1450, 1780, 1240, 1960, 1580]:
            cL = array.array("f"); cR = array.array("f")
            for k in range(L):
                t = k / SR
                v = math.exp(-t * 115) * math.sin(2 * math.pi * f0 * t) * 0.5 + math.exp(-t * 260) * rng.uniform(-0.22, 0.22)
                cL.append(v); cR.append(v)
            peaks.append((cL, cR))
    return peaks

def synth_click(soft=False):
    L = int(SR * 0.055)
    cL = array.array("f"); cR = array.array("f")
    off = int(SR * 0.020)
    for k in range(L):
        t = k / SR
        if soft:
            v = math.exp(-t * 180) * math.sin(2 * math.pi * 880 * t) * 0.38
        else:
            v = math.exp(-t * 240) * math.sin(2 * math.pi * 1850 * t) * 0.34 + math.exp(-t * 320) * math.sin(2 * math.pi * 520 * t) * 0.56
            if k >= off:
                t2 = (k - off) / SR
                v += math.exp(-t2 * 260) * math.sin(2 * math.pi * 1350 * t2) * 0.22
        cL.append(v); cR.append(v)
    return cL, cR

def synth_tick():
    L = int(SR * 0.040)
    cL = array.array("f"); cR = array.array("f")
    for k in range(L):
        t = k / SR
        v = math.exp(-t * 220) * math.sin(2 * math.pi * 2350 * t) * 0.28 + math.exp(-t * 140) * math.sin(2 * math.pi * 680 * t) * 0.42
        cL.append(v); cR.append(v)
    return cL, cR

def synth_soft_chime():
    L = int(SR * 0.32)
    cL = array.array("f"); cR = array.array("f")
    for k in range(L):
        t = k / SR
        v = (math.exp(-t * 11) * math.sin(2 * math.pi * 523.25 * t) * 0.32 +
             math.exp(-t * 14) * math.sin(2 * math.pi * 783.99 * t) * 0.18) * min(1.0, t / 0.008)
        cL.append(v); cR.append(v)
    return cL, cR

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--config", required=True, help="JSON config OR typed-story.tsx path")
    ap.add_argument("--assets", required=True, help="Directory holding piano.(wav|mp3), typing.(wav|mp3), and any <cue>.(wav|mp3) named in entry.sound")
    ap.add_argument("--out", required=True, help="Output 48kHz stereo WAV path")
    ap.add_argument("--total", type=float, default=None, help="Total film duration (defaults to CONFIG.duration + 1.8 if end card separate)")
    args = ap.parse_args()

    cfg = load_config(args.config)
    sched, story_dur = compute_schedule(cfg)
    end_dur = min(2.0, float(cfg.get("endingDuration", 1.8)))
    total_dur = args.total if args.total is not None else (story_dur if cfg.get("showEndingInside") else story_dur + end_dur)
    n_total = int(round(total_dur * SR))

    tmp_dir = os.path.dirname(os.path.abspath(args.out))
    os.makedirs(tmp_dir, exist_ok=True)
    sched_path = os.path.splitext(args.out)[0] + ".schedule.json"
    with open(sched_path, "w") as f:
        json.dump({"duration": total_dur, "storyDuration": story_dur, "voiceMode": bool(cfg.get("voiceMode")), "entries": sched}, f, indent=2)

    print(f"Schedule ({len(sched)} entries, story={story_dur:.2f}s, total={total_dur:.2f}s, voice={bool(cfg.get('voiceMode'))}):")
    for s in sched:
        print(f"  {s['id']:3s} | {s['start']:5.2f}-{s['end']:5.2f}s | {s['light']:11s} | submit={str(s['submit']):7s} | events={len(s['keys']):2d} | {s['text']}")

    rng = random.Random(2026)
    mixL = array.array("f", [0.0]) * n_total
    mixR = array.array("f", [0.0]) * n_total

    loaded = {}
    missing_warned = set()

    def get_cue(stem):
        if stem in loaded:
            return loaded[stem]
        path = find_asset(args.assets, stem)
        if not path:
            if stem not in missing_warned:
                print(f"WARNING: audio cue '{stem}' not found in {args.assets} (.wav/.mp3/.m4a/.ogg/.flac)", file=sys.stderr)
                missing_warned.add(stem)
            loaded[stem] = None
            return None
        if not shutil.which("ffmpeg"):
            raise SystemExit("Mixing audio files needs ffmpeg on the PATH.")
        loaded[stem] = load_stereo(path, tmp_dir)
        return loaded[stem]

    piano = get_cue("piano")
    typing = get_cue("typing")
    key_slices = extract_keystrokes(typing) if typing else extract_keystrokes((array.array("f", [0.0]) * 1000, array.array("f", [0.0]) * 1000))
    click_sfx = synth_click(soft=bool(cfg.get("voiceMode")))
    tick_sfx = synth_tick()
    chime_sfx = synth_soft_chime()

    # Generic music envelope driven by entry flags (`musicDip`, `musicBloom`) — ZERO hardcoded entry IDs!
    if piano:
        p_dur = len(piano[0]) / SR
        dip_entries = [s for s in sched if s["musicDip"]]
        bloom_entries = [s for s in sched if s["musicBloom"]]
        has_arc = len(dip_entries) > 0 or len(bloom_entries) > 0
        if has_arc:
            p_env = [(0.0, 0.24)]
            for idx, s in enumerate(sched):
                frac = idx / max(1, len(sched) - 1)
                if s["musicDip"]:
                    p_env.append((s["start"] + 0.45, 0.07))
                    p_env.append((s["end"] - 0.12, 0.025))
                elif s["musicBloom"]:
                    p_env.append((s["start"] + 0.65, 0.78))
                    p_env.append((max(s["start"] + 0.7, s["end"] - 0.7), 0.86))
                else:
                    # Gentle arch rising through middle, softening near 70%
                    lvl = 0.28 + 0.54 * math.sin(min(1.0, frac * 1.15) * math.pi * 0.82)
                    p_env.append((s["start"] + 0.25, round(lvl, 3)))
            p_env.append((story_dur, 0.58))
            p_env.append((max(story_dur + 0.1, total_dur - 0.05), 0.0))
            p_env.sort(key=lambda pt: pt[0])
            if bloom_entries and p_dur > 58.0:
                b0 = bloom_entries[0]
                mix_in(mixL, mixR, piano, 0.0, n_total, gain=0.66, fade_in=1.2, fade_out=1.8, src_in=0.5, src_dur=b0["start"] + 0.4, env_pts=p_env)
                mix_in(mixL, mixR, piano, max(0.0, b0["start"] - 0.15), n_total, gain=0.78, fade_in=0.8, fade_out=2.2, src_in=51.8, src_dur=min(10.0, p_dur - 51.8), env_pts=p_env)
            else:
                mix_in(mixL, mixR, piano, 0.0, n_total, gain=0.66, fade_in=1.0, fade_out=2.0, src_in=0.0, src_dur=total_dur, env_pts=p_env)
        else:
            mix_in(mixL, mixR, piano, 0.0, n_total, gain=0.44, fade_in=0.5, fade_out=1.4, src_in=0.0, src_dur=total_dur)

    # Dynamic off-screen cue beds & one-shots discovered directly from entry.sound!
    CONTINUOUS_CUES = {"rain", "ambience", "room", "street", "city", "wind", "ocean", "crowd"}
    cue_spans = {}
    for s in sched:
        raw_cues = [c.strip() for c in str(s["sound"] or "").split(",") if c.strip()]
        for c in raw_cues:
            if c in ("silence", "raindrop"):
                continue
            if c in CONTINUOUS_CUES:
                cue_spans.setdefault(c, []).append(s)

    for cname, spans in cue_spans.items():
        asset = get_cue(cname)
        if not asset:
            continue
        pts = [(0.0, 0.0)]
        active_ids = {s["id"] for s in spans}
        for s in sched:
            if s["id"] in active_ids:
                pts.extend([(max(0.0, s["start"] - 0.25), 0.06), (s["start"] + 0.45, 0.50), (s["end"] - 0.35, 0.40)])
            else:
                pts.append((s["start"] + 0.35, 0.0))
        pts.append((total_dur - 0.05, 0.0))
        pts.sort(key=lambda p: p[0])
        mix_in(mixL, mixR, asset, 0.0, n_total, gain=0.38, fade_in=0.4, fade_out=0.8, src_in=0.0, src_dur=total_dur, env_pts=pts)

    for idx, s in enumerate(sched):
        raw_cues = [c.strip() for c in str(s["sound"] or "").split(",") if c.strip()]
        for c_i, cname in enumerate(raw_cues):
            if cname in CONTINUOUS_CUES or cname in ("silence", "raindrop"):
                continue
            if cname == "clock":
                for dt in [0.25, 1.05, 1.85, 2.65]:
                    if dt < s["dur"] - 0.3:
                        mix_in(mixL, mixR, tick_sfx, s["start"] + dt, n_total, gain=0.08, pan=0.32, speed=0.95)
                continue
            asset = get_cue(cname)
            if not asset:
                continue
            a_dur = len(asset[0]) / SR
            pan = -0.22 if ((idx + c_i) % 2 == 0) else 0.22
            if a_dur > 10.0:
                mix_in(mixL, mixR, asset, max(0.0, s["start"] - 0.40), n_total, gain=0.18, pan=pan, fade_in=0.6, fade_out=1.0, src_in=1.0, src_dur=min(s["dur"] + 0.8, a_dur - 1.0))
            else:
                mix_in(mixL, mixR, asset, s["start"] + 0.35 + c_i * 0.25, n_total, gain=0.15, pan=pan, fade_in=0.03, fade_out=0.18)

        # EXACT SYNC keystrokes OR gentle voice-mode soft taps!
        is_slow = s["slow"] or s["musicDip"] or ("silence" in str(s["sound"] or ""))
        for k in s["keys"]:
            if cfg.get("voiceMode"):
                mix_in(mixL, mixR, key_slices[rng.randrange(len(key_slices))], k["t"], n_total,
                       gain=rng.uniform(0.06, 0.10), pan=rng.uniform(-0.10, 0.10), fade_in=0.004, fade_out=0.025, speed=rng.uniform(0.75, 0.88))
            else:
                sl = key_slices[rng.randrange(len(key_slices))]
                if k["kind"] == "back":
                    spd = rng.uniform(0.82, 0.94); gn = rng.uniform(0.08, 0.12) * (0.76 if is_slow else 1.0)
                elif k["str"] == " ":
                    spd = rng.uniform(0.76, 0.88); gn = rng.uniform(0.09, 0.13) * (0.74 if is_slow else 1.0)
                else:
                    spd = rng.uniform(0.92, 1.14); gn = rng.uniform(0.11, 0.19) * (0.74 if is_slow else 1.0)
                mix_in(mixL, mixR, sl, k["t"], n_total, gain=gn, pan=rng.uniform(-0.18, 0.18), fade_in=0.002, fade_out=0.015, speed=spd)

        if s["submit"] is not None:
            mix_in(mixL, mixR, click_sfx, s["submit"] - 0.01, n_total, gain=0.36, pan=0.06)
            if cfg.get("mode") == "composer":
                mix_in(mixL, mixR, chime_sfx, s["submit"] + 0.06, n_total, gain=0.28, pan=0.0)

    pk = max(max(abs(x) for x in mixL), max(abs(x) for x in mixR), 1e-6)
    sc = min(1.0, 0.88 / pk)
    out = array.array("h", [0]) * (n_total * 2)
    for j in range(n_total):
        out[2*j] = int(clamp(mixL[j] * sc * 32767.0, -32767, 32767))
        out[2*j+1] = int(clamp(mixR[j] * sc * 32767.0, -32767, 32767))
    with wave.open(args.out, "wb") as w:
        w.setnchannels(2); w.setsampwidth(2); w.setframerate(SR); w.writeframes(out.tobytes())
    print(f"Wrote {args.out} ({total_dur:.2f}s, peak={pk:.3f}, {len(key_slices)} key slices)")

if __name__ == "__main__":
    main()
