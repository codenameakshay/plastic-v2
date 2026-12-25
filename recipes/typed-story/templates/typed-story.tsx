// size: 1920x1080 (16:9) or 1080x1920 (9:16)
// Typed story (Round 2) — cinematic typing narrative engine.
// Supports mode: "search" and mode: "composer" (composerStyle: "light" | "dark", optional voiceMode,
// name chips each with own amount, and optional real app screenshot via assets[result.screenAsset]).
// Lighting changes per entry via entry.light ("rain-night" | "cold-2am" | "morning-sun" | "warm-lamp" | "afternoon" | "winter-grey").
// Camera lives close on the words (4.4%+ H field text, up to 9% H tracking the caret on emotional beats; wide only on marked entries).
// Edit CONFIG only. Zero brands, URLs, or people outside CONFIG.

import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, width, height, fps = 30, assets = {} }) {
  const CONFIG = {
    mode: "search", // "search" | "composer"
    composerStyle: "dark", // "light" | "dark" (used when mode === "composer")
    cardStyle: "", // "" (follows composerStyle) | "dark" | "white"
    composerLeadingIcon: "none", // "none" | "plus"
    voiceMode: false, // true = words arrive in spoken phrase groups with glowing accent mic & live waveform
    thinkingGlowColors: [], // Optional array of hex colors for submit-to-result glow (empty derives from accent)
    safeArea: true, // At 9:16 portrait, keeps main field & cards inside 8%–86% W and 12%–78% H
    name: "Linden", // Brand / product name (3 to 14+ chars auto-fit)
    tagline: "", // Optional quiet label under header mark
    accent: "#2B5B84", // Single brand accent; every tint, glow, highlighter, ring, and mic derives from this
    theme: "paper", // "paper" | "dark" (for search mode; composer mode uses composerStyle)
    ground: "", // Optional explicit background hex override
    ending: "Keep looking.", // Used when showEndingInside is true
    endingDuration: 1.8, // Capped at <= 2.0 s when showEndingInside is true
    showEndingInside: false, // false when paired with end-card.tsx
    showDateHint: true,
    showSuggestions: true,
    fontDisplay: "Fraunces",
    fontSans: "Plus Jakarta Sans",
    fontMono: "JetBrains Mono",
    markAsset: "", // Optional asset key in `assets` for a custom logo image (non-square logos preserve aspect)
    markRadius: 0, // Opt-in corner radius for markAsset
    markViewBox: "0 0 32 32", // SVG viewBox for markPaths (any aspect/bounds)
    markPaths: [
      { d: "M22.8 8.4A10.2 10.2 0 1 0 25.4 19.6", fill: false, strokeWidth: 2.8 },
      { d: "M16 16m-3.1 0a3.1 3.1 0 1 0 6.2 0a3.1 3.1 0 1 0-6.2 0", fill: true, strokeWidth: 0 },
    ],
    inputPlaceholder: "Search anything...",
    composerPlaceholder: "Speak or type a request...",
    composerButtonLabel: "Send",
    composerHeader: "Ready",
    resultShowLine: false, // Composer cards omit explanatory sentences by default
    duration: 46.2, // Story clip duration in seconds (+ 1.8 s end-card.tsx = 48.0 s total)
    // Story array: pacing computes automatically from length/typos/holds/overrides.
    // Entry fields: id, date, light, camera ("close"|"wide"|"macro"), text, typos[], hesitate, holdCaretAfter,
    // suggestions[], hoverSuggestion, highlightSuggestion, result, sound, weight, duration, holdResult, holdField, slow.
    story: [
      {
        id: "e1",
        date: "Night · Rain",
        light: "rain-night",
        camera: "macro",
        cameraOpen: 1.72,
        text: "puppy found in box what to do",
        typos: [{ type: "stray dog", pause: 0.36, back: 9, pauseAfter: 0.18 }],
        suggestions: [
          "puppy found in box what to do",
          "puppy found in box keep it",
          "puppy found in box how to warm",
          "how to tell your landlord you have a dog",
        ],
        result: {
          kind: "snippet",
          source: "Care Notes · Tonight",
          title: "First night home",
          line: "Warm towel, quiet room, small bowl of water.",
          ghostLines: [
            "Overnight clinics nearby — open 24 hours, call before arriving.",
            "Keep lights low and avoid loud sounds during the first night.",
          ],
        },
        sound: "rain,whimper",
        weight: 1.18,
      },
      {
        id: "e2",
        date: "Day 1 · 2:14 am",
        light: "cold-2am",
        camera: "close",
        text: "puppy wont stop ",
        typos: [{ type: "crying", pause: 0.44, back: 6, pauseAfter: 0.30, appendAfterText: true }],
        suggestions: [
          "puppy wont stop crying first night",
          "can a puppy sleep in my hoodie",
          "am i a bad dog parent",
        ],
        sound: "whine,clock",
        weight: 0.88,
      },
      {
        id: "e3",
        date: "Day 1 · 3:08 am",
        light: "cold-2am",
        camera: "wide",
        text: "how to sleep on the floor comfortably",
        suggestions: [
          "how to sleep on the floor comfortably",
          "how to sleep next to a nervous puppy",
          "will my back ever recover",
        ],
        result: {
          kind: "snippet",
          source: "Late-Night Guide",
          title: "Sleeping beside a new puppy",
          line: "Fold two blankets under your hips. Lie still until they breathe slow.",
          ghostLines: [
            "A steady heartbeat calms early separation fear.",
            "Keep a water bottle wrapped in fleece beside their bed.",
          ],
        },
        sound: "floor,sigh",
        weight: 1.00,
      },
      {
        id: "e4",
        date: "Week 2",
        light: "morning-sun",
        camera: "close",
        text: "good names for a yellow dog",
        typos: [{ type: "small puppy", pause: 0.30, back: 11, pauseAfter: 0.14 }],
        suggestions: [
          "good names for a yellow dog",
          "names that mean found",
          "names that sound good yelling at a park",
          "how to know if a dog knows its name",
        ],
        hoverSuggestion: 1,
        sound: "bark,laugh",
        weight: 0.88,
      },
      {
        id: "e5",
        date: "Month 3",
        light: "warm-lamp",
        camera: "close",
        text: "why does my dog steal one sock",
        suggestions: [
          "why does my dog steal one sock",
          "why does my dog hide only the left shoe",
          "is missing one sock forever normal",
        ],
        result: {
          kind: "snippet",
          source: "Behavior Journal",
          title: "The missing sock habit",
          line: "They keep what smells most like you.",
          ghostLines: [
            "Tie a clean worn cotton shirt in a loose knot as a safe alternative.",
            "Most dogs gather soft items when settling for an afternoon nap.",
          ],
        },
        sound: "door,steps",
        weight: 0.90,
      },
      {
        id: "e6",
        date: "Year 1",
        light: "morning-sun",
        camera: "wide",
        text: "can dogs eat birthday cake",
        suggestions: [
          "can dogs eat birthday cake",
          "can dogs eat frosting",
          "dog cake banana peanut butter",
          "is xylitol safe for dogs",
        ],
        result: {
          kind: "snippet",
          source: "Vet Kitchen · Checked",
          title: "Safe first-birthday treat",
          line: "Skip frosting & chocolate. Mash banana, oats & unsalted peanut butter.",
          ghostLines: [
            "Never use sweeteners containing xylitol, raisins, grapes, or cocoa.",
            "Bake small soft portions and let cool completely before serving.",
          ],
        },
        sound: "laugh,bark",
        weight: 0.96,
      },
      {
        id: "e7",
        date: "Year 3",
        light: "afternoon",
        camera: "wide",
        text: "apartments that allow dogs",
        suggestions: [
          "apartments that allow dogs near a park",
          "apartments that allow dogs ground floor",
          "best sunny spot for a dog bed",
        ],
        result: {
          kind: "map",
          source: "Neighborhood Map",
          title: "Parkside Walk · Ground floor",
          line: "2 rooms · south window · 4 min to the park",
          mapPins: [
            { x: 0.24, y: 0.34, label: "Oak Court" },
            { x: 0.56, y: 0.52, label: "Parkside Walk", hero: true },
            { x: 0.78, y: 0.30, label: "Elm Row" },
          ],
          mapParkLabel: "Cedar Park",
        },
        sound: "train,door",
        weight: 1.00,
      },
      {
        id: "e8",
        date: "Year 6",
        light: "winter-grey",
        camera: "close",
        text: "dog limping after morning walk",
        suggestions: [
          "dog limping after morning walk",
          "when to see a vet for limping",
          "is my dog okay",
        ],
        result: {
          kind: "snippet",
          source: "Vet Triage",
          title: "When to call your vet",
          line: "Check paw pads first. If it lasts past a day, call your vet.",
          ghostLines: [
            "Keep walks brief on soft grass and avoid stairs tonight.",
            "Watch for swelling, heat, or reluctance to stand.",
          ],
        },
        sound: "rain,door",
        weight: 0.92,
      },
      {
        id: "e9",
        date: "Year 8",
        light: "winter-grey",
        camera: "macro",
        text: "how to keep an old dog happy",
        typos: [{ type: "is my dog getting slow", pause: 1.08, back: 22, pauseAfter: 0.34 }],
        suggestions: [
          "how to keep an old dog happy",
          "best soft beds for senior dogs",
          "do dogs know how much we love them",
        ],
        hoverSuggestion: 2,
        sound: "clock,sigh",
        weight: 1.24,
      },
      {
        id: "e10",
        date: "Year 12",
        light: "warm-lamp",
        camera: "close",
        text: "ramp for old dog stairs",
        suggestions: [
          "ramp for old dog stairs",
          "non slip mat for wooden steps",
          "how to carry a big old dog safely",
        ],
        result: {
          kind: "snippet",
          source: "Senior Care Guide",
          title: "Choosing a stair ramp",
          line: "Gentle slope, rubber grip, low side rail. One slow step at a time.",
          ghostLines: [
            "Raise water and food bowls slightly to ease neck and shoulder strain.",
            "Add low rugs on bare floors for confident footing.",
          ],
        },
        sound: "stairs",
        weight: 0.94,
      },
      {
        id: "e11",
        date: "Year 14",
        light: "winter-grey",
        camera: "macro",
        text: "how do you know when its time",
        hesitate: { at: 0.52, pause: 0.72 },
        suggestions: [
          "how do you know when its time",
          "more good days than bad",
          "just sit with them",
        ],
        slow: true,
        musicDip: true,
        holdField: 1.45, // Over 1.0 s pure held breath with nothing but caret and grey light
        sound: "silence,raindrop",
        weight: 1.22,
      },
      {
        id: "e12",
        date: "Later · Rain",
        light: "rain-night",
        camera: "wide",
        text: "dog adoption near me",
        typos: [{ type: "empty", pause: 0.58, back: 5, pauseAfter: 0.36 }],
        suggestions: [
          "dog adoption near me",
          "senior dogs waiting for a home",
          "how to sleep on the floor comfortably",
        ],
        highlightSuggestion: 2,
        slow: true,
        musicBloom: true,
        holdField: 1.9,
        sound: "rain,whimper",
        weight: 1.26,
      },
    ],
  };

  // --- Pure deterministic helpers ---
  const C = CONFIG;
  const A = { position: "absolute" };
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const lerp = (a, b, t) => a + (b - a) * t;
  const easeOutCubic = (u) => 1 - Math.pow(1 - clamp(u, 0, 1), 3);
  const easeInOutCubic = (u) => {
    const x = clamp(u, 0, 1);
    return x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
  };
  const easeOutExpo = (u) => {
    const x = clamp(u, 0, 1);
    return x >= 1 ? 1 : 1 - Math.pow(2, -10 * x);
  };
  const hexToRgb = (hex) => {
    const h = String(hex || "#2B5B84").replace("#", "").trim();
    const f = h.length === 3 ? h.split("").map((ch) => ch + ch).join("") : h.slice(0, 6);
    const n = parseInt(f, 16);
    if (Number.isNaN(n)) return [43, 91, 132];
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const mixHex = (a, b, wa) => {
    const [r1, g1, b1] = hexToRgb(a);
    const [r2, g2, b2] = hexToRgb(b);
    const w = clamp(wa, 0, 1);
    const h2 = (x) => Math.round(x).toString(16).padStart(2, "0");
    return `#${h2(r1 * w + r2 * (1 - w))}${h2(g1 * w + g2 * (1 - w))}${h2(b1 * w + b2 * (1 - w))}`;
  };
  const rgba = (hex, alpha) => {
    const [r, g, b] = hexToRgb(hex);
    return `rgba(${r},${g},${b},${clamp(alpha, 0, 1).toFixed(3)})`;
  };

  const isComposer = C.mode === "composer";
  const isDark = isComposer ? (C.composerStyle === "dark") : (C.theme === "dark");
  const isPortrait = height > width;
  const unit = Math.min(width, height);
  const accent = C.accent || "#2B5B84";
  const accentSoft = isDark ? mixHex(accent, "#151720", 0.28) : mixHex(accent, "#FFFFFF", 0.14);
  const accentSofter = isDark ? mixHex(accent, "#151720", 0.18) : mixHex(accent, "#FFFFFF", 0.08);
  const accentDeep = isDark ? mixHex(accent, "#FFFFFF", 0.78) : mixHex(accent, "#0D131A", 0.80);
  const accentBright = mixHex(accent, "#FFFFFF", 0.76);

  // Per-entry light presets (tell passage of time across pure paper — zero room photos!)
  const getLightPalette = (lightKey) => {
    if (isDark) {
      const darkBase = C.ground || "";
      switch (lightKey) {
        case "rain-night":
          return { bg: darkBase || "#0A0D13", surface: "#121620", surfaceSoft: "#1A202D", border: "#262F40", ink: "#F3F5F8", inkSoft: "#B6BECC", inkMuted: "#7E899C", washTop: "rgba(130,165,212,0.16)", washEdge: "rgba(3,5,10,0.72)", kind: "rain-night" };
        case "cold-2am":
          return { bg: darkBase || "#090C12", surface: "#111622", surfaceSoft: "#182032", border: "#252E44", ink: "#F2F4F8", inkSoft: "#B3BCD0", inkMuted: "#7A849A", washTop: rgba(accent, 0.22), washEdge: "rgba(2,4,9,0.76)", kind: "cold-2am" };
        case "morning-sun":
          return { bg: darkBase || "#110F0C", surface: "#1A1713", surfaceSoft: "#26211A", border: "#362E24", ink: "#F8F4EC", inkSoft: "#C7BDAE", inkMuted: "#8F8474", washTop: "rgba(232,188,118,0.18)", washEdge: "rgba(8,6,4,0.68)", kind: "morning-sun" };
        case "warm-lamp":
          return { bg: darkBase || "#120E0B", surface: "#1B1511", surfaceSoft: "#271F19", border: "#382C22", ink: "#F8F2EA", inkSoft: "#C8BAAB", inkMuted: "#908172", washTop: "rgba(236,166,94,0.20)", washEdge: "rgba(8,5,3,0.70)", kind: "warm-lamp" };
        case "afternoon":
          return { bg: darkBase || "#0D100F", surface: "#151A18", surfaceSoft: "#1E2522", border: "#2C3531", ink: "#F2F5F3", inkSoft: "#B5C0BA", inkMuted: "#7E8A84", washTop: "rgba(176,204,186,0.14)", washEdge: "rgba(4,6,5,0.70)", kind: "afternoon" };
        case "winter-grey":
          return { bg: darkBase || "#0E1014", surface: "#161920", surfaceSoft: "#1F232C", border: "#2B313C", ink: "#ECEFF3", inkSoft: "#AEB5C0", inkMuted: "#78808C", washTop: "rgba(148,162,182,0.12)", washEdge: "rgba(3,4,7,0.74)", kind: "winter-grey" };
        default:
          return { bg: darkBase || "#0B0C10", surface: "#14171F", surfaceSoft: "#1B1F2A", border: "#262B38", ink: "#F4F2EE", inkSoft: "#B9BAC4", inkMuted: "#7E8290", washTop: rgba(accent, 0.16), washEdge: "rgba(3,4,7,0.68)", kind: lightKey || "cold-2am" };
      }
    }
    const base = C.ground || "";
    switch (lightKey) {
      case "rain-night":
        return { bg: base || "#E6EBF1", surface: "#F9FBFD", surfaceSoft: "#DCE3EC", border: "#CDD5E0", ink: "#14171C", inkSoft: "#444C58", inkMuted: "#687280", washTop: "rgba(182,198,218,0.34)", washEdge: "rgba(44,56,74,0.22)", kind: "rain-night" };
      case "cold-2am":
        return { bg: base || "#E4E9F2", surface: "#FAFBFD", surfaceSoft: "#D8E0EE", border: "#C8D2E2", ink: "#131720", inkSoft: "#424B5E", inkMuted: "#677288", washTop: rgba(accent, 0.14), washEdge: "rgba(24,34,54,0.26)", kind: "cold-2am" };
      case "morning-sun":
        return { bg: base || "#FBF5E8", surface: "#FFFDF8", surfaceSoft: "#F2E8D2", border: "#E3D7BC", ink: "#1A1610", inkSoft: "#544938", inkMuted: "#7E7058", washTop: "rgba(255,232,175,0.42)", washEdge: "rgba(164,132,80,0.16)", kind: "morning-sun" };
      case "warm-lamp":
        return { bg: base || "#F6EFE2", surface: "#FFFDF9", surfaceSoft: "#EDE2CE", border: "#DDD0B8", ink: "#1B1611", inkSoft: "#554738", inkMuted: "#7F6E5A", washTop: "rgba(246,198,128,0.36)", washEdge: "rgba(96,68,42,0.22)", kind: "warm-lamp" };
      case "afternoon":
        return { bg: base || "#F4F6F1", surface: "#FFFFFF", surfaceSoft: "#E7ECE4", border: "#D7DFD3", ink: "#151814", inkSoft: "#485046", inkMuted: "#6F786C", washTop: "rgba(238,246,232,0.48)", washEdge: "rgba(92,108,88,0.14)", kind: "afternoon" };
      case "winter-grey":
        return { bg: base || "#E8EBEE", surface: "#F9FAFB", surfaceSoft: "#DDE1E6", border: "#CDD2D8", ink: "#16181B", inkSoft: "#4B5058", inkMuted: "#707782", washTop: "rgba(218,224,232,0.35)", washEdge: "rgba(74,82,94,0.22)", kind: "winter-grey" };
      default:
        return { bg: base || "#F6F3EC", surface: "#FFFFFF", surfaceSoft: "#EDE8DF", border: "#DED7CA", ink: "#171614", inkSoft: "#4E4A43", inkMuted: "#777167", washTop: rgba(accent, 0.06), washEdge: "rgba(86,78,64,0.14)", kind: "paper" };
    }
  };

  // --- Layout metrics: HUGE intimate typography! Words are the actors ---
  // At 16:9 (1920x1080): fieldW ~ 76%, inputText >= 4.4% H (48px+!), suggestions >= 3.0% H (33px+)
  // At 9:16 (1080x1920): fieldW = 90%, inputText >= 5.6% W (60px+!), wraps 2-3 lines inside growing box, centered ~42% H!
  const safePadX = isPortrait ? Math.round(width * (C.safeArea ? 0.08 : 0.05)) : Math.round(width * 0.08);
  const safeRightX = isPortrait ? Math.round(width * (C.safeArea ? 0.14 : 0.05)) : Math.round(width * 0.08);
  const safeMaxW = width - safePadX - safeRightX;
  const fieldW = isPortrait ? safeMaxW : Math.round(Math.min(width * 0.76, 1460));
  const fieldLeftPos = isPortrait ? safePadX : Math.round((width - fieldW) / 2);
  const fieldCenterX = fieldLeftPos + fieldW / 2;
  const inputFontSize = isPortrait ? Math.round(width * 0.056) : Math.round(height * 0.045); // 60px @ 1080w, 49px @ 1080h
  const inputLineH = Math.round(inputFontSize * 1.24);
  const suggFontSize = isPortrait ? Math.round(width * 0.042) : Math.round(height * 0.0315); // 45px @ 1080w, 34px @ 1080h
  const fieldMinH = isPortrait ? Math.round(width * 0.142) : Math.round(height * 0.106);
  const fieldPadX = isPortrait ? Math.round(width * 0.048) : Math.round(height * 0.034);
  const fieldPadY = isPortrait ? Math.round(width * 0.034) : Math.round(height * 0.022);
  const fieldRadius = isPortrait ? Math.round(width * 0.042) : Math.round(height * 0.028);
  const brandFontSize = isPortrait ? Math.round(width * 0.095) : Math.round(height * 0.064);
  const nameLenFactor = C.name.length > 9 ? clamp(10.5 / C.name.length, 0.56, 1) : 1;
  const effectiveBrandSize = Math.round(brandFontSize * nameLenFactor);
  const dateFontSize = isPortrait ? Math.round(width * 0.029) : Math.round(height * 0.0175);
  const resSourceSize = isPortrait ? Math.round(width * 0.027) : Math.round(height * 0.0165);
  const resTitleSize = isPortrait ? Math.round(width * 0.046) : Math.round(height * 0.028);
  const resHeroSize = isPortrait ? Math.round(width * 0.072) : Math.round(height * 0.054); // Big editorial serif straight on lit page!
  const resAmountSize = isPortrait ? Math.round(width * 0.128) : Math.round(height * 0.076); // Largest element on composer card!

  // Deterministic wrapping estimate for caret tracking & growing 9:16 box
  const charAdvance = (ch) => {
    if (ch === " ") return 0.28;
    if ("iljtfrI1!|.,;:'`".includes(ch)) return 0.30;
    if ("mwMW@%$".includes(ch)) return 0.80;
    if ("ABCDEFGHKNOPQRSTUVXYZ".includes(ch)) return 0.65;
    return 0.54;
  };
  const estimateTextWidth = (str, fsize) => {
    let s = 0;
    for (let i = 0; i < str.length; i++) s += charAdvance(str[i]);
    return s * fsize * 1.02;
  };
  const estimateWrappedLines = (str, availW, fsize) => {
    if (!str) return 1;
    const words = str.split(" ");
    let lines = 1;
    let curW = 0;
    const spaceW = fsize * 0.29;
    for (let i = 0; i < words.length; i++) {
      const ww = estimateTextWidth(words[i], fsize);
      if (curW > 0 && curW + spaceW + ww > availW) {
        lines++;
        curW = ww;
      } else {
        curW = curW > 0 ? curW + spaceW + ww : ww;
      }
    }
    return Math.max(1, Math.min(3, lines));
  };

  // Whole characters, so an emoji is typed and deleted in one key press (build_audio.py counts the same way)
  const chars = (s) => Array.from(String(s || ""));

  // --- Deterministic Schedule Builder (matches build_audio.py line for line!) ---
  const entries = Array.isArray(C.story) && C.story.length > 0 ? C.story : [{ text: "" }];
  const rawWeights = entries.map((e, idx) => {
    if (typeof e.duration === "number" && e.duration > 0) return e.duration;
    const base = typeof e.weight === "number" ? e.weight : 1;
    let nChars = chars(e.text).length;
    let typoChars = (e.typos || []).reduce(
      (s, tp) => s + chars(tp.type).length * 1.1 + (tp.back || 0) * 0.55 + (tp.pause || 0.3) * 14,
      0
    );
    if (e.replace && typeof e.replace === "object") {
      nChars = chars(e.replace.prefix).length + chars(e.replace.right).length;
      typoChars += chars(e.replace.wrong).length * 1.65 + (e.replace.pause || 0.65) * 14;
    }
    const hasRes = Boolean(e.result);
    const durGuess = 0.5 + (nChars + typoChars) * (e.slow ? 0.095 : 0.056) + (hasRes ? 1.55 : 0.72) + (idx === 0 ? 0.45 : 0);
    return Math.max(2.1, durGuess * (0.65 + 0.35 * base));
  });
  const totalWeight = rawWeights.reduce((a, b) => a + b, 0) || 1;
  const storyTotalDur = C.showEndingInside ? Math.max(2.0, C.duration - Math.min(2.0, C.endingDuration || 1.8)) : C.duration;
  const fixedStarts = [];
  let cursorTime = 0;
  for (let i = 0; i < entries.length; i++) {
    const dur = (rawWeights[i] / totalWeight) * storyTotalDur;
    fixedStarts.push({ start: cursorTime, end: cursorTime + dur, dur });
    cursorTime += dur;
  }

  // Typing script: either character-by-character OR spoken phrase chunks in voiceMode!
  const buildTypingScript = (entry) => {
    const ops = []; // { kind: "type"|"back"|"pause", str, dt }
    const isVoice = Boolean(C.voiceMode) && !entry.forceCharTyping;
    const typos = Array.isArray(entry.typos) ? entry.typos : [];
    const baseSpeed = entry.slow ? 9.5 : entry.typeSpeed || 14.5;
    const delSpeed = entry.slow ? 13 : 24;

    const addText = (s, spd) => {
      if (isVoice) {
        const words = String(s || "").split(" ").filter((w) => w.length > 0);
        let i = 0;
        while (i < words.length) {
          const take = (i === 0 || i + 2 > words.length) ? 1 : (words[i].length <= 4 ? 2 : 1);
          const group = (i === 0 ? "" : " ") + words.slice(i, i + take).join(" ");
          ops.push({ kind: "type", str: group, dt: (0.18 + take * 0.14) });
          i += take;
        }
      } else {
        const list = chars(s);
        for (let i = 0; i < list.length; i++) {
          const ch = list[i];
          const jit = ((i * 37 + ch.codePointAt(0) * 13) % 100) / 100;
          const mult = ch === " " ? 1.28 : 0.78 + jit * 0.48;
          ops.push({ kind: "type", str: ch, dt: mult / spd });
        }
      }
    };
    const addBack = (count, spd) => {
      for (let i = 0; i < count; i++) {
        ops.push({ kind: "back", str: "", dt: (i === 0 ? 1.35 : 0.88) / spd });
      }
    };

    // Optional inline tail-replace: keeps `prefix`, types `wrong`, pauses, deletes ONLY `wrong`, types `right`!
    if (entry.replace && typeof entry.replace === "object") {
      const r = entry.replace;
      const wrong = String(r.wrong || "");
      addText(String(r.prefix || ""), baseSpeed);
      addText(wrong, baseSpeed);
      ops.push({ kind: "pause", str: "", dt: r.pause || 0.65 });
      if (wrong.length > 0) addBack(chars(wrong).length, delSpeed * (entry.slow ? 0.78 : 1.0));
      if (r.pauseAfter) ops.push({ kind: "pause", str: "", dt: r.pauseAfter });
      addText(String(r.right || ""), baseSpeed * 0.88);
      const total = ops.reduce((s, o) => s + o.dt, 0) || 0.5;
      return { ops, total };
    }

    for (const tp of typos) {
      if (tp.appendAfterText) continue;
      addText(String(tp.type || ""), baseSpeed * 1.05);
      ops.push({ kind: "pause", str: "", dt: tp.pause || 0.36 });
      if (tp.back > 0) addBack(tp.back, delSpeed);
      if (tp.pauseAfter) ops.push({ kind: "pause", str: "", dt: tp.pauseAfter });
    }
    const txt = chars(entry.text);
    if (entry.hesitate && txt.length > 3) {
      const splitIdx = clamp(Math.round(txt.length * entry.hesitate.at), 1, txt.length - 1);
      addText(txt.slice(0, splitIdx).join(""), baseSpeed);
      ops.push({ kind: "pause", str: "", dt: entry.hesitate.pause || 0.48 });
      addText(txt.slice(splitIdx).join(""), baseSpeed * 0.86);
    } else {
      addText(txt.join(""), baseSpeed);
    }
    for (const tp of typos) {
      if (!tp.appendAfterText) continue;
      addText(String(tp.type || ""), baseSpeed);
      ops.push({ kind: "pause", str: "", dt: tp.pause || 0.42 });
      if (tp.back > 0) addBack(tp.back, delSpeed * 0.82);
      if (tp.pauseAfter) ops.push({ kind: "pause", str: "", dt: tp.pauseAfter });
    }
    const total = ops.reduce((s, o) => s + o.dt, 0) || 0.5;
    return { ops, total };
  };

  // --- Evaluate state at sample time tSample ---
  const evalScene = (tSample) => {
    const t = clamp(tSample, 0, C.duration);
    if (C.showEndingInside && t >= storyTotalDur) {
      return { phase: "ending", uEnd: clamp((t - storyTotalDur) / Math.max(0.4, C.duration - storyTotalDur), 0, 1), t };
    }
    let idx = 0;
    for (let i = 0; i < fixedStarts.length; i++) {
      if (t >= fixedStarts[i].start && t < fixedStarts[i].end) {
        idx = i;
        break;
      }
      if (i === fixedStarts.length - 1) idx = i;
    }
    const entry = entries[idx];
    const span = fixedStarts[idx];
    const localT = t - span.start;
    const dur = span.dur;
    const hasResult = Boolean(entry.result);
    const isOpening = idx === 0;
    const isLast = idx === entries.length - 1;
    const camMode = entry.camera || (isOpening ? "macro" : "close");
    const pal = getLightPalette(entry.light);

    const leadIdle = entry.leadIdle !== undefined ? entry.leadIdle : (isOpening ? Math.min(0.68, dur * 0.16) : Math.min(0.24, dur * 0.08));
    const script = buildTypingScript(entry);
    const reserveAfter = hasResult
      ? Math.min(dur * 0.50, Math.max(1.25, entry.holdResult || (entry.result.kind === "map" ? 1.85 : isComposer ? 2.15 : 1.55)))
      : Math.min(dur * 0.52, Math.max(0.62, entry.holdField || (isLast ? 1.9 : 0.72)));
    const clickWindow = hasResult ? Math.min(0.50, dur * 0.14) : 0;
    const availType = Math.max(0.42, dur - leadIdle - clickWindow - reserveAfter);
    const typeScale = availType / script.total;
    const typeStart = leadIdle;
    const typeEnd = typeStart + availType;
    const submitAt = hasResult ? typeEnd + clickWindow * 0.52 : dur + 1;
    const punchAt = hasResult ? submitAt + (isComposer ? 0.14 : 0.22) : dur + 1;

    let typed = "";
    let typingActive = false;
    let lastKeyAt = -10;
    let voiceActive = false;
    if (localT >= typeStart) {
      let acc = typeStart;
      for (const op of script.ops) {
        const opDur = op.dt * typeScale;
        if (localT < acc) break;
        if (op.kind === "type") {
          typed += op.str;
          lastKeyAt = acc;
          if (localT < acc + opDur) {
            typingActive = true;
            if (C.voiceMode) voiceActive = true;
          }
        } else if (op.kind === "back") {
          typed = chars(typed).slice(0, -1).join("");
          lastKeyAt = acc;
          if (localT < acc + opDur) typingActive = true;
        }
        acc += opDur;
      }
    }
    if (C.voiceMode && localT >= typeStart && localT <= typeEnd + 0.12) voiceActive = true;

    const showResultsView = hasResult && localT >= submitAt;
    const isPunchedIn = hasResult && localT >= punchAt;
    const isCardResult = hasResult && (isComposer || entry.result.kind === "card");
    const showSugg = C.showSuggestions && !showResultsView && Array.isArray(entry.suggestions) && entry.suggestions.length > 0 && typed.trim().length >= (entry.slow ? 3 : 2);
    const suggAlpha = showSugg ? easeOutCubic((localT - (typeStart + 0.16)) / 0.24) : 0;

    // --- Camera: close on the words, tracks caret on macro emotional entries, wide only when requested! ---
    const caretEstW = estimateTextWidth(typed, inputFontSize);
    const innerTextAvailW = fieldW - fieldPadX * 2 - (isComposer ? Math.round(fieldMinH * 1.15) : Math.round(fieldMinH * 0.65));
    const caretFrac = clamp(caretEstW / Math.max(1, innerTextAvailW), 0, 1);

    let camScale = 1.0;
    let camX = 0;
    let camY = 0;
    let focusDim = 0;
    let inFastMove = false;

    if (!isPortrait) {
      if (isOpening) {
        // Opening: extreme close macro tracking blinking caret (text up to ~9% H!), pulls back to close 1.08x
        const macroScale = entry.cameraOpen || 1.72;
        const pullStart = leadIdle * 0.55;
        const pullDur = Math.min(1.15, dur * 0.30);
        const uPull = clamp((localT - pullStart) / pullDur, 0, 1);
        const ePull = easeOutExpo(uPull);
        camScale = lerp(macroScale, 1.06, ePull);
        const followX = lerp(fieldW * 0.22, 0, ePull);
        camX = followX + Math.sin(t * 0.6) * unit * 0.002;
        camY = lerp(height * 0.02, 0, ePull) + Math.cos(t * 0.45) * unit * 0.0018;
        if (uPull > 0.02 && uPull < 0.70) inFastMove = true;
      } else if (camMode === "macro") {
        // Emotional macro beats (e9, e11): live VERY close (~7-8% H text, field kisses/cuts frame edge) while keeping first word readable!
        const targetS = entry.cameraScale || 1.44;
        const enterU = easeOutCubic(localT / 0.45);
        const pullAtEnd = isLast ? 0 : easeInOutCubic((localT - (dur - 0.55)) / 0.55);
        camScale = lerp(1.14, targetS, enterU) * lerp(1, 0.94, pullAtEnd) + Math.sin(localT * 0.42) * 0.010;
        camX = clamp((0.18 - caretFrac * 0.30) * fieldW * 0.30, -fieldW * 0.06, fieldW * 0.06);
        camY = height * 0.02 + Math.cos(t * 0.35) * unit * 0.002;
        focusDim = 0.28;
      } else if (camMode === "wide") {
        // Rare intentional wide frames (3-4 in the whole film)
        camScale = isLast && entry.highlightSuggestion >= 0
          ? lerp(0.96, 1.12, easeInOutCubic((localT - typeEnd * 0.85) / Math.max(0.5, dur - typeEnd * 0.85)))
          : 0.96 + Math.sin(localT * 0.5 + idx) * 0.008;
        camX = Math.sin(t * 0.4 + idx) * unit * 0.003;
        camY = (isLast && entry.highlightSuggestion >= 0)
          ? lerp(0, -height * 0.04, easeInOutCubic((localT - typeEnd * 0.85) / Math.max(0.5, dur - typeEnd * 0.85)))
          : Math.cos(t * 0.32 + idx) * unit * 0.002;
        if (isLast && entry.highlightSuggestion >= 0) focusDim = 0.36 * easeOutCubic((localT - typeEnd * 0.85) / 0.6);
      } else {
        // Default "close": intimate framing filling frame with crisp big type!
        camScale = 1.09 + Math.sin(localT * 0.55 + idx) * 0.008;
        camX = (0.20 - caretFrac * 0.32) * fieldW * 0.035 + Math.sin(t * 0.42 + idx) * unit * 0.0025;
        camY = Math.cos(t * 0.36 + idx) * unit * 0.002;
      }

      if (showResultsView && !isPunchedIn) {
        const uOver = easeOutCubic((localT - submitAt) / Math.max(0.08, punchAt - submitAt));
        camScale = lerp(1.0, 1.04, uOver);
        camX = 0;
        camY = 0;
      } else if (isPunchedIn) {
        const dtP = localT - punchAt;
        const punchTarget = entry.zoomIn || (entry.result.kind === "map" ? 1.24 : isCardResult ? 1.18 : 1.22);
        const snap = easeOutExpo(dtP / 0.14);
        const creep = easeOutCubic(dtP / Math.max(0.4, dur - punchAt)) * 0.035;
        camScale = lerp(1.03, punchTarget, snap) + creep;
        camX = Math.sin(dtP * 0.65) * unit * 0.003;
        camY = entry.result.kind === "map" ? 0 : height * 0.015;
        focusDim = lerp(0, 0.46, easeOutCubic(dtP / 0.24));
        if (dtP < 0.11) inFastMove = true;
      }
    } else {
      // Portrait 9:16: calm, grounded, zero clipping, subtle life & gentle push-in on result!
      if (isOpening) {
        const uPull = clamp((localT - leadIdle * 0.5) / Math.min(0.9, dur * 0.28), 0, 1);
        camScale = lerp(1.10, 1.0, easeOutExpo(uPull));
        if (uPull > 0.02 && uPull < 0.68) inFastMove = true;
      } else if (isPunchedIn) {
        const dtP = localT - punchAt;
        camScale = lerp(0.98, 1.03, easeOutExpo(dtP / 0.16)) + easeOutCubic(dtP / Math.max(0.4, dur - punchAt)) * 0.016;
        focusDim = lerp(0, 0.28, easeOutCubic(dtP / 0.22));
      } else {
        camScale = 1.0 + Math.sin(localT * 0.6 + idx) * 0.005;
      }
    }

    const recentlyTyped = (localT - lastKeyAt) < 0.36;
    const caretOn = typingActive || recentlyTyped || (Math.floor((localT + 0.05) / 0.54) % 2 === 0);

    // Interaction indicator: mouse arrow on 16:9, soft concentric TOUCH RING on 9:16!
    let ptrVisible = false;
    let ptrX = width * 0.56;
    let ptrY = height * 0.54;
    let ptrHover = false;
    let ptrPressed = false;
    let ripple = 0;
    const fieldCenterY = isPortrait ? Math.round(height * 0.42) : Math.round(height * 0.45);

    if (hasResult && !isPunchedIn) {
      const cuStart = Math.max(typeEnd - 0.18, typeStart);
      const cuEnd = submitAt;
      if (localT >= cuStart) {
        ptrVisible = true;
        const u = easeInOutCubic((localT - cuStart) / Math.max(0.18, cuEnd - cuStart));
        const tx = isComposer ? fieldCenterX + fieldW * 0.40 : fieldCenterX + fieldW * 0.08;
        const ty = isComposer ? fieldCenterY : fieldCenterY + fieldMinH * 1.15;
        ptrX = isPortrait ? tx : lerp(fieldCenterX + fieldW * 0.26, tx, u);
        ptrY = isPortrait ? ty : lerp(height * 0.64, ty, u) - Math.sin(u * Math.PI) * unit * 0.02;
        if (localT >= cuEnd - 0.12) ptrHover = true;
        if (localT >= cuEnd - 0.04 && localT < cuEnd + 0.06) ptrPressed = true;
        if (localT >= cuEnd - 0.02 && localT < cuEnd + 0.32) ripple = clamp((localT - (cuEnd - 0.02)) / 0.32, 0, 1);
      }
    } else if (hasResult && isPunchedIn && (localT - punchAt) < 0.65 && !isPortrait) {
      ptrVisible = true;
      const u = easeOutCubic((localT - punchAt) / 0.65);
      ptrX = lerp(width / 2 + unit * 0.06, width / 2 + unit * 0.24, u);
      ptrY = lerp(height * 0.52, height * 0.62, u);
      ptrHover = true;
    } else if (typeof entry.hoverSuggestion === "number" && showSugg && localT >= typeEnd - 0.08) {
      ptrVisible = true;
      const u = easeInOutCubic((localT - (typeEnd - 0.08)) / Math.max(0.24, (dur - typeEnd) * 0.55));
      ptrX = isPortrait ? width / 2 : lerp(width / 2 + fieldW * 0.24, width / 2 - fieldW * 0.08, u);
      ptrY = fieldCenterY + fieldMinH * (0.95 + entry.hoverSuggestion * 0.66);
      ptrHover = u > 0.72;
    }

    const highlightGlow = (typeof entry.highlightSuggestion === "number" && entry.highlightSuggestion >= 0 && localT >= typeEnd * 0.86)
      ? easeOutCubic((localT - typeEnd * 0.86) / 0.45)
      : 0;

    return {
      phase: "entry",
      idx, entry, pal, localT, dur, t,
      typed, caretOn, voiceActive, showSugg, suggAlpha,
      showResultsView, isPunchedIn, isCardResult,
      camScale, camX, camY, focusDim, inFastMove,
      ptrVisible, ptrX, ptrY, ptrHover, ptrPressed, ripple,
      highlightGlow, submitAt, punchAt, typeStart, typeEnd,
      isOpening, isLast, camMode, fieldCenterY,
    };
  };

  // --- Soft optical light & shadow layer that changes per entry (tells passage of time!) ---
  const renderLightLayer = (pal, tAbs, localT) => {
    const k = pal.kind;
    if (k === "rain-night") {
      // Cool twilight paper + window pane cross shadow + softly sliding blurred raindrop streaks
      const drops = Array.from({ length: 14 }, (_, i) => {
        const seedX = ((i * 73 + 19) % 100) / 100;
        const speed = 0.24 + (i % 5) * 0.065;
        const yPct = ((tAbs * speed + i * 0.17) % 1.35) - 0.2;
        const len = 8 + (i % 4) * 5;
        return { x: seedX * 100, y: yPct * 100, len, op: 0.08 + (i % 3) * 0.035 };
      });
      return (
        <div style={{ ...A, inset: 0, pointerEvents: "none", overflow: "hidden" }}>
          <div style={{ ...A, inset: 0, background: `radial-gradient(ellipse 80% 70% at 38% 18%, ${pal.washTop} 0%, transparent 72%)` }} />
          {/* Soft angled window-frame cross shadow */}
          <div style={{
            ...A, left: "12%", top: "-18%", width: "90%", height: "136%",
            transform: "rotate(-11deg)", filter: "blur(34px)", opacity: 0.14,
          }}>
            <div style={{ ...A, left: "44%", top: 0, bottom: 0, width: "3.2%", background: isDark ? "#7EA0CC" : "#364458" }} />
            <div style={{ ...A, top: "48%", left: 0, right: 0, height: "3.6%", background: isDark ? "#7EA0CC" : "#364458" }} />
          </div>
          {/* Sliding raindrop streaks on glass casting pale shadows (translucent silver on dark!) */}
          {drops.map((d, i) => (
            <div key={i} style={{
              ...A,
              left: `${d.x.toFixed(1)}%`,
              top: `${d.y.toFixed(1)}%`,
              width: 3,
              height: `${d.len}%`,
              borderRadius: 4,
              background: isDark
                ? "linear-gradient(180deg, transparent, rgba(185,212,240,0.75), transparent)"
                : "linear-gradient(180deg, transparent, rgba(58,78,104,0.65), transparent)",
              transform: "rotate(7deg)",
              filter: "blur(2.5px)",
              opacity: isDark ? d.op * 1.4 : d.op,
            }} />
          ))}
        </div>
      );
    }
    if (k === "cold-2am") {
      // Midnight cool glow radiating straight from the field center into dark quiet margins
      return (
        <div style={{ ...A, inset: 0, pointerEvents: "none", overflow: "hidden" }}>
          <div style={{
            ...A, inset: 0,
            background: `radial-gradient(ellipse 64% 52% at 50% 46%, ${isDark ? rgba(accent, 0.20) : "rgba(255,255,255,0.68)"} 0%, ${isDark ? "transparent" : rgba(accent, 0.10)} 56%, ${pal.washEdge} 100%)`,
          }} />
          <div style={{
            ...A, left: "-10%", top: "-15%", width: "42%", height: "130%",
            background: "linear-gradient(90deg, rgba(22,34,56,0.16), transparent)",
            transform: "rotate(8deg)", filter: "blur(42px)",
          }} />
        </div>
      );
    }
    if (k === "morning-sun") {
      // Golden morning sun shaft + softly swaying blurred botanical leaf shadows!
      const sway = Math.sin(tAbs * 0.65) * 1.8;
      return (
        <div style={{ ...A, inset: 0, pointerEvents: "none", overflow: "hidden" }}>
          <div style={{
            ...A, inset: 0,
            background: `radial-gradient(ellipse 78% 72% at 18% 12%, ${pal.washTop} 0%, transparent 72%)`,
          }} />
          <svg width={width} height={height} viewBox="0 0 1600 900" preserveAspectRatio="xMidYMid slice" style={{
            ...A, inset: 0, filter: "blur(26px)", opacity: 0.16,
            transform: `translate3d(${sway * 8}px, ${sway * 3}px, 0) rotate(${sway * 0.4}deg)`,
          }}>
            <ellipse cx="180" cy="140" rx="230" ry="70" transform="rotate(-24 180 140)" style={{ fill: "#8A7248" }} />
            <ellipse cx="320" cy="250" rx="200" ry="58" transform="rotate(14 320 250)" style={{ fill: "#8A7248" }} />
            <ellipse cx="130" cy="390" rx="260" ry="78" transform="rotate(-10 130 390)" style={{ fill: "#8A7248" }} />
            <ellipse cx="1440" cy="180" rx="260" ry="72" transform="rotate(26 1440 180)" style={{ fill: "#9B8052" }} />
            <ellipse cx="1320" cy="700" rx="280" ry="82" transform="rotate(-20 1320 700)" style={{ fill: "#8A7248" }} />
          </svg>
        </div>
      );
    }
    if (k === "warm-lamp") {
      // Cozy evening tungsten pool radiating from upper-right across paper
      const breathe = 1 + Math.sin(tAbs * 0.5) * 0.03;
      return (
        <div style={{ ...A, inset: 0, pointerEvents: "none", overflow: "hidden" }}>
          <div style={{
            ...A, inset: 0,
            background: `radial-gradient(ellipse ${(74 * breathe).toFixed(1)}% 66% at 72% 24%, ${pal.washTop} 0%, transparent 66%), radial-gradient(ellipse 90% 90% at 15% 88%, rgba(88,62,38,0.16) 0%, transparent 72%)`,
          }} />
        </div>
      );
    }
    if (k === "afternoon") {
      // Crisp bright daylight with slanted window cross-shadow
      return (
        <div style={{ ...A, inset: 0, pointerEvents: "none", overflow: "hidden" }}>
          <div style={{
            ...A, inset: 0,
            background: `radial-gradient(ellipse 80% 70% at 24% 20%, ${pal.washTop} 0%, transparent 70%)`,
          }} />
          <div style={{
            ...A, left: `${(14 + localT * 0.6).toFixed(1)}%`, top: "-20%", width: "80%", height: "140%",
            transform: "rotate(-16deg)", filter: "blur(32px)", opacity: 0.11,
          }}>
            <div style={{ ...A, left: "50%", top: 0, bottom: 0, width: "4%", background: "#5B6458" }} />
            <div style={{ ...A, top: "46%", left: 0, right: 0, height: "4%", background: "#5B6458" }} />
          </div>
        </div>
      );
    }
    // "winter-grey": hushed overcast cloud drift draining warmth (low-alpha cool mist on dark, NEVER white hotspot!)
    const drift = ((tAbs * 0.9) % 100);
    return (
      <div style={{ ...A, inset: 0, pointerEvents: "none", overflow: "hidden" }}>
        <div style={{
          ...A, inset: 0,
          background: `radial-gradient(ellipse 85% 75% at ${(40 + Math.sin(drift * 0.06) * 14).toFixed(1)}% 30%, ${isDark ? "rgba(130,148,172,0.12)" : "rgba(255,255,255,0.34)"} 0%, transparent 66%), radial-gradient(ellipse 100% 90% at 50% 50%, transparent 35%, ${pal.washEdge} 100%)`,
        }} />
      </div>
    );
  };

  // --- Render mark (optional asset image preserving aspect OR SVG path with custom viewBox) ---
  const renderMark = (sizePx) => {
    if (C.markAsset && assets && assets[C.markAsset] && assets[C.markAsset].url) {
      return (
        <img src={assets[C.markAsset].url} style={{
          height: sizePx, width: "auto", maxWidth: Math.round(sizePx * 2.4),
          objectFit: "contain", borderRadius: C.markRadius || 0, flexShrink: 0,
        }} />
      );
    }
    return (
      <svg width={sizePx} height={sizePx} viewBox={C.markViewBox || "0 0 32 32"} style={{ flexShrink: 0 }}>
        {C.markPaths.map((p, i) => (
          <path key={i} d={p.d} style={{
            fill: p.fill ? accent : "none",
            stroke: p.fill ? "none" : accent,
            strokeWidth: p.strokeWidth || 0,
            strokeLinecap: "round",
          }} />
        ))}
      </svg>
    );
  };

  // --- Live waveform bars for voice composer mode ---
  const renderWaveform = (active, tAbs, barColor, hPx) => {
    const bars = [0.45, 0.92, 0.65, 1.0, 0.55];
    return (
      <div style={{ display: "flex", alignItems: "center", gap: Math.max(2, Math.round(hPx * 0.14)), height: hPx }}>
        {bars.map((amp, i) => {
          const wave = active ? (0.35 + 0.65 * Math.abs(Math.sin(tAbs * (7.5 + i * 1.4) + i * 0.9))) * amp : 0.26;
          return (
            <div key={i} style={{
              width: Math.max(2.5, Math.round(hPx * 0.14)),
              height: Math.max(4, Math.round(hPx * wave)),
              borderRadius: 99,
              background: barColor,
            }} />
          );
        })}
      </div>
    );
  };

  // --- Main frame content renderer ---
  const renderSceneContent = (tSample) => {
    const s = evalScene(tSample);

    if (s.phase === "ending") {
      const endPal = getLightPalette(isDark ? "cold-2am" : "rain-night");
      const fadeIn = easeOutCubic(s.uEnd / 0.35);
      return (
        <div style={{
          ...A, inset: 0, background: endPal.bg,
          display: "flex", flexDirection: "column", alignItems: "center", justifyContent: "center",
          opacity: fadeIn,
        }}>
          {renderLightLayer(endPal, tSample, s.uEnd)}
          <div style={{ position: "relative", display: "flex", alignItems: "center", gap: Math.round(unit * 0.022) }}>
            {renderMark(Math.round(effectiveBrandSize * 0.78))}
            <div style={{
              fontFamily: `${C.fontDisplay}, Georgia, serif`,
              fontSize: effectiveBrandSize, fontWeight: 600,
              letterSpacing: "-0.025em", color: endPal.ink, lineHeight: 1,
            }}>{C.name}</div>
          </div>
          {C.ending ? (
            <div style={{
              position: "relative", marginTop: Math.round(unit * 0.024),
              fontFamily: `${C.fontSans}, Inter, sans-serif`,
              fontSize: Math.round(unit * (isPortrait ? 0.036 : 0.024)),
              color: endPal.inkMuted,
              maxWidth: Math.round(width * 0.78), textAlign: "center", lineHeight: 1.3, textWrap: "balance",
            }}>{C.ending}</div>
          ) : null}
        </div>
      );
    }

    const { entry, pal } = s;
    const res = entry.result;
    const fieldLeft = fieldLeftPos;

    // Estimate wrapped lines so 9:16 grows smoothly for 2-3 lines and stays centered at ~42% H!
    const innerTextAvailW = fieldW - fieldPadX * 2 - (isComposer ? Math.round(fieldMinH * 1.15) : Math.round(fieldMinH * 0.65));
    const lineCount = isPortrait ? estimateWrappedLines(s.typed, innerTextAvailW, inputFontSize) : 1;
    const fieldH = Math.max(fieldMinH, lineCount * inputLineH + fieldPadY * 2);
    const fieldTop = Math.round(s.fieldCenterY - fieldH * 0.5);
    const brandTop = isPortrait ? fieldTop - Math.round(width * 0.25) : fieldTop - Math.round(height * 0.145);
    const dateTop = fieldTop - Math.round(isPortrait ? width * 0.072 : height * 0.048);

    // --- RESULT VIEW: straight on the lit page (NO generic white box!), animated highlighter, blurred ghost lines ---
    const renderResultView = () => {
      if (!s.showResultsView || !res) return null;
      const dtRes = s.localT - s.submitAt;
      const enterU = easeOutCubic(dtRes / 0.26);
      const drawHL = easeOutExpo((dtRes - 0.18) / 0.48); // Animated highlighter draws itself on the beat!

      // Optional REAL app screenshot asset: plain card in its true aspect ratio (no added border/notch/chrome!)
      if (res.screenAsset && assets && assets[res.screenAsset] && assets[res.screenAsset].url) {
        const scW = isPortrait ? fieldW : Math.round(Math.min(width * 0.44, height * 0.56));
        return (
          <div style={{
            ...A, left: fieldLeft, top: Math.round(height * 0.44), width: fieldW,
            transform: `translateY(${(-50 + (1 - enterU) * 4).toFixed(2)}%)`,
            display: "flex", flexDirection: "column", alignItems: "center", opacity: enterU,
          }}>
            {(entry.text || (entry.replace && (entry.replace.prefix || entry.replace.right))) ? (
              <div style={{
                marginBottom: Math.round(unit * 0.022),
                padding: `${Math.round(unit * 0.010)}px ${Math.round(unit * 0.022)}px`,
                borderRadius: 999,
                background: pal.surfaceSoft, border: `1px solid ${pal.border}`,
                fontFamily: `${C.fontSans}, Inter, sans-serif`,
                fontSize: resSourceSize * 1.06, color: pal.inkSoft,
                maxWidth: fieldW, whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis",
              }}>{entry.text || `${entry.replace.prefix || ""}${entry.replace.right || ""}`}</div>
            ) : null}
            <img src={assets[res.screenAsset].url} style={{
              width: scW, height: "auto", maxHeight: Math.round(height * (isPortrait ? 0.56 : 0.72)),
              objectFit: "contain",
              boxShadow: `0 22px 60px rgba(0,0,0,${isDark ? "0.48" : "0.14"})`,
            }} />
          </div>
        );
      }

      // Composer Result Card: supports cardStyle "dark" | "white", huge amount, chips with own amounts & optional highlight!
      if (s.isCardResult) {
        const cardIsWhite = C.cardStyle === "white" || (C.cardStyle === "" && !isDark);
        const cBg = cardIsWhite ? "#FFFFFF" : "linear-gradient(160deg, #171A24 0%, #11131B 100%)";
        const cInk = cardIsWhite ? "#14161A" : pal.ink;
        const cInkSoft = cardIsWhite ? "#4D535E" : pal.inkSoft;
        const cInkMuted = cardIsWhite ? "#747B87" : pal.inkMuted;
        const cRowBg = cardIsWhite ? "#F4F5F7" : "#1E222E";
        const cBorder = cardIsWhite ? "#E4E6EB" : pal.border;
        const cardW = isPortrait ? fieldW : Math.round(Math.min(width * 0.56, 1020));
        const cardLeft = isPortrait ? fieldLeft : Math.round((width - cardW) / 2);
        const chips = Array.isArray(res.chips) ? res.chips.slice(0, 3) : [];
        const showLine = Boolean(res.showLine || C.resultShowLine) && Boolean(res.line);
        const compactChips = isPortrait && chips.length >= 2 && chips.every((ch) => (typeof ch === "string" ? ch.length : String(ch.name || "").length + String(ch.amount || "").length) <= 10);

        return (
          <div style={{
            ...A, left: cardLeft, top: Math.round(height * (isPortrait ? 0.43 : 0.48)), width: cardW,
            opacity: enterU,
            transform: `translateY(${(-50 + (1 - enterU) * 4).toFixed(2)}%)`,
          }}>
            {/* Quiet echoed prompt pill */}
            {(entry.text || (entry.replace && (entry.replace.prefix || entry.replace.right))) ? (
            <div style={{
              marginBottom: Math.round(unit * 0.024),
              display: "flex", justifyContent: isPortrait ? "center" : "flex-start",
              opacity: 0.72,
            }}>
              <div style={{
                padding: `${Math.round(unit * 0.011)}px ${Math.round(unit * 0.024)}px`,
                borderRadius: 999,
                background: pal.surfaceSoft,
                border: `1px solid ${pal.border}`,
                fontFamily: `${C.fontSans}, Inter, sans-serif`,
                fontSize: resSourceSize * 1.12,
                color: pal.inkSoft,
                maxWidth: cardW,
                whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis",
              }}>{entry.text || `${entry.replace.prefix || ""}${entry.replace.right || ""}`}</div>
            </div>
            ) : null}

            {/* Sleek dark/white elevated card */}
            <div style={{
              boxSizing: "border-box",
              background: cBg,
              borderRadius: Math.round(unit * (isPortrait ? 0.036 : 0.028)),
              border: `1px solid ${cardIsWhite ? cBorder : rgba(accent, 0.42)}`,
              padding: `${Math.round(unit * (isPortrait ? 0.048 : 0.044))}px ${Math.round(unit * (isPortrait ? 0.046 : 0.046))}px`,
              boxShadow: isDark
                ? `0 24px 72px rgba(0,0,0,0.58), 0 0 42px ${rgba(accent, cardIsWhite ? 0.10 : 0.16)}`
                : `0 22px 62px ${rgba(accent, 0.12)}, 0 2px 6px rgba(0,0,0,0.04)`,
            }}>
              {/* Tiny source eyebrow */}
              <div style={{
                display: "flex", alignItems: "center", gap: Math.round(unit * 0.012),
                fontFamily: `${C.fontMono}, monospace`,
                fontSize: resSourceSize,
                letterSpacing: "0.10em", textTransform: "uppercase",
                color: cardIsWhite ? accent : (isDark ? accentBright : accent),
                marginBottom: Math.round(unit * 0.016),
              }}>
                <span style={{
                  width: Math.round(unit * 0.010), height: Math.round(unit * 0.010),
                  borderRadius: "50%", background: accent, display: "inline-block",
                  boxShadow: (isDark && !cardIsWhite) ? `0 0 12px ${accent}` : "none",
                }} />
                {res.source || C.composerHeader}
              </div>

              {/* AMOUNT IS THE LARGEST THING ON THE CARD */}
              {res.value ? (
                <div style={{
                  fontFamily: `${C.fontDisplay}, Georgia, serif`,
                  fontSize: resAmountSize,
                  fontWeight: 600,
                  lineHeight: 1.02,
                  letterSpacing: "-0.03em",
                  color: cInk,
                  marginBottom: Math.round(unit * 0.014),
                }}>
                  <span style={{
                    backgroundImage: `linear-gradient(180deg, transparent 74%, ${rgba(accent, cardIsWhite ? 0.24 : (isDark ? 0.45 : 0.24))} 74%)`,
                    backgroundRepeat: "no-repeat",
                    backgroundSize: `${(drawHL * 100).toFixed(1)}% 100%`,
                  }}>{res.value}</span>
                </div>
              ) : null}

              {/* Title */}
              <div style={{
                fontFamily: `${C.fontSans}, Inter, sans-serif`,
                fontSize: resTitleSize,
                fontWeight: 500,
                color: cInkSoft,
                letterSpacing: "-0.01em",
              }}>{res.title}</div>

              {showLine ? (
                <div style={{
                  marginTop: Math.round(unit * 0.014),
                  fontFamily: `${C.fontSans}, Inter, sans-serif`,
                  fontSize: resSourceSize * 1.15,
                  color: cInkMuted,
                }}>{res.line}</div>
              ) : null}

              {/* Name chips — EACH WITH ITS OWN AMOUNT! */}
              {chips.length > 0 ? (
                <div style={{
                  marginTop: Math.round(unit * 0.030),
                  display: "flex",
                  flexDirection: (isPortrait && !compactChips) ? "column" : "row",
                  flexWrap: "wrap",
                  gap: Math.round(unit * (isPortrait ? 0.014 : 0.016)),
                }}>
                  {chips.map((ch, ci) => {
                    const chipName = typeof ch === "string" ? ch : String(ch.name || "");
                    const chipAmt = typeof ch === "string" ? "" : String(ch.amount || "");
                    const isHi = typeof ch === "object" && Boolean(ch.highlight);
                    const chipIn = easeOutCubic((dtRes - 0.14 - ci * 0.08) / 0.28);
                    return (
                      <div key={ci} style={{
                        display: "flex", alignItems: "center", justifyContent: "space-between",
                        gap: Math.round(unit * 0.018),
                        padding: `${Math.round(unit * (isPortrait ? 0.016 : 0.012))}px ${Math.round(unit * (isPortrait ? 0.024 : 0.020))}px ${Math.round(unit * (isPortrait ? 0.016 : 0.012))}px ${Math.round(unit * (isPortrait ? 0.016 : 0.012))}px`,
                        borderRadius: 999,
                        background: isHi ? rgba(accent, cardIsWhite ? 0.14 : 0.26) : cRowBg,
                        border: `1px solid ${isHi ? accent : cBorder}`,
                        opacity: chipIn,
                        transform: `translateY(${(1 - chipIn) * 8}px)`,
                      }}>
                        <div style={{ display: "flex", alignItems: "center", gap: Math.round(unit * 0.012) }}>
                          <span style={{
                            width: Math.round(unit * (isPortrait ? 0.042 : 0.034)),
                            height: Math.round(unit * (isPortrait ? 0.042 : 0.034)),
                            borderRadius: "50%",
                            background: accentSoft,
                            color: cardIsWhite ? accentDeep : (isDark ? accentBright : accentDeep),
                            display: "inline-flex", alignItems: "center", justifyContent: "center",
                            fontFamily: `${C.fontSans}, Inter, sans-serif`,
                            fontSize: resSourceSize * 0.94, fontWeight: 600,
                          }}>{chipName.slice(0, 1).toUpperCase()}</span>
                          <span style={{
                            fontFamily: `${C.fontSans}, Inter, sans-serif`,
                            fontSize: resSourceSize * (isPortrait ? 1.24 : 1.18),
                            fontWeight: isHi ? 600 : 500, color: cInk,
                          }}>{chipName}</span>
                        </div>
                        {chipAmt ? (
                          <span style={{
                            fontFamily: `${C.fontMono}, monospace`,
                            fontSize: resSourceSize * (isPortrait ? 1.20 : 1.12),
                            fontWeight: 600,
                            color: cardIsWhite ? accent : (isDark ? accentBright : accent),
                          }}>{chipAmt}</span>
                        ) : null}
                      </div>
                    );
                  })}
                </div>
              ) : null}

              {res.confirmLabel ? (
                <div style={{
                  marginTop: Math.round(unit * 0.030),
                  width: "100%",
                  height: Math.round(unit * (isPortrait ? 0.072 : 0.056)),
                  borderRadius: 999,
                  background: cardIsWhite ? "#14161A" : accent,
                  color: "#FFFFFF",
                  display: "flex", alignItems: "center", justifyContent: "center",
                  fontFamily: `${C.fontSans}, Inter, sans-serif`,
                  fontSize: resSourceSize * (isPortrait ? 1.26 : 1.15),
                  fontWeight: 600,
                }}>{res.confirmLabel}</div>
              ) : null}
            </div>
          </div>
        );
      }

      // Architectural SVG Neighborhood Map (fuller, lit, pin offset beside floating label!)
      if (res.kind === "map") {
        const mapW = isPortrait ? Math.round(width * 0.90) : Math.round(Math.min(width * 0.66, 1240));
        const mapH = isPortrait ? Math.round(width * 0.72) : Math.round(height * 0.56);
        const mapGround = isDark ? "#171B22" : "#ECEAE2";
        const mapBlock = isDark ? "#20252F" : "#E1DDD2";
        const mapPark = isDark ? mixHex(accent, "#182820", 0.16) : "#D6E3D7";
        const mapWater = isDark ? mixHex(accent, "#131D28", 0.34) : mixHex(accent, "#DCE6EE", 0.28);
        const pins = Array.isArray(res.mapPins) ? res.mapPins : [{ x: 0.52, y: 0.5, label: res.title, hero: true }];
        const heroPin = pins.find((p) => p.hero) || pins[0];
        return (
          <div style={{
            ...A, inset: 0, display: "flex", flexDirection: "column",
            alignItems: "center", justifyContent: "center", opacity: enterU,
          }}>
            <div style={{
              position: "relative", width: mapW, height: mapH,
              borderRadius: Math.round(unit * 0.026), overflow: "hidden",
              background: mapGround, border: `1px solid ${pal.border}`,
              boxShadow: `0 22px 64px rgba(0,0,0,${isDark ? "0.42" : "0.10"})`,
            }}>
              <svg width={mapW} height={mapH} viewBox="0 0 1000 500" style={{ display: "block" }}>
                <rect x="40" y="30" width="210" height="120" rx="14" style={{ fill: mapBlock }} />
                <rect x="290" y="30" width="240" height="145" rx="14" style={{ fill: mapBlock }} />
                <rect x="570" y="20" width="220" height="175" rx="18" style={{ fill: mapPark }} />
                <rect x="820" y="40" width="145" height="150" rx="14" style={{ fill: mapBlock }} />
                <rect x="60" y="200" width="190" height="150" rx="14" style={{ fill: mapBlock }} />
                <rect x="290" y="220" width="240" height="120" rx="14" style={{ fill: mapBlock }} />
                <rect x="575" y="240" width="205" height="140" rx="14" style={{ fill: mapPark }} />
                <rect x="815" y="235" width="150" height="145" rx="14" style={{ fill: mapBlock }} />
                <rect x="40" y="395" width="380" height="80" rx="14" style={{ fill: mapBlock }} />
                <rect x="470" y="410" width="490" height="70" rx="14" style={{ fill: mapBlock }} />
                <path d="M-20 440 Q210 350 420 385 T1030 290" style={{ fill: "none", stroke: mapWater, strokeWidth: 34, strokeLinecap: "round" }} />
                <line x1="0" y1="185" x2="1000" y2="185" style={{ stroke: pal.surface, strokeWidth: 16 }} />
                <line x1="270" y1="0" x2="270" y2="500" style={{ stroke: pal.surface, strokeWidth: 14 }} />
                <line x1="550" y1="0" x2="550" y2="500" style={{ stroke: pal.surface, strokeWidth: 14 }} />
                <line x1="800" y1="0" x2="800" y2="500" style={{ stroke: pal.surface, strokeWidth: 12 }} />
                {pins.map((p, pi) => (
                  <g key={pi}>
                    {p.hero ? <circle cx={p.x * 1000} cy={p.y * 500} r={34 + Math.sin(dtRes * 4) * 5} style={{ fill: rgba(accent, 0.18) }} /> : null}
                    <circle cx={p.x * 1000} cy={p.y * 500} r={p.hero ? 16 : 9} style={{ fill: p.hero ? accent : pal.inkMuted, stroke: pal.surface, strokeWidth: 4 }} />
                  </g>
                ))}
                {res.mapParkLabel ? (
                  <text x="680" y="114" style={{ fill: isDark ? "#7CA389" : "#4E7256", fontFamily: `${C.fontSans}, sans-serif`, fontSize: 22, fontWeight: 500, textAnchor: "middle" }}>{res.mapParkLabel}</text>
                ) : null}
              </svg>
              <div style={{
                ...A,
                left: isPortrait ? Math.round(mapW * 0.06) : Math.round(mapW * clamp(heroPin.x + 0.048, 0.08, 0.50)),
                top: isPortrait ? Math.round(mapH * 0.58) : Math.round(mapH * clamp(heroPin.y - 0.16, 0.12, 0.54)),
                width: isPortrait ? Math.round(mapW * 0.88) : Math.round(mapW * 0.42),
                boxSizing: "border-box",
                background: pal.surface, borderRadius: Math.round(unit * 0.018),
                border: `1px solid ${rgba(accent, 0.34)}`,
                padding: `${Math.round(unit * 0.020)}px ${Math.round(unit * 0.024)}px`,
                boxShadow: `0 12px 34px rgba(0,0,0,${isDark ? "0.42" : "0.14"})`,
              }}>
                {!isPortrait ? (
                  <div style={{
                    ...A, left: -8, top: "46%", width: 14, height: 14,
                    background: pal.surface, borderLeft: `1px solid ${rgba(accent, 0.34)}`,
                    borderBottom: `1px solid ${rgba(accent, 0.34)}`, transform: "rotate(45deg)",
                  }} />
                ) : null}
                <div style={{ fontFamily: `${C.fontMono}, monospace`, fontSize: resSourceSize * 0.86, textTransform: "uppercase", letterSpacing: "0.08em", color: accent }}>{res.source || "Map Pin"}</div>
                <div style={{ marginTop: 4, fontFamily: `${C.fontDisplay}, Georgia, serif`, fontSize: resTitleSize * 0.94, fontWeight: 600, color: pal.ink, lineHeight: 1.2 }}>{res.title}</div>
                <div style={{ marginTop: 5, fontFamily: `${C.fontSans}, Inter, sans-serif`, fontSize: resSourceSize * 1.06, color: pal.inkSoft, lineHeight: 1.35 }}>{res.line}</div>
              </div>
            </div>
          </div>
        );
      }

      // --- EDITORIAL SEARCH RESULT: NO white box! Large Fraunces straight on lit page + self-drawing highlighter + blurred ghost lines ---
      const heroW = isPortrait ? Math.round(width * 0.90) : Math.round(Math.min(width * 0.68, 1280));
      const heroLeft = Math.round((width - heroW) / 2);
      const heroTop = isPortrait ? Math.round(height * 0.35) : Math.round(height * 0.33);
      const ghosts = Array.isArray(res.ghostLines) ? res.ghostLines : [];

      return (
        <div style={{ ...A, inset: 0, opacity: enterU }}>
          {/* Blurred page-context ghost lines ABOVE & BELOW — real optical DOF! */}
          {ghosts.length > 0 ? (
            <div style={{
              ...A, left: heroLeft, top: heroTop + Math.round(resHeroSize * (isPortrait ? 4.2 : 3.2)),
              width: heroW, filter: "blur(5.5px)", opacity: 0.28, pointerEvents: "none",
            }}>
              {ghosts.map((g, gi) => (
                <div key={gi} style={{
                  fontFamily: `${C.fontSans}, Inter, sans-serif`,
                  fontSize: suggFontSize * 0.92,
                  color: pal.inkSoft,
                  lineHeight: 1.48,
                  marginBottom: Math.round(unit * 0.022),
                }}>{g}</div>
              ))}
            </div>
          ) : null}

          {/* Hero line straight on the lit page — NO white box, NO card border! */}
          <div style={{
            ...A, left: heroLeft, top: heroTop, width: heroW,
          }}>
            <div style={{
              display: "flex", alignItems: "center", gap: Math.round(unit * 0.012),
              fontFamily: `${C.fontMono}, monospace`,
              fontSize: resSourceSize,
              letterSpacing: "0.10em", textTransform: "uppercase",
              color: accent,
              marginBottom: Math.round(unit * 0.018),
            }}>
              <span style={{
                width: Math.round(unit * 0.009), height: Math.round(unit * 0.009),
                borderRadius: "50%", background: accent, display: "inline-block",
              }} />
              {res.source || "Notes"}
            </div>
            <div style={{
              fontFamily: `${C.fontDisplay}, Georgia, serif`,
              fontSize: resHeroSize,
              fontWeight: 600,
              lineHeight: 1.24,
              letterSpacing: "-0.022em",
              color: pal.ink,
            }}>
              <span style={{
                backgroundImage: `linear-gradient(180deg, transparent 62%, ${rgba(accent, isDark ? 0.36 : 0.20)} 62%, ${rgba(accent, isDark ? 0.36 : 0.20)} 94%, transparent 94%)`,
                backgroundRepeat: "no-repeat",
                backgroundSize: `${(drawHL * 100).toFixed(1)}% 100%`,
                boxDecorationBreak: "clone",
                WebkitBoxDecorationBreak: "clone",
                padding: "0 4px",
              }}>{res.line}</span>
            </div>
          </div>
        </div>
      );
    };

    // --- INPUT / COMPOSER VIEW ---
    const renderInputView = () => {
      if (s.showResultsView) return null;
      const isFocused = s.localT >= s.typeStart - 0.1;
      const suggList = Array.isArray(entry.suggestions) ? entry.suggestions.slice(0, 4) : [];
      const rowH = isPortrait ? Math.round(width * 0.118) : Math.round(height * 0.078);
      const micSize = isPortrait ? Math.round(width * 0.108) : Math.round(height * 0.072);
      const showMicGlow = isComposer && C.voiceMode && s.voiceActive;

      return (
        <div style={{ ...A, inset: 0 }}>
          {/* Quiet Brand Wordmark (hides gently on macro emotional beats so words OWN the frame!) */}
          {s.camMode !== "macro" || s.isOpening ? (
            <div style={{
              ...A, left: isPortrait ? fieldLeft : 0, width: isPortrait ? fieldW : width, top: brandTop,
              display: "flex", flexDirection: "column", alignItems: "center",
              opacity: s.isOpening ? clamp(1 - (s.camScale - 1.18) * 1.9, 0, 1) : 1,
            }}>
              <div style={{ display: "flex", alignItems: "center", gap: Math.round(unit * 0.020) }}>
                {renderMark(Math.round(effectiveBrandSize * 0.74))}
                <div style={{
                  fontFamily: `${C.fontDisplay}, Georgia, serif`,
                  fontSize: effectiveBrandSize, fontWeight: 600,
                  letterSpacing: "-0.028em", color: pal.ink, lineHeight: 1,
                }}>{C.name}</div>
              </div>
              {C.tagline ? (
                <div style={{
                  marginTop: Math.round(unit * 0.014),
                  fontFamily: `${C.fontSans}, Inter, sans-serif`,
                  fontSize: dateFontSize * 1.12,
                  color: pal.inkMuted,
                }}>{C.tagline}</div>
              ) : null}
            </div>
          ) : null}

          {/* Subtle Date Hint */}
          {C.showDateHint && entry.date ? (
            <div style={{
              ...A, left: fieldLeft, top: dateTop, width: fieldW,
              display: "flex", alignItems: "center", justifyContent: "center",
              gap: Math.round(unit * 0.010),
              opacity: easeOutCubic(s.localT / 0.24),
              fontFamily: `${C.fontMono}, monospace`,
              fontSize: dateFontSize, letterSpacing: "0.14em",
              textTransform: "uppercase", color: pal.inkMuted,
            }}>
              <span style={{
                width: Math.round(unit * 0.007), height: Math.round(unit * 0.007),
                borderRadius: "50%", background: accent, opacity: 0.85, display: "inline-block",
              }} />
              {entry.date}
            </div>
          ) : null}

          {/* Input Field / Voice Composer Bar (grows smoothly to 2-3 lines on 9:16!) */}
          <div style={{
            ...A, left: fieldLeft, top: fieldTop, width: fieldW, minHeight: fieldH,
            boxSizing: "border-box",
            borderRadius: fieldRadius,
            background: isDark ? "rgba(20,23,31,0.96)" : "rgba(255,255,255,0.94)",
            border: `1.5px solid ${isFocused ? rgba(accent, isDark ? 0.62 : 0.45) : pal.border}`,
            boxShadow: (isComposer && s.localT >= s.typeEnd && entry.result && Array.isArray(C.thinkingGlowColors) && C.thinkingGlowColors.length > 0)
              ? `0 0 28px ${rgba(C.thinkingGlowColors[0], 0.45)}, 0 0 46px ${rgba(C.thinkingGlowColors[C.thinkingGlowColors.length - 1], 0.28)}, 0 18px 50px rgba(0,0,0,0.48)`
              : isFocused
                ? `0 0 0 4px ${rgba(accent, isDark ? 0.16 : 0.09)}, 0 18px 50px rgba(0,0,0,${isDark ? "0.48" : "0.08"})`
                : `0 10px 30px rgba(0,0,0,${isDark ? "0.34" : "0.05"})`,
            display: "flex", alignItems: "center",
            padding: `${fieldPadY}px ${fieldPadX}px`,
            gap: Math.round(fieldPadX * 0.55),
          }}>
            {/* Leading icon: search magnifier OR optional composer "+" button */}
            {!isComposer ? (
              <svg width={Math.round(inputFontSize * 0.72)} height={Math.round(inputFontSize * 0.72)} viewBox="0 0 24 24" style={{ flexShrink: 0, opacity: isFocused ? 0.90 : 0.42 }}>
                <circle cx="11" cy="11" r="6.5" style={{ fill: "none", stroke: isFocused ? accent : pal.inkMuted, strokeWidth: 2 }} />
                <line x1="16" y1="16" x2="20" y2="20" style={{ stroke: isFocused ? accent : pal.inkMuted, strokeWidth: 2, strokeLinecap: "round" }} />
              </svg>
            ) : C.composerLeadingIcon === "plus" ? (
              <div style={{
                flexShrink: 0,
                width: Math.round(fieldMinH * 0.50), height: Math.round(fieldMinH * 0.50),
                borderRadius: "50%",
                background: isDark ? "#FFFFFF" : pal.surfaceSoft,
                display: "flex", alignItems: "center", justifyContent: "center",
                opacity: entry.result ? 0.95 : 0.38,
              }}>
                <svg width={Math.round(fieldMinH * 0.24)} height={Math.round(fieldMinH * 0.24)} viewBox="0 0 24 24">
                  <line x1="12" y1="5" x2="12" y2="19" style={{ stroke: isDark ? "#111318" : pal.ink, strokeWidth: 2.5, strokeLinecap: "round" }} />
                  <line x1="5" y1="12" x2="19" y2="12" style={{ stroke: isDark ? "#111318" : pal.ink, strokeWidth: 2.5, strokeLinecap: "round" }} />
                </svg>
              </div>
            ) : null}

            {/* Typed text (wraps cleanly to 2-3 lines on 9:16; caret stays inline so it never orphans!) */}
            <div style={{
              flex: 1, minWidth: 0,
              fontFamily: `${C.fontSans}, Inter, sans-serif`,
              fontSize: inputFontSize,
              fontWeight: 400,
              lineHeight: 1.24,
              letterSpacing: "-0.015em",
              color: s.typed.length > 0 ? pal.ink : pal.inkMuted,
              whiteSpace: isPortrait ? "pre-wrap" : "nowrap",
              overflow: isPortrait ? "visible" : "hidden",
              wordBreak: "break-word",
            }}>
              <span style={{ color: pal.ink }}>{s.typed}</span>
              <span style={{
                display: "inline-block", verticalAlign: "-0.10em",
                width: Math.max(2.5, Math.round(unit * 0.003)),
                height: Math.round(inputFontSize * 1.04),
                marginLeft: s.typed.length > 0 ? 3 : 0,
                borderRadius: 2,
                background: accent,
                opacity: s.caretOn ? 1 : 0,
              }} />
              {s.typed.length === 0 && !(s.isOpening && s.localT < 0.65) ? (
                <span style={{ marginLeft: 10, color: pal.inkMuted, opacity: 0.48 }}>
                  {isComposer ? C.composerPlaceholder : C.inputPlaceholder}
                </span>
              ) : null}
            </div>

            {/* Composer trailing control: dimmed when entry has no result! */}
            {isComposer ? (
              C.voiceMode ? (
                <div style={{
                  flexShrink: 0,
                  width: micSize, height: micSize,
                  borderRadius: "50%",
                  opacity: entry.result ? 1 : 0.36,
                  background: showMicGlow && entry.result
                    ? `linear-gradient(145deg, ${accent} 0%, ${mixHex(accent, "#FFFFFF", 0.72)} 100%)`
                    : (isDark ? "#202532" : pal.surfaceSoft),
                  boxShadow: showMicGlow && entry.result
                    ? `0 0 ${Math.round(micSize * 0.45)}px ${rgba(accent, 0.72)}, 0 0 ${Math.round(micSize * 0.90)}px ${rgba(accent, 0.34)}`
                    : "none",
                  display: "flex", alignItems: "center", justifyContent: "center",
                  transform: s.ptrPressed ? "scale(0.92)" : `scale(${showMicGlow && entry.result ? (1 + Math.sin(s.t * 9) * 0.045).toFixed(3) : 1})`,
                }}>
                  {showMicGlow && entry.result
                    ? renderWaveform(true, s.t, "#FFFFFF", Math.round(micSize * 0.44))
                    : (
                      <svg width={Math.round(micSize * 0.44)} height={Math.round(micSize * 0.44)} viewBox="0 0 24 24">
                        <rect x="9" y="4" width="6" height="11" rx="3" style={{ fill: "none", stroke: pal.inkMuted, strokeWidth: 2 }} />
                        <path d="M5.5 11.5a6.5 6.5 0 0 0 13 0M12 18v3" style={{ fill: "none", stroke: pal.inkMuted, strokeWidth: 2, strokeLinecap: "round" }} />
                      </svg>
                    )}
                </div>
              ) : (
                <div style={{
                  flexShrink: 0,
                  height: Math.round(fieldMinH * 0.62),
                  padding: `0 ${Math.round(fieldPadX * 0.75)}px`,
                  borderRadius: 999,
                  opacity: entry.result ? 1 : 0.32,
                  background: s.typed.length > 0 && entry.result ? accent : pal.surfaceSoft,
                  color: s.typed.length > 0 && entry.result ? "#FFFFFF" : pal.inkMuted,
                  display: "flex", alignItems: "center", justifyContent: "center",
                  fontFamily: `${C.fontSans}, Inter, sans-serif`,
                  fontSize: Math.round(suggFontSize * 0.85),
                  fontWeight: 600,
                  transform: s.ptrPressed ? "scale(0.94)" : "scale(1)",
                }}>{C.composerButtonLabel}</div>
              )
            ) : null}
          </div>

          {/* Live Suggestions Dropdown (at least 3% H at 16:9, comfortable width at 9:16!) */}
          {s.showSugg && suggList.length > 0 ? (
            <div style={{
              ...A, left: fieldLeft, top: fieldTop + fieldH + Math.round(unit * 0.012), width: fieldW,
              boxSizing: "border-box",
              background: isDark ? "rgba(20,23,31,0.95)" : "rgba(255,255,255,0.93)",
              borderRadius: Math.round(fieldRadius * 0.85),
              border: `1px solid ${pal.border}`,
              overflow: "hidden", padding: `${Math.round(unit * 0.008)}px 0`,
              boxShadow: `0 18px 48px rgba(0,0,0,${isDark ? "0.48" : "0.08"})`,
              opacity: s.suggAlpha,
              transform: `translateY(${(1 - s.suggAlpha) * unit * 0.014}px)`,
            }}>
              {suggList.map((sg, i) => {
                const textStr = String(sg || "");
                const typedLow = s.typed.toLowerCase();
                const matchesPrefix = typedLow.length > 0 && textStr.toLowerCase().startsWith(typedLow);
                const isCallbackGlow = (typeof entry.highlightSuggestion === "number" && entry.highlightSuggestion === i && s.highlightGlow > 0.02);
                const isHovered = (typeof entry.hoverSuggestion === "number" && entry.hoverSuggestion === i && s.ptrHover);
                const rowBg = isCallbackGlow
                  ? rgba(accent, isDark ? 0.28 * s.highlightGlow : 0.14 * s.highlightGlow)
                  : isHovered ? accentSofter : "transparent";
                const rowOpacity = (entry.highlightSuggestion >= 0 && s.highlightGlow > 0.15 && !isCallbackGlow)
                  ? lerp(1, 0.34, s.highlightGlow) : 1;
                return (
                  <div key={i} style={{
                    minHeight: rowH,
                    padding: `${Math.round(unit * 0.008)}px ${fieldPadX}px`,
                    display: "flex", alignItems: "center",
                    gap: Math.round(fieldPadX * 0.50),
                    background: rowBg, opacity: rowOpacity,
                    borderLeft: isCallbackGlow ? `4px solid ${accent}` : "4px solid transparent",
                  }}>
                    <svg width={Math.round(suggFontSize * 0.72)} height={Math.round(suggFontSize * 0.72)} viewBox="0 0 24 24" style={{ flexShrink: 0, opacity: isCallbackGlow ? 0.96 : 0.36 }}>
                      {isCallbackGlow ? (
                        <circle cx="12" cy="12" r="5.5" style={{ fill: accent }} />
                      ) : (
                        <>
                          <circle cx="11" cy="11" r="6" style={{ fill: "none", stroke: pal.inkMuted, strokeWidth: 2 }} />
                          <line x1="15.8" y1="15.8" x2="19.5" y2="19.5" style={{ stroke: pal.inkMuted, strokeWidth: 2, strokeLinecap: "round" }} />
                        </>
                      )}
                    </svg>
                    <div style={{
                      flex: 1, minWidth: 0,
                      whiteSpace: isPortrait ? "normal" : "nowrap",
                      overflow: isPortrait ? "visible" : "hidden",
                      textOverflow: "ellipsis",
                      fontFamily: `${C.fontSans}, Inter, sans-serif`,
                      fontSize: suggFontSize, lineHeight: 1.24,
                      color: isCallbackGlow ? pal.ink : pal.inkSoft,
                      fontWeight: isCallbackGlow ? 600 : 400,
                    }}>
                      {matchesPrefix ? (
                        <>
                          <span style={{ fontWeight: 400, color: pal.inkMuted }}>{textStr.slice(0, s.typed.length)}</span>
                          <span style={{ fontWeight: 600, color: isCallbackGlow ? (isDark ? accentBright : accentDeep) : pal.ink }}>{textStr.slice(s.typed.length)}</span>
                        </>
                      ) : <span>{textStr}</span>}
                    </div>
                  </div>
                );
              })}
            </div>
          ) : null}
        </div>
      );
    };

    // --- Interaction pointer: minimal mouse arrow on 16:9, SOFT TOUCH RING on 9:16! ---
    const renderPointer = () => {
      if (!s.ptrVisible) return null;
      if (isPortrait) {
        if (s.ripple <= 0 && !s.ptrHover) return null;
        const ringR = Math.round(width * 0.055 * (s.ripple > 0 ? (0.7 + s.ripple * 1.45) : 0.85));
        const ringAlpha = s.ripple > 0 ? (1 - s.ripple) * 0.68 : 0.32;
        return (
          <div style={{
            ...A,
            left: s.ptrX - ringR, top: s.ptrY - ringR,
            width: ringR * 2, height: ringR * 2,
            borderRadius: "50%",
            background: rgba(accent, ringAlpha * 0.22),
            border: `2.5px solid ${rgba(accent, ringAlpha)}`,
            pointerEvents: "none",
          }} />
        );
      }
      const curSize = Math.round(unit * 0.032);
      return (
        <div style={{ ...A, left: s.ptrX, top: s.ptrY, pointerEvents: "none" }}>
          {s.ripple > 0 && s.ripple < 1 ? (
            <div style={{
              ...A, left: -unit * 0.045 * s.ripple, top: -unit * 0.045 * s.ripple,
              width: unit * 0.09 * s.ripple, height: unit * 0.09 * s.ripple,
              borderRadius: "50%", border: `2px solid ${rgba(accent, (1 - s.ripple) * 0.72)}`,
            }} />
          ) : null}
          <svg width={curSize} height={curSize} viewBox="0 0 28 28" style={{
            transform: `scale(${s.ptrPressed ? 0.86 : 1})`,
            filter: "drop-shadow(0 3px 6px rgba(0,0,0,0.24))",
          }}>
            <path d="M5 3L23 13.5L14.6 15.6L11.4 24L5 3Z" style={{
              fill: s.ptrHover ? accent : pal.ink,
              stroke: pal.surface, strokeWidth: 2, strokeLinejoin: "round",
            }} />
          </svg>
        </div>
      );
    };

    return (
      <div style={{ ...A, inset: 0, overflow: "hidden", background: pal.bg }}>
        {/* Living light & shadow changing with every entry */}
        {renderLightLayer(pal, s.t, s.localT)}

        {/* Camera wrapper centered on frame */}
        <div style={{
          ...A, inset: 0, transformOrigin: "50% 45%",
          transform: `translate3d(${s.camX.toFixed(2)}px, ${s.camY.toFixed(2)}px, 0) scale(${s.camScale.toFixed(4)})`,
        }}>
          {renderInputView()}
          {renderResultView()}
          {renderPointer()}
        </div>

        {/* Soft lens-edge falloff vignette */}
        {s.focusDim > 0.01 ? (
          <div style={{
            ...A, inset: 0, pointerEvents: "none",
            background: `radial-gradient(ellipse 80% 72% at 50% 46%, transparent 30%, ${rgba(isDark ? "#020306" : "#3A3630", s.focusDim * (isDark ? 0.45 : 0.16))} 100%)`,
          }} />
        ) : null}
      </div>
    );
  };

  const cur = evalScene(time);
  const useBlur = cur.phase === "entry" && cur.inFastMove;

  return (
    <div style={{
      position: "relative", width, height, overflow: "hidden",
      background: cur.phase === "ending" ? getLightPalette(isDark ? "cold-2am" : "rain-night").bg : cur.pal.bg,
    }}>
      {useBlur ? (
        <MotionBlur time={time} fps={fps} shutter={180} samples={18} render={renderSceneContent} />
      ) : (
        renderSceneContent(time)
      )}
      {/* Fine archival paper/film grain to prevent 8-bit banding */}
      <svg width={width} height={height} style={{
        ...A, inset: 0, pointerEvents: "none",
        opacity: isDark ? 0.05 : 0.04,
        mixBlendMode: isDark ? "screen" : "multiply",
      }}>
        <filter id="ts-grain-r2">
          <feTurbulence type="fractalNoise" baseFrequency="0.72" numOctaves="2" stitchTiles="stitch" />
          <feColorMatrix type="saturate" values="0" />
        </filter>
        <rect width={width} height={height} filter="url(#ts-grain-r2)" />
      </svg>
    </div>
  );
}
