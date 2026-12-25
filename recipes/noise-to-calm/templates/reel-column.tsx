// size: 1920x1080 (16:9) or 1080x1920 (9:16 — safe band 8%..86% width, 12%..78% height)
// Noise-to-calm — Unified Full-Height Reel Column template.
// mode: "chaos" (Act 1): hard-colored problem labels, CRT scanlines, dark scrolling strips, accelerating slot-machine roll (optionally rolling from frame 1 via rollFromStart / initialVelocity) + MotionBlur + dead stop.
// mode: "calm-flip" (Act 3): EXACT SAME column geometry, rising sunrise light, real 3D flip (rotateX 0 -> 180deg) label-for-label into calm twins (NO duplicates when list is shorter than the column!).
// Supports per-item calmInk, oversized overlapping die-cut stickers (assets[item.sticker]) with landing wobble,
// crop chips (calmMediaMode: "screenshots"), and an expandable drawer (CONFIG.drawer) opening one calm label into a real portrait screen capture (84% width, held 1.5 s).
// Edit CONFIG only. Template defaults below are video-editor example content.

import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, frame, width, height, fps = 30, assets }) {
  const CONFIG = {
    mode: "chaos", // "chaos" | "calm-flip"
    calmMediaMode: "drawings", // "drawings" | "screenshots"
    accent: "#E05A33",
    duration: 7.20,
    // Backgrounds
    chaosBg: "#151517",
    sunriseTop: "#FAF2E4",
    sunriseMid: "#F7D3A6",
    sunriseHorizon: "#E88D5A",
    sunriseGlow: "#FFF7E6",
    endBgTop: "#FBF8EC",
    endBgBottom: "#F4E9BB",
    // Typography (single family name OR full CSS font stack like "BrandFont, Inter, sans-serif")
    chaosFont: "Space Grotesk",
    chaosWeight: 700,
    calmFont: "Space Grotesk",
    calmWeight: 600,
    monoFont: "JetBrains Mono",
    // Label-for-label list (defaults are video-editor example content).
    // Optional per-item keys: calmInk, sticker (asset key for overlapping die-cut sticker), screenshotAsset (per-item screen asset), cropY (0..1)
    items: [
      { label: "WRONG TAKE", color: "#C83D0A", icon: "warning", calmLabel: "right take", calmColor: "#F2B06E", calmIcon: "sun", cropY: 0.08 },
      { label: "DEAD AIR", color: "#AD0635", icon: "x", calmLabel: "tight rhythm", calmColor: "#EFA08E", calmIcon: "wave-calm", cropY: 0.18 },
      { label: "UM", color: "#5E3209", icon: "interrobang", calmLabel: "crisp voice", calmColor: "#EBC37A", calmIcon: "note", cropY: 0.28 },
      { label: "NO CAPTIONS", color: "#5A5A60", icon: "mute", calmLabel: "synced words", calmColor: "#9FD1B5", calmIcon: "check", cropY: 0.38 },
      { label: "FINAL_v9", color: "#43284A", icon: "clock", calmLabel: "final cut", calmColor: "#D9B09A", calmIcon: "heart", cropY: 0.48 },
      { label: "SILENCE", color: "#705E14", icon: "wave", calmLabel: "pure pace", calmColor: "#F4D186", calmIcon: "sparkle", cropY: 0.56 },
      { label: "RETAKE #14", color: "#C2121F", icon: "bolt", calmLabel: "first take", calmColor: "#E6A999", calmIcon: "star", cropY: 0.64 },
      { label: "JUMP ERROR", color: "#8C1E58", icon: "cut", calmLabel: "smooth cut", calmColor: "#B7C9AE", calmIcon: "leaf", cropY: 0.72 },
      { label: "SYNC DRIFT", color: "#4C441B", icon: "spiral", calmLabel: "locked beat", calmColor: "#D8C292", calmIcon: "smile", cropY: 0.80 },
      { label: "BAD AUDIO", color: "#7A1214", icon: "warning", calmLabel: "warm sound", calmColor: "#E9B596", calmIcon: "note", cropY: 0.88 },
      { label: "OUT OF FOCUS", color: "#9C540A", icon: "eye-off", calmLabel: "sharp frame", calmColor: "#B8D0B4", calmIcon: "aperture", cropY: 0.22 },
      { label: "BUMPER CUT", color: "#3A2D46", icon: "x", calmLabel: "one clean story", calmColor: "#EFA97E", calmIcon: "sun", cropY: 0.44 },
    ],
    // Dark unbranded take strips behind the chaos reel (zero fake posts)
    darkStrips: [
      { tag: "TAKE_04.MOV", duration: "01:42", asset: "dark1" },
      { tag: "CAM_A_RAW", duration: "02:15", asset: "dark2" },
      { tag: "FINAL_v9", duration: "00:58", asset: "dark3" },
    ],
    // Chaos timing (set rollFromStart: true + initialVelocity > 0 to roll briskly in frame 1)
    rollFromStart: false,
    initialVelocity: 0,
    noDuplicates: false, // always true in calm-flip; set true in chaos to stop repeating short lists
    snapStart: 0.72,
    snapInterval: 0.22,
    rollStart: 2.72,
    rollEnd: 7.20,
    deadStopAt: 7.17,
    // Calm-flip timing (Act 3)
    sunriseDur: 1.40,
    flipStart: 0.75,
    flipStep: 0.56,
    flipDur: 0.52,
    calmRollStart: 4.50,
    calmRollEnd: 8.10,
    isolateStart: 8.70,
    isolateEnd: 9.75,
    // Optional sticker overlap (die-cut picture/sticker overlapping calm pill edge with landing wobble)
    stickerOverlap: true,
    stickerScale: 1.08,
    // Optional drawer expansion: open ONE calm label into a real portrait phone capture (84% width, held 1.5 s)
    drawer: {
      itemIndex: -1, // -1 disables drawer; set to an item index (e.g. 2) to open it
      start: 2.60,
      openDur: 0.42,
      hold: 1.50,
      closeDur: 0.36,
      asset: "screenshot", // asset key in `assets`
    },
    maxSamplesChaos: 22,
    maxSamplesCalm: 14,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const lerp = (a, b, t) => a + (b - a) * t;
  const smoothstep = (a, b, x) => {
    const t = clamp((x - a) / Math.max(0.0001, b - a), 0, 1);
    return t * t * (3 - 2 * t);
  };
  const easeInOutCubic = (x) => {
    const t = clamp(x, 0, 1);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const springEase = (u, freq = 14, damp = 0.68) => {
    if (u <= 0) return 0;
    if (u >= 1) return 1;
    const wd = freq * Math.sqrt(1 - damp * damp);
    const env = Math.exp(-damp * freq * u);
    return 1 - env * (Math.cos(wd * u) + ((damp * freq) / wd) * Math.sin(wd * u));
  };
  const hexToRgb = (hex) => {
    const h = String(hex || "#E05A33").replace("#", "");
    const f = h.length === 3 ? h.split("").map((c) => c + c).join("") : h.slice(0, 6);
    const n = parseInt(f, 16) || 0;
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  // Standard lerp/GLSL order: t = 0 returns a, t = 1 returns b
  const mixHex = (a, b, t) => {
    const [r1, g1, b1] = hexToRgb(a);
    const [r2, g2, b2] = hexToRgb(b);
    const u = clamp(t, 0, 1);
    const ch = (x, y) => Math.round(x * (1 - u) + y * u).toString(16).padStart(2, "0");
    return `#${ch(r1, r2)}${ch(g1, g2)}${ch(b1, b2)}`;
  };
  const fontStack = (f) => (String(f || "Inter").includes(",") ? f : `"${f}", "Inter", sans-serif`);
  const monoStack = String(C.monoFont || "JetBrains Mono").includes(",") ? C.monoFont : `"${C.monoFont}", monospace`;

  // Shared column geometry:
  // 16:9 stays 0.88 * unit centered (wide default pixel-identical).
  // 9:16 fits cleanly inside the 8%..86% phone safe band (width 78% centered at 47%).
  const unit = Math.min(width, height);
  const isPortrait = height > width;
  const pillW = Math.round(isPortrait ? width * 0.78 : unit * 0.88);
  const pillLeft = isPortrait ? Math.round(width * 0.08) : Math.round((width - pillW) / 2);
  const pillH = Math.round(isPortrait ? unit * 0.165 : unit * 0.148);
  const pillGap = Math.round(isPortrait ? unit * 0.044 : unit * 0.036);
  const pitch = pillH + pillGap;
  const pillRadius = Math.round(pillH * 0.19);
  const iconBox = Math.round(pillH * 0.62);

  if (C.mode === "chaos" && time >= C.deadStopAt) {
    return <div style={{ width, height, background: "#000000", position: "relative" }} />;
  }

  // Living animated SVG drawings (18 distinct designs in one shared 44x44 grid)
  const renderIcon = (name, size, strokeColor = "#FFFFFF", t = 0, alive = false) => {
    const sw = 3.6;
    const base = { fill: "none", stroke: strokeColor, strokeWidth: sw, strokeLinecap: "round", strokeLinejoin: "round" };
    const fillBase = { fill: strokeColor, stroke: "none" };
    const ph = alive ? t : 0;
    const pulse = alive ? 1 + 0.09 * Math.sin(ph * 4.2) : 1;
    const sway = alive ? Math.sin(ph * 3.1) * 7 : 0;
    const spin = alive ? ph * 42 : 0;

    let body = null;
    if (name === "warning") {
      body = (
        <>
          <path d="M22 6.5 L38 35.5 Q39 37.5 36.8 37.5 L7.2 37.5 Q5 37.5 6 35.5 Z" style={base} />
          <path d="M22 16.5 L22 26.5" style={{ ...base, strokeWidth: 3.8 }} />
          <circle cx="22" cy="31.8" r="2.2" style={fillBase} />
        </>
      );
    } else if (name === "x") {
      body = (
        <>
          <path d="M11 11 L33 33" style={{ ...base, strokeWidth: 4.1 }} />
          <path d="M33 11.5 L11.5 33" style={{ ...base, strokeWidth: 4.1 }} />
        </>
      );
    } else if (name === "interrobang") {
      body = (
        <>
          <path d="M10 15.5 C10 10.5 19.5 10.2 19.5 15.2 C19.5 19 15 20.4 15 24.5" style={{ ...base, strokeWidth: 3.7 }} />
          <circle cx="15" cy="30.8" r="2.2" style={fillBase} />
          <path d="M30 11.5 L29.2 24.5" style={{ ...base, strokeWidth: 3.9 }} />
          <circle cx="29" cy="30.8" r="2.2" style={fillBase} />
        </>
      );
    } else if (name === "mute") {
      body = (
        <>
          <rect x="17" y="9" width="10" height="16" rx="5" style={base} />
          <path d="M12.5 21 C12.5 27.5 16.8 31 22 31 C27.2 31 31.5 27.5 31.5 21" style={base} />
          <path d="M22 31 L22 36" style={base} />
          <path d="M9 10 L35 34" style={{ ...base, strokeWidth: 3.6 }} />
        </>
      );
    } else if (name === "clock") {
      body = (
        <>
          <circle cx="22" cy="22" r="14" style={base} />
          <path d="M22 13 L22 22 L28.5 26" style={base} />
        </>
      );
    } else if (name === "bolt") {
      body = <path d="M25 6 L11 24 L21 24 L18 38 L33 19 L23 19 Z" style={base} />;
    } else if (name === "cut") {
      body = (
        <>
          <circle cx="13" cy="14" r="4.5" style={base} />
          <circle cx="13" cy="30" r="4.5" style={base} />
          <path d="M17 16 L34 30" style={base} />
          <path d="M17 28 L34 14" style={base} />
        </>
      );
    } else if (name === "wave") {
      body = (
        <>
          <path d="M6 22 L12 22 L16 12 L21 32 L26 14 L30 22 L38 22" style={base} />
          <path d="M10 34 L34 10" style={{ ...base, strokeWidth: 3.0 }} />
        </>
      );
    } else if (name === "spiral") {
      body = <path d="M22 22 m-2 0 a2 2 0 1 0 4 0 a5 5 0 1 0 -10 0 a8.5 8.5 0 1 0 17 0 a12 12 0 1 0 -24 0" style={{ ...base, strokeWidth: 3.0 }} />;
    } else if (name === "eye-off") {
      body = (
        <>
          <path d="M6 22 C11 13 33 13 38 22 C33 31 11 31 6 22 Z" style={base} />
          <circle cx="22" cy="22" r="4" style={base} />
          <path d="M9 9 L35 35" style={{ ...base, strokeWidth: 3.6 }} />
        </>
      );
    } else if (name === "sun") {
      body = (
        <g transform={`translate(22 22) rotate(${(spin * 0.4).toFixed(1)}) scale(${pulse.toFixed(3)}) translate(-22 -22)`}>
          <circle cx="22" cy="22" r="7.5" style={base} />
          <path d="M22 5.5 V9.5 M22 34.5 V38.5 M5.5 22 H9.5 M34.5 22 H38.5 M10.3 10.3 L13.2 13.2 M30.8 30.8 L33.7 33.7 M33.7 10.3 L30.8 13.2 M13.2 30.8 L10.3 33.7" style={base} />
        </g>
      );
    } else if (name === "wave-calm") {
      const oy = Math.sin(ph * 3.8) * 3.2;
      body = (
        <>
          <path d={`M5 ${20 + oy} Q13.5 ${12 - oy} 22 ${20 + oy} T39 ${20 - oy}`} style={base} />
          <path d={`M5 ${29 - oy * 0.6} Q13.5 ${22 + oy * 0.6} 22 ${29 - oy * 0.6} T39 ${29 + oy * 0.6}`} style={{ ...base, strokeWidth: 2.8, opacity: 0.78 }} />
        </>
      );
    } else if (name === "heart") {
      body = (
        <g transform={`translate(22 22) scale(${pulse.toFixed(3)}) translate(-22 -22)`}>
          <path d="M22 35 C12 28 7 22 7 15.5 C7 10.5 11.2 8 15.5 8 C18.6 8 20.8 9.6 22 12 C23.2 9.6 25.4 8 28.5 8 C32.8 8 37 10.5 37 15.5 C37 22 32 28 22 35 Z" style={base} />
        </g>
      );
    } else if (name === "sparkle") {
      const s2 = alive ? 0.8 + 0.35 * Math.sin(ph * 5.6 + 1.4) : 1;
      body = (
        <>
          <g transform={`translate(16 19) scale(${pulse.toFixed(3)}) translate(-16 -19)`}>
            <path d="M16 6.5 L18.7 16.3 L28.5 19 L18.7 21.7 L16 31.5 L13.3 21.7 L3.5 19 L13.3 16.3 Z" style={{ ...base, strokeWidth: 3.0 }} />
          </g>
          <g transform={`translate(33 28) scale(${s2.toFixed(3)}) translate(-33 -28)`}>
            <path d="M33 20.5 L34.6 26.4 L40.5 28 L34.6 29.6 L33 35.5 L31.4 29.6 L25.5 28 L31.4 26.4 Z" style={{ ...base, strokeWidth: 2.6 }} />
          </g>
        </>
      );
    } else if (name === "star") {
      body = (
        <g transform={`translate(22 22) rotate(${sway.toFixed(1)}) scale(${pulse.toFixed(3)}) translate(-22 -22)`}>
          <path d="M22 6.5 L26.6 16.4 L37.5 17.7 L29.4 25.2 L31.5 36 L22 30.7 L12.5 36 L14.6 25.2 L6.5 17.7 L17.4 16.4 Z" style={{ ...base, strokeWidth: 3.2 }} />
        </g>
      );
    } else if (name === "smile") {
      const blink = alive && Math.sin(ph * 2.3) > 0.94 ? 0.25 : 1;
      body = (
        <>
          <circle cx="22" cy="22" r="14" style={base} />
          <ellipse cx="17" cy="18.5" rx="2" ry={2 * blink} style={fillBase} />
          <ellipse cx="27" cy="18.5" rx="2" ry={2 * blink} style={fillBase} />
          <path d="M14.5 25 C17 30 27 30 29.5 25" style={base} />
        </>
      );
    } else if (name === "check") {
      body = (
        <g transform={`translate(22 22) scale(${pulse.toFixed(3)}) translate(-22 -22)`}>
          <circle cx="22" cy="22" r="14" style={base} />
          <path d="M14.5 22.5 L19.8 27.8 L30 16.5" style={{ ...base, strokeWidth: 3.8 }} />
        </g>
      );
    } else if (name === "leaf") {
      body = (
        <g transform={`translate(10 34) rotate(${sway.toFixed(1)}) translate(-10 -34)`}>
          <path d="M10 34 C10 18 20 8 36 8 C36 24 26 34 10 34 Z" style={base} />
          <path d="M10 34 L27 17" style={{ ...base, strokeWidth: 2.8 }} />
        </g>
      );
    } else if (name === "aperture") {
      body = (
        <g transform={`translate(22 22) rotate(${(spin * 0.5).toFixed(1)}) translate(-22 -22)`}>
          <circle cx="22" cy="22" r="13.5" style={base} />
          <circle cx="22" cy="22" r="5" style={base} />
          <path d="M22 8.5 L27 20 M34.5 22 L24 27 M22 35.5 L17 24 M9.5 22 L20 17" style={{ ...base, strokeWidth: 2.4 }} />
        </g>
      );
    } else {
      const bob = alive ? Math.sin(ph * 4.0) * 2.5 : 0;
      body = (
        <g transform={`translate(0 ${bob.toFixed(1)})`}>
          <circle cx="15" cy="30" r="4.5" style={base} />
          <circle cx="30" cy="27" r="4.5" style={base} />
          <path d="M19.5 30 V12 L34.5 9 V27" style={base} />
          <path d="M19.5 18 L34.5 15" style={base} />
        </g>
      );
    }
    return (
      <svg width={size} height={size} viewBox="0 0 44 44" style={{ display: "block", flexShrink: 0, overflow: "visible" }}>
        {body}
      </svg>
    );
  };

  // Resolve per-item screen crop asset OR shared assets.screenshot
  const renderShotCrop = (item, size) => {
    const key = item.screenshotAsset || "screenshot";
    const shot = assets && assets[key] ? assets[key] : (assets && assets.screenshot ? assets.screenshot : null);
    if (!shot || !shot.url) {
      return renderIcon(item.calmIcon, size, item.calmInk || "#241E18", time, true);
    }
    const yPct = clamp((item.cropY || 0.3) * 100, 0, 100);
    return (
      <div
        style={{
          width: Math.round(size * 1.15),
          height: size,
          borderRadius: Math.round(size * 0.22),
          overflow: "hidden",
          border: "2.5px solid rgba(255,255,255,0.92)",
          boxShadow: "0 6px 16px rgba(32,20,10,0.22)",
          background: "#1A1816",
          flexShrink: 0,
        }}
      >
        <img src={shot.url} style={{ width: "100%", height: "100%", objectFit: "cover", objectPosition: `50% ${yPct.toFixed(1)}%`, display: "block" }} />
      </div>
    );
  };

  // Hard chaos face of a pill
  const renderChaosFace = (item, w, h, radius) => {
    const labelStr = String(item.label || "");
    const maxTextW = w - iconBox * 2.35;
    const fontSize = Math.round(Math.min(h * 0.34, maxTextW / Math.max(1, labelStr.length * 0.67)));
    return (
      <div
        style={{
          ...A,
          inset: 0,
          borderRadius: radius,
          background: item.color,
          boxShadow: "0 12px 30px rgba(0,0,0,0.58), inset 0 1px 0 rgba(255,255,255,0.22), inset 0 -2px 0 rgba(0,0,0,0.34)",
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          padding: `0 ${Math.round(w * 0.055)}px`,
          boxSizing: "border-box",
          overflow: "hidden",
          backfaceVisibility: "hidden",
        }}
      >
        <div style={{ ...A, inset: 0, backgroundImage: "repeating-linear-gradient(0deg, rgba(0,0,0,0.24) 0px, rgba(0,0,0,0.24) 2px, transparent 2px, transparent 5px)", opacity: 0.72 }} />
        <div style={{ position: "relative", zIndex: 1 }}>{renderIcon(item.icon, Math.round(h * 0.56), "#FFFFFF", 0, false)}</div>
        <div
          style={{
            position: "relative",
            zIndex: 1,
            fontFamily: fontStack(C.chaosFont),
            fontWeight: C.chaosWeight,
            fontSize,
            letterSpacing: "0.08em",
            color: "#FFFFFF",
            textTransform: "uppercase",
            whiteSpace: "nowrap",
            textShadow: "0 1px 6px rgba(0,0,0,0.45)",
          }}
        >
          {labelStr}
        </div>
        <div style={{ position: "relative", zIndex: 1 }}>{renderIcon(item.icon, Math.round(h * 0.56), "#FFFFFF", 0, false)}</div>
      </div>
    );
  };

  // Soft warm calm twin face — supports per-item calmInk, living SVG drawings, phone crops, and overlapping die-cut stickers with landing wobble!
  const renderCalmFace = (item, w, h, radius, t, flipped = false, flipLandAge = 99) => {
    const labelStr = String(item.calmLabel || item.label || "");
    const stickerAsset = item.sticker && assets && assets[item.sticker] ? assets[item.sticker] : null;
    const hasSticker = Boolean(stickerAsset && stickerAsset.url);
    const maxTextW = w - iconBox * 2.45;
    const fontSize = Math.round(Math.min(h * 0.36, maxTextW / Math.max(1, labelStr.length * 0.58)));
    const bg = item.calmColor || mixHex("#FBF2E4", C.accent, 0.35);
    const ink = item.calmInk || "#241E18";
    const useShot = C.calmMediaMode === "screenshots";

    // Damped landing wobble right as a flipped pill's sticker settles into place
    const wobAngle = flipLandAge >= 0 && flipLandAge < 1.2 ? Math.sin(flipLandAge * 19) * Math.exp(-flipLandAge * 5.2) * 11 : 0;
    const wobScale = flipLandAge >= 0 && flipLandAge < 0.45 ? springEase(clamp(flipLandAge / 0.38, 0, 1), 16, 0.56) : 1;
    const stSize = Math.round(h * (C.stickerOverlap ? C.stickerScale : 0.72));

    return (
      <div
        style={{
          ...A,
          inset: 0,
          borderRadius: radius,
          backfaceVisibility: "hidden",
          transform: flipped ? "rotateX(180deg)" : undefined,
        }}
      >
        {/* Rounded pill background clipped independently so stickers can overlap the edge cleanly! */}
        <div
          style={{
            ...A,
            inset: 0,
            borderRadius: radius,
            background: `linear-gradient(180deg, ${mixHex("#FFFFFF", bg, 0.78)} 0%, ${bg} 100%)`,
            border: "2px solid rgba(255,255,255,0.72)",
            boxShadow: `0 16px 38px ${mixHex("#5C3A20", bg, 0.45)}38, inset 0 2px 0 rgba(255,255,255,0.72)`,
            overflow: "hidden",
          }}
        />
        {/* Inner content row */}
        <div
          style={{
            ...A,
            inset: 0,
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            padding: `0 ${Math.round(w * 0.055)}px`,
            boxSizing: "border-box",
          }}
        >
          <div style={{ position: "relative", zIndex: 1 }}>
            {hasSticker ? (
              <div style={{ width: Math.round(h * 0.56), height: Math.round(h * 0.56) }} />
            ) : useShot ? (
              renderShotCrop(item, Math.round(h * 0.62))
            ) : (
              renderIcon(item.calmIcon || "sun", Math.round(h * 0.56), ink, t, true)
            )}
          </div>
          <div
            style={{
              position: "relative",
              zIndex: 1,
              fontFamily: fontStack(C.calmFont),
              fontWeight: C.calmWeight,
              fontSize,
              letterSpacing: "-0.015em",
              color: ink,
              whiteSpace: "nowrap",
            }}
          >
            {labelStr}
          </div>
          <div style={{ position: "relative", zIndex: 1 }}>
            {useShot && !hasSticker ? (
              renderShotCrop(item, Math.round(h * 0.62))
            ) : (
              renderIcon(item.calmIcon || "sun", Math.round(h * 0.56), mixHex(ink, C.accent, 0.55), t + 1.3, true)
            )}
          </div>
        </div>
        {/* Overlapping die-cut sticker positioned at label height with landing wobble */}
        {hasSticker && (
          <img
            src={stickerAsset.url}
            style={{
              ...A,
              left: Math.round(C.stickerOverlap ? -stSize * 0.22 : w * 0.04),
              top: Math.round((h - stSize) / 2),
              width: stSize,
              height: stSize,
              objectFit: "contain",
              transform: `rotate(${(-5 + wobAngle).toFixed(2)}deg) scale(${wobScale.toFixed(3)})`,
              transformOrigin: "50% 60%",
              zIndex: 4,
              filter: undefined,
            }}
          />
        )}
      </div>
    );
  };

  // ---------------- ACT 1: CHAOS MODE ----------------
  if (C.mode === "chaos") {
    const posAt = (t) => {
      if (C.rollFromStart) {
        const u = clamp(t / Math.max(0.01, C.rollEnd), 0, 1);
        return (C.initialVelocity || 2.8) * t + 16.0 * Math.pow(u, 2.7);
      }
      if (t < C.rollStart) return 0;
      const u = clamp((t - C.rollStart) / Math.max(0.01, C.rollEnd - C.rollStart), 0, 1);
      return 3.5 * Math.pow(u, 1.8) + 21.0 * Math.pow(u, 3.05);
    };
    const velAt = (t) => Math.abs((posAt(t + 0.008) - posAt(t - 0.008)) / 0.016);
    const scaleAt = (t) => {
      const start = C.rollFromStart ? 0 : C.rollStart;
      if (t < start) return 1;
      const u = clamp((t - start) / Math.max(0.01, C.rollEnd - start), 0, 1);
      return 1 + 0.44 * Math.pow(u, 1.9);
    };

    const currentVel = velAt(time);
    const movePxPerFrame = (currentVel * pitch) / fps;
    const samples = movePxPerFrame < 3 ? 1 : Math.min(C.maxSamplesChaos, Math.max(4, Math.round(movePxPerFrame / 7) + 2));

    const drawChaosFrame = (t) => {
      const p = posAt(t);
      const sc = scaleAt(t);
      const peakU = smoothstep(C.rollEnd - 0.55, C.rollEnd - 0.05, t);
      const endJitterX = peakU * Math.sin(Math.round(t * fps) * 3.7) * 14;
      const baseIndex = Math.floor(p);
      const frac = p - baseIndex;
      const centerSlotY = height * 0.5;
      const count = C.items.length;

      const pills = [];
      for (let slot = -4; slot <= 4; slot++) {
        const rawIdx = baseIndex + slot + 2;
        if (C.noDuplicates && (rawIdx < 0 || rawIdx >= count)) continue;
        const idx = ((rawIdx % count) + count) % count;
        const item = C.items[idx];
        if (!item) continue;
        const y = centerSlotY + (slot - frac) * pitch - pillH / 2;
        if (y < -pillH * 1.8 || y > height + pillH * 1.8) continue;
        let entryOp = 1;
        let entryY = 0;
        if (!C.rollFromStart && t < C.rollStart) {
          const order = slot + 2;
          if (order < 0 || order > 4) entryOp = 0;
          else {
            const enterT = C.snapStart + order * C.snapInterval;
            if (t < enterT) entryOp = 0;
            else {
              const e = springEase(clamp((t - enterT) / 0.28, 0, 1), 18, 0.62);
              entryOp = clamp((t - enterT) / 0.06, 0, 1);
              entryY = (1 - e) * -36;
            }
          }
        }
        if (entryOp <= 0.01) continue;
        pills.push(
          <div key={`cp-${slot}`} style={{ ...A, left: pillLeft, top: Math.round(y + entryY), width: pillW, height: pillH, opacity: entryOp }}>
            {renderChaosFace(item, pillW, pillH, pillRadius)}
          </div>
        );
      }

      const feedOffset = (p * 0.55 + t * 0.35) % Math.max(1, C.darkStrips.length);
      const stripW = isPortrait ? pillW : width * 0.36;
      const stripH = isPortrait ? unit * 0.13 : unit * 0.115;
      const stripPitch = Math.round(stripH * 1.24);
      const feedCards = [];
      for (let s = -4; s <= 4; s++) {
        if (C.darkStrips.length === 0) break;
        const si = ((Math.floor(feedOffset) + s) % C.darkStrips.length + C.darkStrips.length) % C.darkStrips.length;
        const st = C.darkStrips[si];
        const sy = height * 0.5 + (s - (feedOffset % 1)) * stripPitch - stripH / 2;
        if (sy < -stripH * 1.5 || sy > height + stripH * 1.5) continue;
        const imgAsset = assets && assets[st.asset] ? assets[st.asset] : null;
        feedCards.push(
          <div
            key={`cf-${s}`}
            style={{
              ...A,
              left: isPortrait ? pillLeft : Math.round((width - stripW) / 2),
              top: Math.round(sy),
              width: Math.round(stripW),
              height: Math.round(stripH),
              borderRadius: 16,
              background: "rgba(24,24,28,0.88)",
              border: "1px solid rgba(255,255,255,0.08)",
              display: "flex",
              alignItems: "center",
              gap: 16,
              padding: 12,
              boxSizing: "border-box",
              opacity: 0.42,
            }}
          >
            <div style={{ width: Math.round(stripH * 1.15), height: "100%", borderRadius: 10, overflow: "hidden", background: "#242429", flexShrink: 0, position: "relative" }}>
              {imgAsset && imgAsset.url && (
                <>
                  <img src={imgAsset.url} style={{ width: "100%", height: "100%", objectFit: "cover", display: "block" }} />
                  <div style={{ ...A, inset: 0, background: "rgba(10,10,12,0.52)" }} />
                </>
              )}
            </div>
            <div style={{ fontFamily: monoStack, fontSize: Math.round(stripH * 0.22), color: "#E4E4E7", fontWeight: 600 }}>
              {st.tag}
            </div>
          </div>
        );
      }

      return (
        <div style={{ ...A, inset: 0, transform: `translate(${endJitterX.toFixed(1)}px, 0px) scale(${sc.toFixed(4)})`, transformOrigin: "50% 50%" }}>
          {feedCards}
          {pills}
        </div>
      );
    };

    const pk = smoothstep(C.rollEnd - 0.55, C.rollEnd - 0.05, time);
    return (
      <div style={{ width, height, background: C.chaosBg, position: "relative", overflow: "hidden" }}>
        <MotionBlur time={time} fps={fps} shutter={samples <= 1 ? 0 : 185} samples={samples <= 1 ? 1 : samples} render={drawChaosFrame} />
        {pk > 0.05 && (
          <div style={{ ...A, inset: 0, boxShadow: `inset ${Math.round(18 * pk)}px 0 ${Math.round(40 * pk)}px rgba(255,30,60,${(0.45 * pk).toFixed(2)}), inset ${Math.round(-18 * pk)}px 0 ${Math.round(40 * pk)}px rgba(20,235,235,${(0.38 * pk).toFixed(2)})` }} />
        )}
        <div style={{ ...A, inset: 0, backgroundImage: "repeating-linear-gradient(0deg, rgba(0,0,0,0.28) 0px, rgba(0,0,0,0.28) 1px, transparent 1px, transparent 4px)", opacity: 0.55 }} />
        <div style={{ ...A, inset: 0, background: "radial-gradient(ellipse at 50% 50%, rgba(0,0,0,0) 48%, rgba(0,0,0,0.68) 100%)" }} />
      </div>
    );
  }

  // ---------------- ACT 3: CALM-FLIP MODE (NO DUPLICATES, 3D FLIP, OPTIONAL DRAWER!) ----------------
  const count = C.items.length;
  const targetHeroPos = Math.max(0, count - 1 - 2);
  const calmPosAt = (t) => {
    if (t <= C.calmRollStart) return 0;
    const u = clamp((t - C.calmRollStart) / Math.max(0.2, C.calmRollEnd - C.calmRollStart), 0, 1);
    return targetHeroPos * easeInOutCubic(u);
  };
  const calmVel = Math.abs((calmPosAt(time + 0.012) - calmPosAt(time - 0.012)) / 0.024);
  const calmMovePx = (calmVel * pitch) / fps;
  const calmSamples = calmMovePx < 2.5 ? 1 : Math.min(C.maxSamplesCalm, Math.max(4, Math.round(calmMovePx / 7) + 2));

  // Optional drawer expansion (opens ONE calm label into a real portrait screen capture, 84% W, held 1.5 s)
  const dr = C.drawer || { itemIndex: -1 };
  const drActive = dr.itemIndex >= 0 && dr.itemIndex < count;
  const drOpenEnd = dr.start + (dr.openDur || 0.42);
  const drHoldEnd = drOpenEnd + (dr.hold || 1.50);
  const drCloseEnd = drHoldEnd + (dr.closeDur || 0.36);
  const drAmount = !drActive
    ? 0
    : time < dr.start
      ? 0
      : time < drOpenEnd
        ? easeInOutCubic((time - dr.start) / Math.max(0.05, dr.openDur || 0.42))
        : time < drHoldEnd
          ? 1
          : time < drCloseEnd
            ? 1 - easeInOutCubic((time - drHoldEnd) / Math.max(0.05, dr.closeDur || 0.36))
            : 0;
  const drW = Math.round(isPortrait ? width * 0.84 : Math.min(width * 0.46, height * 0.62));
  const drH = Math.round(isPortrait ? Math.min(height * 0.56, drW * 1.38) : height * 0.64);
  // Lift the column while the drawer is open so its lower edge stays in the frame (78% of the height on a phone)
  const drTop = height * 0.5 + (dr.itemIndex - Math.floor(calmPosAt(dr.start || 0)) - 2) * pitch + pillH / 2 + Math.round(pillGap * 0.45);
  const drLift = drActive ? Math.max(0, drTop + drH - height * (isPortrait ? 0.78 : 0.94)) * drAmount : 0;
  const drAsset = drActive && assets ? assets[dr.asset || "screenshot"] || assets.screenshot : null;

  const sunRise = easeInOutCubic(clamp(time / Math.max(0.2, C.sunriseDur), 0, 1));
  const horizonCol = mixHex(C.accent, C.sunriseHorizon, 0.72);
  const isolateU = smoothstep(C.isolateStart, C.isolateEnd, time);

  const drawCalmFlipFrame = (t) => {
    const p = calmPosAt(t);
    const baseIndex = Math.floor(p);
    const frac = p - baseIndex;
    const centerSlotY = height * 0.5;
    const nodes = [];

    for (let slot = -4; slot <= 4; slot++) {
      const idx = baseIndex + slot + 2;
      // NEVER duplicate labels when list is shorter than the column — simply let the column end!
      if (idx < 0 || idx >= count) continue;

      const item = C.items[idx];
      let y = centerSlotY + (slot - frac) * pitch - pillH / 2 - drLift;
      // Push adjacent pills gently below the drawer when open
      if (drActive && drAmount > 0.01 && idx > dr.itemIndex) {
        y += drAmount * (drH + pillGap);
      }
      if (y < -pillH * 2.2 || y > height + pillH * 2.2) continue;

      const isHeroLast = idx === count - 1;
      let flipT0 = C.flipStart + idx * C.flipStep;
      if (idx >= 5) {
        flipT0 = C.calmRollStart + ((idx - 4) / Math.max(1, count - 4)) * (C.calmRollEnd - C.calmRollStart) - 0.15;
      }
      const flipU = clamp((t - flipT0) / Math.max(0.1, C.flipDur), 0, 1);
      const angleDeg = 180 * springEase(flipU, 11.5, 0.70);
      const flipLandAge = t - (flipT0 + C.flipDur * 0.78);

      const nonHeroOp = isHeroLast ? 1 : 1 - isolateU;
      if (nonHeroOp <= 0.01) continue;

      nodes.push(
        <div
          key={`cf3d-${idx}`}
          style={{
            ...A,
            left: pillLeft,
            top: Math.round(y),
            width: pillW,
            height: pillH,
            perspective: "1400px",
            opacity: nonHeroOp,
            zIndex: drActive && idx === dr.itemIndex && drAmount > 0.01 ? 10 : 2,
          }}
        >
          <div style={{ position: "relative", width: "100%", height: "100%", transformStyle: "preserve-3d", transform: `rotateX(${angleDeg.toFixed(2)}deg)` }}>
            {renderChaosFace(item, pillW, pillH, pillRadius)}
            {renderCalmFace(item, pillW, pillH, pillRadius, t, true, flipLandAge)}
          </div>
          {/* Optional drawer expanding cleanly downward from this calm label into a real portrait screen capture (84% width, held 1.5 s) */}
          {drActive && idx === dr.itemIndex && drAmount > 0.01 && (
            <div
              style={{
                ...A,
                left: Math.round((pillW - drW) / 2),
                top: pillH + Math.round(pillGap * 0.45),
                width: drW,
                height: Math.round(drH * drAmount),
                borderRadius: Math.round(pillRadius * 1.1),
                background: "#FEFEFE",
                border: "3px solid rgba(255,255,255,0.92)",
                boxShadow: "0 24px 60px rgba(32,20,10,0.22)",
                overflow: "hidden",
                opacity: clamp(drAmount * 1.25, 0, 1),
              }}
            >
              {drAsset && drAsset.url ? (
                <img src={drAsset.url} style={{ width: "100%", height: drH, objectFit: "cover", objectPosition: "50% 0%", display: "block" }} />
              ) : (
                <div style={{ width: "100%", height: drH, display: "flex", alignItems: "center", justifyContent: "center", fontFamily: fontStack(C.calmFont), fontSize: 24, color: "#6E6860" }}>
                  {dr.asset || "screenshot"}
                </div>
              )}
            </div>
          )}
        </div>
      );
    }
    return <div style={{ ...A, inset: 0 }}>{nodes}</div>;
  };

  const washTop = mixHex(C.sunriseTop, C.endBgTop, isolateU);
  const washBot = mixHex(C.sunriseMid, C.endBgBottom, isolateU);

  return (
    <div style={{ width, height, position: "relative", overflow: "hidden", background: C.endBgTop }}>
      <div style={{ ...A, inset: 0, background: `linear-gradient(180deg, ${washTop} 0%, ${washBot} 62%, ${mixHex(horizonCol, C.endBgBottom, isolateU)} 100%)` }} />
      <div
        style={{
          ...A,
          left: "50%",
          top: `${lerp(108, 52, sunRise).toFixed(1)}%`,
          width: unit * 1.45,
          height: unit * 1.45,
          borderRadius: "50%",
          transform: "translate(-50%, -50%)",
          background: `radial-gradient(circle, ${mixHex(C.sunriseGlow, "#000000", 0)}E8 0%, ${mixHex(C.sunriseMid, "#000000", 0)}88 38%, transparent 72%)`,
          opacity: 0.92 * (1 - isolateU * 0.4),
        }}
      />
      <MotionBlur time={time} fps={fps} shutter={calmSamples <= 1 ? 0 : 170} samples={calmSamples <= 1 ? 1 : calmSamples} render={drawCalmFlipFrame} />
    </div>
  );
}
