# Endless zoom: house style

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before building.

One picture inside another, forever. An endless-zoom reel for **any number of worlds (`6` to `14`, or shorter `3` to `5` teasers)** and **any length (`12` to `40 s`, `30 fps` default)**, at `1080x1920` (9:16) or `1920x1080` (16:9). Every host nests the next world inside a **real physical contour** (`hole`: rooftop deck, doorway, table, plate, cup rim, phone LCD bezel, app card, puddle, pool edge, window pane, pupil, cabin window). The next world is clipped rigidly with deterministic CSS `clip-path: polygon(...)` (180 steps on ellipses and superellipses so curves stay smooth at full size) and a 3-stroke inner rim shadow clipped strictly **inside** the opening so nothing bleeds onto bright bezels.

## Format

| Thing | Value |
|---|---|
| Frame | `1080x1920` (9:16 default) or `1920x1080` (16:9). One template (`endless-zoom.tsx`) adapts to both shapes. |
| Length & worlds | `12` to `40 s`, `6` to `14` worlds (3 to 5 for quick teasers), `30 fps` default (works at any fps). |
| Safe area (9:16) | Keep optional end marks and labels between `8%` and `86%` width and `12%` and `78%` height. |
| Export | H.264, `--size <W>x<H> --fps <FPS> --bitrate 16 --target-lufs -14 --limiter-ceiling-dbtp -1`. |

## Method: how to build any endless zoom

1. **Choose `N` nested worlds (big scale jumps, clean chain).** Every world needs a real physical opening (`hole`) that frames the next world. When `loop: true`, the last world's framed opening returns directly into world `0`.
2. **Source unbranded stock originals.** Use `plastic stock "<query>" --aspect tall --limit 8` for `9:16` reels, or `--aspect wide` for `16:9` (or for wide/round holes inside a `9:16` reel). Inspect every photo at full size for readable signs, logos, or watermarks. Keep every credit in `work/credits.txt`. Never use AI-generated media.
3. **Never mirror a subject.** Place each child photo using `extRect: [x, y, w, h]` in its own `[0..1, 0..1]` rest-crop coordinates so the exact same rectangle renders both when nested inside its host's hole and when current at handover. Use full-size landscape/wide originals or a tighter rest crop so **real pixels** cover the entire hole. Extend only plain, empty margins (solid wall, dark wood, flat cloth, matte slate) by blurred directional edge fill — never mirror.
4. **Measure every contour and verify coverage with `corner-grid.py`.**
   ```sh
   python3 <project>/recipe/corner-grid.py host.jpg --canvas 1080x1920 --out work/grid.png
   python3 <project>/recipe/corner-grid.py child.jpg --canvas 1080x1920 --hole ellipse:0.50,0.50,0.22,0.12 --check-coverage
   ```
   `--check-coverage` prints `"Coverage: too tight"` whenever the child photo cannot cover its host's hole, along with the smallest covering rest crop (`--center cx,cy` shifts off-center subjects) and its exact real-pixel `extRect`.
5. **Compute durations (constant eye-perceived zoom speed).** For each world `k`, `computeInscribedRest` finds the largest `W:H`-proportioned rest crop `(cx, cy, r)` strictly inside `hole` (using per-world `inscribeMargin`, default `0.94`, clamped `0.80..0.999` — use `0.99..0.999` for exact `9:16` phone bezels). Handover zoom is `Z_k = 1 / (2 * r_k)`. After reserving any `screenHold` durations (each clamped `0..2.5 s`), move time is split strictly in proportion to `ln(Z_k)`:
   ```
   m_k = (ln(Z_k) / sum_j ln(Z_j)) * (totalDuration - sum_j screenHold_j)
   ```
   Every world therefore zooms at the exact same logarithmic speed (`d ln(scale) / dt`) with zero stalls, plus subtle continuous beat breathing (`beatPulse <= 0.12`).
6. **Keep nested screens populated.** `renderHoleNested` recurses to `depth < 3` (skipping sub-pixel layers below `1.2%` of frame width) so phone screens visible inside a host's hole show their real app screen from frame 0 instead of a blank stock LCD.
7. **Product screen captures (`1206x2622`).** Place portrait captures inside a photographed phone bezel with `screenSharp: true` on both host and screen, set per-world `inscribeMargin: 0.995` if the bezel is an exact `9:16` match, set `screenHold` up to `2.5 s` for a gentle `1.00 -> 1.08x` push, and add `revealAtWidth` (e.g. `0.18`) + `revealDur` (e.g. `0.40 s`) on the app screen world so the next hole stays hidden while reading and only fades in once the detail nears that share of frame width.
8. **Optional ending mark (`endMark`).** Set `CONFIG.endMark` to `{ svg, viewBox, name, tagline, duration, leadOut, color, accent, font }` to show any-`viewBox` mark, brand name, and one short line inside the phone safe area for at most `2.0 s`. When `loop: true`, it fades completely out `leadOut` seconds before `totalDuration` so the loop closes cleanly.
9. **Optional foreground parallax (`fgAsset`, `fgDepth`).** Only attach a moving front layer when the object has been **removed/inpainted from the photo underneath it**. Copying a cutout straight from the host photo without filling its place creates a doubled ghost halo while zooming.
10. **Split long films into short `<code>` clips.** Use `globalOffset` and `totalDuration` on consecutive `<code>` items snapped to exact `frame / fps` boundaries, binding only the images needed by each slice (`4–5` worlds keeps memory and render time low).

## Type, colour, and finish

Labels, counters, and progress bars are **OFF by default** (`showLabels: false`, no bottom progress line). Only set `showLabels: true` when requested.

| Role | Colour | Where it goes |
|---|---|---|
| Base void | `#07090F` (evening/noir) or `#1A2218` (daylight) | Behind layers and edge vignette |
| Mood accent | `CONFIG.accent` (default `#F5B971`) | Default life tint, optional label dot, end-mark tagline |
| Label & mark ink | `CONFIG.labelColor` (default `#F6F3EC`) | Optional pill labels and `endMark.name` |

Install your brand font (default `Plus Jakarta Sans`):
```sh
plastic fonts install "Plus Jakarta Sans" --styles 400,500,600,700
```

## Motion rules (with numbers)

- **Rigid contour clipping:** CSS `clip-path: polygon(...)` (`180` vertices on ellipses and superellipses). No SVG `<mask>`, `<feGaussianBlur>`, or `mixBlendMode`.
- **Clipped inner rim shadow:** 3 layered dark translucent SVG strokes (`strokeWidth: max(8, unit*0.018)`, `max(5, unit*0.010)`, `max(2.5, unit*0.0045)`), clipped strictly **inside** the contour (`clipPath: cssClip`) so bright bezels stay crisp. `rimShadow: 0.42` (`0.35x` when `screenSharp: true`).
- **Fixed-point exponential camera:** `F = (cx - r) / (1 - 2r)` pivots zoom radially outward with zero sideways drift.
- **Subtle micro-life & grain:** Optional per-world `life` (`lights | bokeh | candle | dust | steam | rain | water | iris | glare | none`), vignette (`0.28`), and plain-opacity unified grain (`0.018`).

## Editing rules (1–14) across the chain

- Rules `2, 4, 6, 8, 10, 12`: Constant log-scale camera with beat breathing (`2, 6, 10`), opening-to-closing loop (`12`), one mood accent (`8`), and radial pull-in through real frames (`4`).
- Rules `1, 5, 7`: Cut straight from key frame to key frame (`1`), match physical round/rectangular openings across every handover (`5`), keep real material texture (`7`).
- Rules `3, 9, 11, 13`: Show the app screen, hold it still up to `2.5 s`, then reveal the detail (`3, 13`), dip audio briefly on slow/key worlds (`9`), bridge sound with passing air across each crossing (`11`).

## Sound map

- Try `plastic music <project> calm --bpm 120` first (or `plastic stock "<mood>" --audio` second).
- Or synthesize a seamless-loop 48 kHz stereo soundtrack synced to your exact world durations using the included script:
  ```sh
  python3 <project>/recipe/build_audio.py --duration 30 --bpm 120 --mood evening --weights <w1,w2,...> --out work/audio.wav
  ```
- Export with `--target-lufs -14 --limiter-ceiling-dbtp -1`.

## Verification scripts included in this folder

- `corner-grid.py` — normalized `[0..1]` grid overlay, off-center `--center`, quad preview `--corners`, and `--hole ... --check-coverage` (`"too tight"` + exact smallest real-pixel crop).
- `build_audio.py` — zero-dependency seamless-loop Shepard-Risset + soft beat + passing-air WAV generator for any `N`, duration, BPM, and mood.
- `check_joins.py` — 30 fps zoom-compensated frame-diff check reporting worst 5 jumps and stalls (`< 1.2`).
- `templates/endless-zoom.tsx` — the single reusable template. Edit `CONFIG` only.

## Common failures checklist

- **Black crescent slivers inside oval/superellipse holes:** Run `corner-grid.py --check-coverage` on every child before rendering; never rely on center-cropping a portrait shot into a wide hole.
- **Doubled ghost rim/phone/cup:** Remove `fgAsset` from any world where the foreground object is still present in the photo underneath.
- **Repeated/mirrored subjects:** Never mirror. Use wide originals or a tighter real-pixel crop from `corner-grid.py`.
- **Dark rim bleeding onto white phone bezels:** Keep the rim `<svg>` inside `clipPath: cssClip` (built into the template).
- **Detail hole stamping over a readable app screen:** Set `screenHold` (up to `2.5 s`), `revealAtWidth` (`0.18`), and `revealDur` (`0.40`).
- **End mark colliding with the loop seam:** Keep `endMark.duration <= 2.0` and `leadOut >= 0.15` when `loop: true`.
- **Stalls or popping joins:** Weight durations by `ln(handoverZoom)`, keep `beatPulse <= 0.12`, and run `check_joins.py` on the exported MP4.
