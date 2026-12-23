# Chat story launch: house style

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before cutting.

A 14 to 18 s pure-white launch film that tells product news as a live text conversation. It opens on pure white with nothing but one centered app icon; a floating preview card springs out of it; the camera pulls back to show the neutral phone inbox it lives in, then dives straight into the thread. Bubbles arrive in real chat rhythm (typing dots that morph into text, a pause, two quick ones, a reply from the other side in the brand accent, a late joke), each pushing older bubbles upward with spring weight while the camera tracks the reading point and finally pulls back to show the phone edges and quick-reply chips. A brief silence breath sets up two clean white end cards: the brand wordmark, then a small centered illustration that completes the joke.

## Format

| Thing | Value |
|---|---|
| Frame | `1440x1080` (4:3 default), `1920x1080` (16:9), or `1080x1920` (9:16). All three templates adapt cleanly to every shape using `unit = Math.min(width, height)`. |
| Frame rate & length | `30 fps`, `14 to 18 s` (`14.80 s` = `444 frames` default). All cuts sit on exact `frame / 30` boundaries. |
| Export | H.264, `--size 1440x1080 --fps 30 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1` (or `1920x1080` / `1080x1920`). |

## Type and colour

Everything sits on pure `#FFFFFF`. Only one brand accent (`CONFIG.accent`, default `#0F52C7`) leads the eye; the icon gradient, unread dot, outgoing bubble, send button, reaction border and closing illustration accent all derive automatically from `CONFIG.accent`. Never copy existing messaging apps' colours, curved bubble tails, status bars, or third-party app icons.

| Role | Colour | Where it goes |
|---|---|---|
| Canvas | `#FFFFFF` | Full-frame background across all three scenes and phone screen |
| Primary ink | `#14161B` / `#0D0E11` | Incoming text, preview card, inbox chrome, wordmark, illustration lines |
| Muted UI ink | `#6B7280` / `#9CA3AF` | Contact labels, inbox previews, timestamps, compose placeholder |
| Incoming bubble | `#F1F2F6` | Incoming messages and typing-dots bubble |
| Brand accent | `CONFIG.accent` (`#0F52C7`) | App icon gradient, unread dot, outgoing reply bubble, send button, reaction accent, closing illustration gag |

| Role | Google Font | Weight | Size (% of `min(W, H)`) |
|---|---|---|---|
| Chat bubbles & UI | `Plus Jakarta Sans` (`Inter` fallback) | 400–700 | Bubbles `4.8–5.3%`, preview `6.6%`, quick replies `3.6%` |
| Closing wordmark | `Fraunces` (`Georgia` fallback) | 700 | `10.2%` (auto-scaled inside `80%` width for long names up to 14+ chars) |

Install required fonts before rendering:
```sh
plastic fonts install "Plus Jakarta Sans" --styles 400,500,600,700
plastic fonts install "Inter" --styles 400,500,600,700
plastic fonts install "Fraunces" --styles 600,700
```

## Pictures: stock only

Use real unbranded Pexels portraits (`plastic stock "smiling young person portrait studio headshot" --aspect square`) for the 4 neighbor avatars in the phone inbox (`avatar1..avatar4`), and optionally for a picture message inside `chat-thread.tsx`. Inspect every contact sheet at full size for logos or watermarks, and keep all credits in `work/credits.txt`. Clean monogram avatars draw automatically if stock assets are omitted. Never use AI-generated images or video.

## Scene grammar (fractions of reel length D = 14.80 s)

| # | Scene | From | To | Dur (s) | What happens and how it joins | Template | Editing rules used (1–14) |
|---|---|---|---|---|---|---|---|
| 1 | Icon to Phone | `0.000` | `0.318` | `4.70` | Pure white with lone centered icon; preview card springs out with slight tilt and unread dot (`1.25 s`); camera pulls back with `MotionBlur` on the music drop (`3.10–4.25 s`) to show the neutral phone inbox; fast dive (`4.46–4.70 s`) punches into the center icon onto pure white. | `icon-to-phone.tsx` | 2 Beat sync, 3 Show tap/cause, 4 Pull back for scale & push in, 6 Carry motion across cut, 8 Lead with one colour, 11 Sound moves with object |
| 2 | Chat Thread | `0.318` | `0.818` | `7.40` | Dive momentum settles onto Message 1 centered on pure white; 4–14 messages from `CONFIG.messages` arrive in real chat rhythm (bouncing typing dots morphing smoothly into text, quick double beats, accent-coloured outgoing reply with optional reaction pill, late comedic pause); compose bar rises on message 3; camera pulls back with `MotionBlur` on the final joke to reveal neutral phone bezels and quick-reply chips, holding `~2.35 s`. | `chat-thread.tsx` | 1 Pacing (key beats only), 2 Beat sync, 4 Camera tracking & pullback, 6 Carry motion / slow down to read, 7 Keep material through morph, 8 Lead with one colour, 10 Rhythm across uneven pauses, 11 Panned pops/taps, 13 Hold the punchline |
| 3 | End Card | `0.818` | `1.000` | `2.70` | After a `0.28 s` silence breath, hard cut on pure white to centered `Fraunces` wordmark held `1.0 s`, then hard cut at exact center to a small playful mark + gag illustration (`1.7 s`) completing the final message's joke. | `end-card.tsx` | 5 Position-locked match cut, 7 Build closing gag from the mark, 9 Silence before reveal, 12 Callback to opening white mark, 13 Hold the big word |

## Motion rules (with numbers)

- **Damped spring physics, zero linear ease.** Preview pop and bubble arrivals use an underdamped spring (`freq = 16.5`, `damp = 0.62–0.67`, ~5–6% overshoot, settling cleanly within `0.45 s`). Older bubbles slide upward with weighted ease (`1 - (1 - u)^3.6` over `0.28–0.38 s`). Reaction pills pop with tighter spring (`freq = 20`, `damp = 0.56`).
- **Morph typing dots in place.** Incoming typing bubbles share the exact `#F1F2F6` fill and corner radius of incoming messages and expand smoothly from `typingW` to full bubble width/height when text lands (change the shape, keep the material).
- **Speed-adaptive optical `MotionBlur`.** Use `<MotionBlur>` with `shutter={180..200}`, `samples={12..14}` during the phone pull-back and thread dive (`icon-to-phone.tsx`), `shutter={160..175}`, `samples={10..12}` during dive arrival and final phone pull-back (`chat-thread.tsx`), `shutter={110}`, `samples={6}` on the first `0.09 s` of bubble pops, and `shutter={0}`, `samples={1}` on holds and `end-card.tsx`.
- **Living reading space.** Keep a tiny slow vertical drift (`0.4%` of `unit`) during chat holds so the thread feels alive, and hold the final punchline at least `2.0–2.4 s` so every viewer reads both the joke and the quick-reply chips comfortably.
- **Driven 100% by `CONFIG.messages`.** Never hardcode bubble heights or camera positions per message. The deterministic text wrapper measures every bubble (including optional picture messages and reactions) and auto-fits 4 to 14 messages of any length cleanly inside `CONFIG.duration`.

## Sound map

No voiceover. Charm comes from crisp timing, a light musical pulse, and tiny tactile chat sounds:
- **Music bed (`0.00–14.80 s`)**: Build the upbeat electronic groove (`~124 BPM`) with `plastic music <project> upbeat --bpm 124` (or pull an alternative track with `plastic stock --audio`). Keep sparse soft marimba ticks during `0.10–3.45 s` (lone icon + preview), drop the full upbeat groove cleanly at `3.50 s` right on the phone pull-back whip, cut to a clean `0.28 s` silence breath (`11.82–12.10 s`) right before the brand wordmark, then hit one warm resolving chord on `12.10 s` fading to calm silence by `14.3 s`.
- **Tactile SFX**:
  - Preview pop (`1.25 s`, centered)
  - Soft airy pull-back whoosh (`3.38 s`) and dive whoosh (`4.48 s`)
  - Quiet typing micro-taps (`-15%` pan) during each typing-dots window
  - Warm incoming bubble pops (`-18%` pan) on every incoming message landing
  - Bright two-tone outgoing send chime-pop (`+22%` pan) on the user's accent reply
  - Tiny crisp reaction tick (`+18%` pan) when the reaction badge pops
  - Playful two-note mute/toggle blip (`13.10 s`) right on the closing illustration cut
- **Master**: Export with `--target-lufs -14 --limiter-ceiling-dbtp -1`.

## Templates

Copy all three templates from `<project>/recipe/templates/` into `work/`, edit only the `CONFIG` block at the top of each file, and test each with `plastic code check work/<file> --width <W> --height <H> --fps 30 --duration <D> --sheet check.png`.

| Template | Purpose | Key `CONFIG` fields | Assets |
|---|---|---|---|
| `icon-to-phone.tsx` | Pure white icon -> preview pop -> neutral phone inbox pull-back -> thread dive | `brandName`, `accent`, `markPath`, `previewText`, `inboxTitle`, `statusTime`, `verified`, `pinnedLeft`, `pinnedRight`, `inboxRows`, `previewAt`, `pullBackStart`, `pullBackEnd`, `diveStart`, `duration` | `avatar1..avatar4` (optional Pexels portraits) |
| `chat-thread.tsx` | Dynamic 4–14 message thread with typing dots, spring bubbles, picture messages, reactions, camera tracking & closing phone pullback | `brandName`, `accent`, `placeholderPrefix`, `quickReplies`, `messages` (`[{side, text, pause, typing, image?, reaction?}]`), `autoFitDuration`, `endHold`, `duration` | optional picture-message asset keys referenced by `msg.image` |
| `end-card.tsx` | Pure white editorial wordmark -> hard-cut joke-completing illustration | `brandName`, `accent`, `ink`, `markPath`, `wordmarkFont`, `illustrationMode` (`'muted-call' \| 'coffee-break' \| 'party-hat' \| 'custom'`), `illustrationAt`, `duration` | `illustration` (optional custom image) |

## Common failures checklist

- **Copying existing messaging apps**: Using trademarked chat bubble blues, curved hook tails, platform-specific camera cutouts, or third-party avatars. Keep the neutral pinhole-camera aluminum slab, `10:24` status bar, asymmetric rounded-rect bubbles, and `CONFIG.accent` outgoing fill.
- **Clipped bubbles or cramped 9:16 text**: Hardcoding bubble heights or using tiny font sizes that break on mobile. Always let `chat-thread.tsx` measure bubbles from `CONFIG.messages`, keep bubble text around `4.8–5.3%` of `min(W, H)`, and test 4-message, 14-message, 3-letter, and 14-letter configs at both `1440x1080` and `1080x1920`.
- **Hardcoded brand colours or web addresses**: Leaving `#0F52C7` or invented web domains anywhere outside `CONFIG`. Every accent tint and badge derives from `CONFIG.accent`; show only the real `brandName` unless the user supplies a domain.
- **Rushed punchline**: Cutting to the wordmark before the viewer finishes reading the final joke and quick replies. Keep `endHold >= 2.2 s` after the last bubble lands.
- **Flat or noisy audio**: Running music unbroken through the wordmark cut or skipping tactile pops. Drop the music `0.25–0.35 s` before `end-card.tsx`, pan incoming pops slightly left and outgoing sends slightly right, and normalize to `-14 LUFS`.
