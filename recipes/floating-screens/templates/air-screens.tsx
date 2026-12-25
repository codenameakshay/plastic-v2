// size: 1920x1080 (16:9) or 1080x1920 (9:16)
// Floating Screens — single universal air-screen template for spatial app films.
// Supports four modes from one file:
//   - "air"          : transparent overlay of up to 8 floating 3D cards over live footage
//   - "intermission" : pure black dot-grid reveal with mark, headline, tagline and orbiting tilted cards
//   - "ring"         : curved cylindrical arc of floating screens wrapping behind a cutout subject
//   - "endcard"      : pure black dot-grid closing lockup (held line or optional word swap)
//
// Card kinds: "editor", "timeline", "caption", "prompt", "image", "preview", "chart", "raw"
// ("raw" draws a real cropped app capture with zero chrome, notch, or bottom bar.)
// Any card accepts an image/video asset key (including portrait phone captures via aspect: "phone" or kind: "raw"),
// 3D position/tilt/size/focus, light direction & colour, reveal/exit times, and a touch reaction time.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, fps = 24, width, height, assets = {} }) {
  const CONFIG = {
    mode: "air", // "air" | "intermission" | "ring" | "endcard"
    duration: 4.5,

    // Brand identity — every visible word, accent shade, glow and mark derives from these fields.
    brandName: "Plastic",
    introLabel: "Introducing",
    tagline: "Your stories, cut in the air.",
    accent: "#4DA3FF",
    markPath:
      "M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z",
    markViewBox: "0 0 100 100", // match your SVG's real viewBox (e.g. "0 0 1024 1024")
    markFillRule: "evenodd", // "evenodd" | "nonzero"
    markAsset: "", // optional PNG image asset key (overrides markPath when set)
    fontSans: "Plus Jakarta Sans",
    fontUi: "Inter",
    fontFaceCss: "", // optional embedded @font-face CSS (base64 woff2) for project-local brand fonts

    // Global lighting & lens styling for air/ring cards.
    lightAngle: 135, // degrees; 135 = warm morning sun from upper-left
    lightColor: "#FFF1D6",
    lightStrength: 0.28, // 0..1 rim glow and sunlit glass tint
    bgColor: "#000000", // used in "intermission" and "endcard"
    dotColor: "#1D1D1D", // subtle dark dot grid on black plates
    dotPitch: 44, // px at 1920 wide (scaled with min(W,H))
    useMotionBlur: true,
    blurSamples: 10, // fast moves; 1 at rest automatically
    shutter: 180,

    // Optional opening push/pull camera move on "air" (scale from -> to, pan drift).
    cameraStartScale: 1.0,
    cameraEndScale: 1.0,
    cameraEase: "expo-out", // "expo-out" | "cubic-in-out"
    cameraMoveStart: 0.0,
    cameraMoveEnd: 1.4,
    cameraDriftX: 0.0, // share of width across duration
    cameraDriftY: 0.0, // share of height across duration
    driftAmp: 0.008, // gentle ambient air bob as share of height

    // Optional cursor pointer (intermission or preview click).
    cursor: {
      enabled: false,
      startX: 0.72,
      startY: 0.66,
      endX: 0.52,
      endY: 0.56,
      moveStart: 0.4,
      moveEnd: 1.25,
      clickAt: -1,
    },

    // End card layout (mode: "endcard"): "hold" shows one calm line (<= 2.0 s reels); "swap" cycles endWords.
    endMode: "swap", // "swap" | "hold"
    endLine: "", // optional single line when endMode is "hold" (defaults to endWords[0])
    endWords: ["Cuts", "Captions", "Stories", "Together"],
    endWordStart: 0.28,
    endWordStep: 0.58,
    endFinalColor: "#FFFFFF",

    // Ring mode tuning (mode: "ring").
    ringCount: 10,
    ringRadiusX: 0.54, // fraction of width (adapts on 9:16)
    ringHeightRows: 2,
    ringRotateDeg: 14, // subtle orbit across duration
    ringTiltX: 4,
    ringCardTitles: [
      "Timeline",
      "Captions",
      "Color Lab",
      "Beat Sync",
      "Cutout",
      "Audio Mix",
      "Motion",
      "Framing",
      "Export",
      "Story",
    ],
    ringAssets: ["thumb1", "thumb2", "thumb3", "thumb4", "thumb5", "thumb6", "thumb7", "thumb8"],

    // Up to 8 spatial cards for "air" (or "intermission" orbits).
    // Coordinates x,y are normalised frame centres (0..1). w is fraction of min(W,H) (or width when wIsWidth=true).
    cards: [
      {
        id: "hero-editor",
        kind: "editor",
        asset: "thumb1",
        title: "Morning Cut",
        meta: "24 fps · 00:31",
        word: "Launch",
        text: "Cut a morning launch reel",
        clips: ["Intro", "Reveal", "Ring", "Close"],
        x: 0.5,
        y: 0.44,
        z: 0,
        rx: 2,
        ry: -8,
        rz: -1.2,
        w: 0.52,
        h: 0.34,
        aspect: "wide", // "wide" | "square" | "phone" | "pill" | "strip"
        blur: 0, // lens DoF softness in px (0 = sharp)
        opacity: 1,
        revealAt: 0.0,
        revealDur: 0.55,
        exitAt: 99,
        exitDur: 0.35,
        touchAt: 2.2, // triggers ripple + highlight + pop
        typeStart: 0.25,
        typeDur: 1.4,
        slideFromX: 0.0,
        slideFromY: 0.05,
        lightAngle: 135,
        lightColor: "#FFF1D6",
        buttonLabel: "Export",
        chartPoints: [0.68, 0.56, 0.62, 0.38, 0.44, 0.24, 0.3],
      },
      {
        id: "timeline-strip",
        kind: "timeline",
        title: "Sequence 01",
        meta: "00:14:08",
        clips: ["Meadow", "Tap", "Orbit", "Ring"],
        x: 0.26,
        y: 0.72,
        z: 40,
        rx: 8,
        ry: 14,
        rz: -2,
        w: 0.44,
        h: 0.13,
        aspect: "strip",
        blur: 0.5,
        opacity: 0.96,
        revealAt: 0.2,
        revealDur: 0.5,
        exitAt: 99,
        touchAt: -1,
        slideFromX: -0.06,
        slideFromY: 0.04,
      },
      {
        id: "caption-card",
        kind: "caption",
        title: "Caption",
        word: "Effortless",
        text: "Edit in the air",
        x: 0.76,
        y: 0.68,
        z: 60,
        rx: -4,
        ry: -18,
        rz: 2.4,
        w: 0.32,
        h: 0.12,
        aspect: "strip",
        blur: 1.2,
        opacity: 0.94,
        revealAt: 0.38,
        revealDur: 0.48,
        exitAt: 99,
        touchAt: -1,
        slideFromX: 0.06,
        slideFromY: 0.03,
      },
    ],
  };

  const C = CONFIG;
  const isPortrait = height > width;
  const unit = Math.min(width, height);
  const scaleRef = unit / 1080;

  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const lerp = (a, b, u) => a + (b - a) * u;
  const easeOutExpo = (x) => (x >= 1 ? 1 : x <= 0 ? 0 : 1 - Math.pow(2, -9 * x));
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const easeInOutCubic = (x) => {
    const u = clamp(x);
    return u < 0.5 ? 4 * u * u * u : 1 - Math.pow(-2 * u + 2, 3) / 2;
  };
  const springPop = (dt, freq = 15, damp = 0.66) => {
    if (dt <= 0) return 0;
    if (dt > 0.75) return 1;
    const wd = freq * Math.sqrt(1 - damp * damp);
    return 1 - Math.exp(-damp * freq * dt) * (Math.cos(wd * dt) + (damp * freq / wd) * Math.sin(wd * dt));
  };

  // Safe hex & rgba helpers + CSS color-mix compatible accent shades.
  const hexToRgb = (hex) => {
    const h = String(hex || "#4DA3FF").replace("#", "");
    const f = h.length === 3 ? h.split("").map((c) => c + c).join("") : h.slice(0, 6);
    const n = parseInt(f, 16) || 0;
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const rgba = (hex, a) => {
    const [r, g, b] = hexToRgb(hex);
    return `rgba(${r},${g},${b},${clamp(a).toFixed(3)})`;
  };
  const accentSoft = `color-mix(in srgb, ${C.accent} 42%, #ffffff)`;
  const accentDeep = `color-mix(in srgb, ${C.accent} 60%, #0b1018)`;
  const accentGlow = rgba(C.accent, 0.38);

  const resolveAsset = (key) => {
    if (!key || !assets) return null;
    const a = assets[key];
    return a && a.url ? a : null;
  };

  // Subtle dark dot-grid background for intermission and endcard.
  const renderDotGrid = () => {
    const pitch = Math.max(24, Math.round(C.dotPitch * scaleRef));
    const r = Math.max(1.2, 2.0 * scaleRef);
    return (
      <div
        style={{
          position: "absolute",
          inset: 0,
          backgroundColor: C.bgColor,
          backgroundImage: `radial-gradient(${C.dotColor} ${r.toFixed(1)}px, transparent ${(r + 0.5).toFixed(1)}px)`,
          backgroundSize: `${pitch}px ${pitch}px`,
          backgroundPosition: "center center",
        }}
      />
    );
  };

  // Reusable brand mark: accepts PNG image asset (CONFIG.markAsset) or flat SVG path with any viewBox.
  const renderMark = (size, color = "#FFFFFF", extraStyle = {}) => {
    const imgAsset = C.markAsset ? resolveAsset(C.markAsset) : null;
    if (imgAsset) {
      return (
        <img
          src={imgAsset.url}
          style={{ width: size, height: size, objectFit: "contain", display: "block", ...extraStyle }}
        />
      );
    }
    return (
      <svg
        width={size}
        height={size}
        viewBox={C.markViewBox || "0 0 100 100"}
        preserveAspectRatio="xMidYMid meet"
        style={{ display: "block", ...extraStyle }}
      >
        <path d={C.markPath} fill={color} style={{ fillRule: C.markFillRule || "evenodd" }} />
      </svg>
    );
  };

  const fontStyleNode = C.fontFaceCss ? <style>{C.fontFaceCss}</style> : null;

  // Crisp vector cursor pointer matching modern desktop feel (no third-party logos).
  const renderCursor = (t) => {
    const cur = C.cursor;
    if (!cur || !cur.enabled) return null;
    const u = easeInOutCubic((t - cur.moveStart) / Math.max(0.05, cur.moveEnd - cur.moveStart));
    const cx = lerp(cur.startX, cur.endX, u) * width;
    const cy = lerp(cur.startY, cur.endY, u) * height;
    const dtClick = cur.clickAt >= 0 ? t - cur.clickAt : -1;
    const pressScale = dtClick >= 0 && dtClick < 0.22 ? 0.84 + 0.16 * easeOutCubic(dtClick / 0.22) : 1;
    const sz = Math.round(unit * 0.036);
    const vis = clamp((t - (cur.moveStart - 0.15)) / 0.18);
    if (vis <= 0.01) return null;
    return (
      <div
        style={{
          position: "absolute",
          left: cx,
          top: cy,
          opacity: vis,
          transform: `scale(${pressScale.toFixed(3)})`,
          transformOrigin: "2px 2px",
          filter: "drop-shadow(0 6px 12px rgba(0,0,0,0.45))",
          pointerEvents: "none",
          zIndex: 80,
        }}
      >
        <svg width={sz} height={sz} viewBox="0 0 28 28" style={{ display: "block" }}>
          <path
            d="M4 3 L23 13 L14.5 15.2 L11.5 23.5 Z"
            fill="#FFFFFF"
            stroke="#101318"
            style={{ strokeWidth: 2, strokeLinejoin: "round" }}
          />
        </svg>
      </div>
    );
  };

  // Glossy sunlit edge + depth shadow shared by all glass cards.
  const glassFrameStyle = (card, wPx, hPx, radius, touchGlow, isDark = true) => {
    const la = card.lightAngle !== undefined ? card.lightAngle : C.lightAngle;
    const lc = card.lightColor || C.lightColor;
    const ls = C.lightStrength;
    const baseBg = isDark
      ? "rgba(18, 22, 28, 0.78)"
      : "rgba(255, 255, 255, 0.82)";
    const rimHi = rgba(lc, clamp(ls * 1.45, 0.16, 0.62));
    const rimLo = rgba(lc, 0.1);
    const touchRing = touchGlow > 0.01 ? `, 0 0 ${Math.round(44 * scaleRef * touchGlow)}px ${rgba(C.accent, 0.55 * touchGlow)}` : "";
    return {
      width: wPx,
      height: hPx,
      borderRadius: radius,
      overflow: "hidden",
      position: "relative",
      background: `linear-gradient(${la}deg, ${rgba(lc, ls * 0.42)} 0%, ${baseBg} 38%, ${isDark ? "rgba(12,15,20,0.88)" : "rgba(242,246,252,0.86)"} 100%)`,
      border: `${Math.max(1.2, 1.8 * scaleRef).toFixed(1)}px solid ${touchGlow > 0.05 ? accentSoft : rimHi}`,
      boxShadow: `0 ${Math.round(24 * scaleRef)}px ${Math.round(64 * scaleRef)}px rgba(0,0,0,0.42), inset 0 1px 0 ${rgba("#FFFFFF", 0.34)}, inset 0 -1px 0 ${rimLo}${touchRing}`,
    };
  };

  // Shared card inner chrome renderer.
  const renderCardBody = (card, wPx, hPx, t, touchP, touchGlow) => {
    const kind = card.kind || "editor";
    const asset = resolveAsset(card.asset);
    const r = Math.round(
      card.aspect === "phone"
        ? Math.min(wPx, hPx) * 0.14
        : kind === "prompt"
          ? hPx * 0.5
          : Math.min(wPx, hPx) * 0.085
    );

    // Subtle sunlit diagonal sheen passing across the glass surface
    const la = card.lightAngle !== undefined ? card.lightAngle : C.lightAngle;
    const lc = card.lightColor || C.lightColor;
    const sheen = (
      <div
        style={{
          position: "absolute",
          inset: 0,
          background: `linear-gradient(${la}deg, ${rgba(lc, 0.24 * C.lightStrength * 2.2)} 0%, transparent 48%, ${rgba("#FFFFFF", 0.05)} 100%)`,
          pointerEvents: "none",
          zIndex: 4,
        }}
      />
    );

    // Expanding accent ripple ring on touch
    const ripple =
      touchP > 0 && touchP < 1 ? (
        <div
          style={{
            position: "absolute",
            left: "50%",
            top: "50%",
            width: Math.max(wPx, hPx) * (0.28 + touchP * 1.15),
            height: Math.max(wPx, hPx) * (0.28 + touchP * 1.15),
            transform: "translate(-50%, -50%)",
            borderRadius: "50%",
            border: `${Math.max(2, 3 * scaleRef)}px solid ${rgba(C.accent, (1 - touchP) * 0.85)}`,
            boxShadow: `0 0 ${Math.round(28 * scaleRef)}px ${rgba(C.accent, (1 - touchP) * 0.4)}`,
            pointerEvents: "none",
            zIndex: 9,
          }}
        />
      ) : null;

    // 0. RAW UNCHROMED CARD (cropped real app UI capture — zero notch, zero bottom bar, zero added logo)
    if (kind === "raw") {
      const rawR = card.borderRadius !== undefined ? Math.round(card.borderRadius * scaleRef) : Math.round(16 * scaleRef);
      const fit = card.fit || "cover";
      const shadowOn = card.rawShadow !== false;
      const touchRing = touchGlow > 0.01 ? `, 0 0 ${Math.round(40 * scaleRef * touchGlow)}px ${rgba(C.accent, 0.52 * touchGlow)}` : "";
      return (
        <div
          style={{
            width: wPx,
            height: hPx,
            borderRadius: rawR,
            overflow: "hidden",
            position: "relative",
            background: card.rawBg || "transparent",
            border: card.rawFrame ? `${Math.max(1, 1.5 * scaleRef).toFixed(1)}px solid ${rgba(lc, 0.35)}` : undefined,
            boxShadow: shadowOn ? `0 ${Math.round(22 * scaleRef)}px ${Math.round(56 * scaleRef)}px rgba(0,0,0,0.38)${touchRing}` : undefined,
          }}
        >
          {asset ? (
            <img
              src={asset.url}
              style={{ width: "100%", height: "100%", objectFit: fit, display: "block" }}
            />
          ) : null}
          {ripple}
        </div>
      );
    }

    // 1. FROSTED PROMPT PILL (types text, reacts on touch)
    if (kind === "prompt") {
      const fullText = String(card.text || "");
      const tStart = card.typeStart !== undefined ? card.typeStart : (card.touchAt >= 0 ? card.touchAt + 0.14 : 0.25);
      const tDur = Math.max(0.2, card.typeDur || 1.35);
      const typedU = clamp((t - tStart) / tDur);
      const nChars = Math.round(fullText.length * typedU);
      const shown = fullText.slice(0, nChars);
      const caretOn = typedU > 0 && typedU < 1 ? 1 : Math.sin(t * 9) > 0 ? 0.9 : 0;
      const expandU = easeOutExpo((t - tStart + 0.08) / 0.48);
      const btnSize = Math.round(hPx * 0.68);
      const padX = Math.round(hPx * 0.28);
      const fontSz = Math.round(hPx * 0.34);
      const minW = Math.round(wPx * 0.56);
      const curW = Math.round(lerp(minW, wPx, expandU));
      const placeholder = card.placeholder || "Edit...";

      return (
        <div
          style={{
            ...glassFrameStyle(card, curW, hPx, Math.round(hPx * 0.5), touchGlow, true),
            background: `linear-gradient(${la}deg, ${rgba(lc, 0.16)} 0%, rgba(28, 34, 42, 0.78) 45%, rgba(16, 20, 26, 0.84) 100%)`,
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            padding: `0 ${Math.round(hPx * 0.16)}px 0 ${padX}px`,
            margin: "0 auto",
            boxSizing: "border-box",
          }}
        >
          {sheen}
          <div style={{ display: "flex", alignItems: "center", gap: Math.round(hPx * 0.16), minWidth: 0, zIndex: 5 }}>
            <svg width={Math.round(hPx * 0.36)} height={Math.round(hPx * 0.36)} viewBox="0 0 24 24" style={{ flexShrink: 0, filter: "drop-shadow(0 0 5px rgba(255,255,255,0.45))" }}>
              <path
                d="M12 2.5 L14.3 9.2 L21 11.5 L14.3 13.8 L12 20.5 L9.7 13.8 L3 11.5 L9.7 9.2 Z"
                fill="#FFFFFF"
              />
            </svg>
            <div
              style={{
                fontFamily: `${C.fontUi}, sans-serif`,
                fontSize: fontSz,
                fontWeight: 500,
                color: shown ? "#FFFFFF" : "rgba(255,255,255,0.72)",
                whiteSpace: "nowrap",
                letterSpacing: "-0.01em",
              }}
            >
              {shown || placeholder}
              <span
                style={{
                  display: "inline-block",
                  width: Math.max(2, Math.round(fontSz * 0.085)),
                  height: Math.round(fontSz * 1.05),
                  background: C.accent,
                  marginLeft: 3,
                  verticalAlign: "-0.14em",
                  opacity: caretOn,
                  borderRadius: 2,
                }}
              />
            </div>
          </div>
          <div
            style={{
              width: btnSize,
              height: btnSize,
              borderRadius: "50%",
              background: touchGlow > 0.12 ? C.accent : "#FFFFFF",
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              flexShrink: 0,
              zIndex: 5,
              boxShadow: touchGlow > 0.12 ? `0 0 18px ${accentGlow}` : "0 2px 10px rgba(0,0,0,0.22)",
            }}
          >
            <svg width={Math.round(btnSize * 0.48)} height={Math.round(btnSize * 0.48)} viewBox="0 0 24 24">
              <path
                d="M12 5 V19 M5 12 H19"
                stroke={touchGlow > 0.12 ? "#FFFFFF" : "#14181F"}
                style={{ strokeWidth: 2.8, strokeLinecap: "round" }}
              />
            </svg>
          </div>
        </div>
      );
    }

    // 2. FLOATING TIMELINE STRIP
    if (kind === "timeline") {
      const clips = card.clips && card.clips.length ? card.clips : ["Clip 1", "Clip 2", "Clip 3", "Clip 4"];
      const pad = Math.round(hPx * 0.13);
      const headerH = Math.round(hPx * 0.28);
      const playheadU = clamp((t * 0.18 + 0.18) % 0.88 + 0.08, 0.08, 0.94);
      const hues = [C.accent, "#5F7896", "#425870", "#768DA8"];
      return (
        <div style={{ ...glassFrameStyle(card, wPx, hPx, r, touchGlow, true), padding: pad, boxSizing: "border-box" }}>
          {sheen}
          {ripple}
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", height: headerH, zIndex: 5, position: "relative" }}>
            <div style={{ display: "flex", alignItems: "center", gap: Math.round(hPx * 0.08) }}>
              {renderMark(Math.round(headerH * 0.72), C.accent)}
              <span style={{ fontFamily: `${C.fontUi}, sans-serif`, fontSize: Math.round(hPx * 0.155), fontWeight: 600, color: "#FFFFFF" }}>
                {card.title || "Timeline"}
              </span>
            </div>
            <span style={{ fontFamily: `${C.fontUi}, sans-serif`, fontSize: Math.round(hPx * 0.13), fontWeight: 500, color: "rgba(255,255,255,0.68)", fontVariantNumeric: "tabular-nums" }}>
              {card.meta || "00:12"}
            </span>
          </div>
          <div style={{ position: "relative", display: "flex", gap: Math.round(wPx * 0.015), height: hPx - pad * 2 - headerH - Math.round(hPx * 0.1), marginTop: Math.round(hPx * 0.08), zIndex: 5 }}>
            {clips.slice(0, 4).map((cl, idx) => (
              <div
                key={`${card.id}-cl-${idx}`}
                style={{
                  flex: idx === 0 ? 1.25 : idx === 2 ? 1.1 : 0.9,
                  borderRadius: Math.round(hPx * 0.08),
                  background: idx === 0 ? `linear-gradient(135deg, ${C.accent}, ${accentDeep})` : rgba(hues[idx % hues.length], 0.52),
                  border: `1px solid ${rgba("#FFFFFF", idx === 0 ? 0.42 : 0.18)}`,
                  display: "flex",
                  alignItems: "center",
                  paddingLeft: Math.round(wPx * 0.025),
                  fontFamily: `${C.fontUi}, sans-serif`,
                  fontSize: Math.round(hPx * 0.14),
                  fontWeight: 600,
                  color: "#FFFFFF",
                  overflow: "hidden",
                  whiteSpace: "nowrap",
                }}
              >
                {cl}
              </div>
            ))}
            {/* Moving white playhead */}
            <div
              style={{
                position: "absolute",
                left: `${(playheadU * 100).toFixed(2)}%`,
                top: -4,
                bottom: -4,
                width: Math.max(2, Math.round(2.5 * scaleRef)),
                background: "#FFFFFF",
                boxShadow: `0 0 10px ${rgba("#FFFFFF", 0.8)}`,
                borderRadius: 2,
              }}
            />
          </div>
        </div>
      );
    }

    // 3. FLOATING CAPTION CARD
    if (kind === "caption") {
      const pad = Math.round(hPx * 0.16);
      const word = card.word || "";
      return (
        <div style={{ ...glassFrameStyle(card, wPx, hPx, r, touchGlow, true), padding: `0 ${pad}px`, boxSizing: "border-box", display: "flex", flexDirection: "column", justifyContent: "center" }}>
          {sheen}
          {ripple}
          <div style={{ position: "relative", zIndex: 5, display: "flex", alignItems: "center", gap: Math.round(hPx * 0.1), marginBottom: Math.round(hPx * 0.06) }}>
            <div style={{ width: Math.round(hPx * 0.09), height: Math.round(hPx * 0.09), borderRadius: "50%", background: C.accent, boxShadow: `0 0 8px ${accentGlow}` }} />
            <span style={{ fontFamily: `${C.fontUi}, sans-serif`, fontSize: Math.round(hPx * 0.16), fontWeight: 600, letterSpacing: "0.06em", textTransform: "uppercase", color: "rgba(255,255,255,0.68)" }}>
              {card.title || "Caption"}
            </span>
          </div>
          <div style={{ position: "relative", zIndex: 5, fontFamily: `${C.fontSans}, sans-serif`, fontSize: Math.round(hPx * 0.30), fontWeight: 700, color: "#FFFFFF", letterSpacing: "-0.02em", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
            {card.text || ""}{" "}
            {word ? (
              <span style={{ color: accentSoft, padding: `0 ${Math.round(hPx * 0.05)}px`, background: rgba(C.accent, 0.22), borderRadius: Math.round(hPx * 0.07) }}>
                {word}
              </span>
            ) : null}
          </div>
        </div>
      );
    }

    // 4. FLOATING COLOR / CURVE HUD CHART
    if (kind === "chart") {
      const pts = card.chartPoints && card.chartPoints.length >= 2 ? card.chartPoints : [0.72, 0.6, 0.64, 0.42, 0.48, 0.26, 0.3];
      const d = pts
        .map((py, i) => {
          const px = (i / (pts.length - 1)) * 200;
          const yv = 12 + py * 56;
          return `${i === 0 ? "M" : "L"}${px.toFixed(1)},${yv.toFixed(1)}`;
        })
        .join(" ");
      const fillD = `${d} L200,80 L0,80 Z`;
      const sweepU = (t * 0.28) % 1;
      const sx = sweepU * 200;
      const si = Math.min(pts.length - 2, Math.floor(sweepU * (pts.length - 1)));
      const sf = sweepU * (pts.length - 1) - si;
      const sy = 12 + lerp(pts[si], pts[si + 1], sf) * 56;
      return (
        <div style={{ ...glassFrameStyle(card, wPx, hPx, r, touchGlow, true), padding: Math.round(hPx * 0.14), boxSizing: "border-box" }}>
          {sheen}
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: Math.round(hPx * 0.06), position: "relative", zIndex: 5 }}>
            <span style={{ fontFamily: `${C.fontUi}, sans-serif`, fontSize: Math.max(10, Math.round(Math.min(hPx * 0.145, wPx * 0.082))), fontWeight: 600, color: "#FFFFFF", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
              {card.title || "Color"}
            </span>
            <span style={{ fontFamily: `${C.fontUi}, sans-serif`, fontSize: Math.max(10, Math.round(Math.min(hPx * 0.13, wPx * 0.072))), fontWeight: 600, color: accentSoft, whiteSpace: "nowrap", flexShrink: 0, fontVariantNumeric: "tabular-nums" }}>
              {card.meta || "+1.2 EV"}
            </span>
          </div>
          <svg width={wPx - Math.round(hPx * 0.28)} height={hPx * 0.56} viewBox="0 0 200 80" preserveAspectRatio="none" style={{ position: "relative", zIndex: 5, marginTop: Math.round(hPx * 0.06), display: "block" }}>
            <path d={fillD} fill={rgba(C.accent, 0.2)} />
            <path d={d} fill="none" stroke={accentSoft} style={{ strokeWidth: 3, strokeLinecap: "round", strokeLinejoin: "round" }} />
            <circle cx={sx} cy={sy} r={5} fill="#FFFFFF" stroke={C.accent} style={{ strokeWidth: 2.5 }} />
          </svg>
        </div>
      );
    }

    // 5. IMAGE / PORTRAIT PHONE SCREEN / PREVIEW CARD
    if (kind === "image" || kind === "preview") {
      const isPhone = card.aspect === "phone";
      const pad = isPhone ? Math.round(wPx * 0.045) : 0;
      const btnClick = touchGlow > 0.12;
      return (
        <div style={{ ...glassFrameStyle(card, wPx, hPx, r, touchGlow, true), padding: pad, boxSizing: "border-box" }}>
          {sheen}
          {ripple}
          <div style={{ position: "relative", width: "100%", height: "100%", borderRadius: isPhone ? Math.round(r * 0.78) : r, overflow: "hidden", background: "#0F131A" }}>
            {asset ? (
              <img
                src={asset.url}
                style={{ width: "100%", height: "100%", objectFit: "cover", display: "block" }}
              />
            ) : (
              <div style={{ width: "100%", height: "100%", background: `linear-gradient(145deg, ${accentDeep}, #11161F 60%, ${rgba(C.lightColor, 0.2)})` }} />
            )}
            {/* Bottom frosted bar for preview / titled cards */}
            {(kind === "preview" || card.title) && !isPhone ? (
              <div
                style={{
                  position: "absolute",
                  left: 0,
                  right: 0,
                  bottom: 0,
                  padding: `${Math.round(hPx * 0.045)}px ${Math.round(wPx * 0.04)}px`,
                  background: "linear-gradient(to top, rgba(8,10,14,0.82), rgba(8,10,14,0.0))",
                  display: "flex",
                  justifyContent: "space-between",
                  alignItems: "center",
                  zIndex: 6,
                }}
              >
                <div style={{ display: "flex", alignItems: "center", gap: Math.round(wPx * 0.02), minWidth: 0 }}>
                  {renderMark(Math.max(14, Math.round(hPx * 0.075)), "#FFFFFF")}
                  <span style={{ fontFamily: `${C.fontUi}, sans-serif`, fontSize: Math.max(11, Math.round(hPx * 0.068)), fontWeight: 600, color: "#FFFFFF", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
                    {card.title || C.brandName}
                  </span>
                </div>
                {kind === "preview" ? (
                  <div
                    style={{
                      padding: `${Math.round(hPx * 0.02)}px ${Math.round(wPx * 0.036)}px`,
                      borderRadius: 999,
                      background: btnClick ? C.accent : "rgba(255,255,255,0.92)",
                      color: btnClick ? "#FFFFFF" : "#11151B",
                      fontFamily: `${C.fontUi}, sans-serif`,
                      fontSize: Math.max(10, Math.round(hPx * 0.056)),
                      fontWeight: 700,
                      boxShadow: btnClick ? `0 0 18px ${accentGlow}` : "none",
                      transform: `scale(${btnClick ? 0.94 : 1})`,
                      whiteSpace: "nowrap",
                    }}
                  >
                    {card.buttonLabel || "Open"}
                  </div>
                ) : null}
              </div>
            ) : null}
            {/* Subtle phone notch pill when aspect="phone" */}
            {isPhone ? (
              <div
                style={{
                  position: "absolute",
                  top: Math.round(hPx * 0.022),
                  left: "50%",
                  transform: "translateX(-50%)",
                  width: Math.round(wPx * 0.28),
                  height: Math.round(hPx * 0.02),
                  borderRadius: 999,
                  background: "rgba(0,0,0,0.72)",
                  zIndex: 7,
                }}
              />
            ) : null}
          </div>
        </div>
      );
    }

    // 6. FULL EDITOR WINDOW (Plastic UI: header, video viewport, mini timeline, playhead)
    const pad = Math.round(Math.min(wPx, hPx) * 0.042);
    const topH = Math.round(hPx * 0.13);
    const stripH = Math.round(hPx * 0.20);
    const viewH = Math.max(20, hPx - topH - stripH - pad * 3);
    const playU = clamp((t * 0.14 + 0.22) % 0.86 + 0.07, 0.07, 0.93);
    const clips = card.clips && card.clips.length ? card.clips : ["A", "B", "C", "D"];
    return (
      <div style={{ ...glassFrameStyle(card, wPx, hPx, r, touchGlow, true), padding: pad, boxSizing: "border-box", display: "flex", flexDirection: "column", gap: Math.round(pad * 0.72) }}>
        {sheen}
        {ripple}
        {/* Header bar */}
        <div style={{ height: topH, display: "flex", alignItems: "center", justifyContent: "space-between", position: "relative", zIndex: 5 }}>
          <div style={{ display: "flex", alignItems: "center", gap: Math.round(topH * 0.34) }}>
            {renderMark(Math.round(topH * 0.64), C.accent)}
            <span style={{ fontFamily: `${C.fontUi}, sans-serif`, fontSize: Math.max(10, Math.round(topH * 0.44)), fontWeight: 600, color: "#FFFFFF", whiteSpace: "nowrap" }}>
              {card.title || C.brandName}
            </span>
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: Math.round(topH * 0.28) }}>
            <span style={{ fontFamily: `${C.fontUi}, sans-serif`, fontSize: Math.max(9, Math.round(topH * 0.34)), fontWeight: 500, color: "rgba(255,255,255,0.62)", fontVariantNumeric: "tabular-nums" }}>
              {card.meta || `${Math.round(fps)} fps`}
            </span>
            <div style={{ padding: `0 ${Math.round(topH * 0.36)}px`, height: Math.round(topH * 0.68), borderRadius: 999, background: touchGlow > 0.1 ? C.accent : rgba(C.accent, 0.26), border: `1px solid ${rgba(C.accent, 0.58)}`, display: "flex", alignItems: "center", fontFamily: `${C.fontUi}, sans-serif`, fontSize: Math.max(9, Math.round(topH * 0.34)), fontWeight: 700, color: "#FFFFFF" }}>
              {card.buttonLabel || "Export"}
            </div>
          </div>
        </div>
        {/* Video viewport */}
        <div style={{ height: viewH, borderRadius: Math.round(r * 0.58), overflow: "hidden", position: "relative", background: "#0B0E14", zIndex: 5 }}>
          {asset ? (
            <img src={asset.url} style={{ width: "100%", height: "100%", objectFit: "cover", display: "block" }} />
          ) : (
            <div style={{ width: "100%", height: "100%", background: `linear-gradient(135deg, ${accentDeep}, #111722 65%, ${rgba(C.accent, 0.35)})` }} />
          )}
          {/* Crisp floating subtitle pill inside viewport */}
          {card.word ? (
            <div
              style={{
                position: "absolute",
                bottom: Math.round(viewH * 0.08),
                left: "50%",
                transform: "translateX(-50%)",
                padding: `${Math.round(viewH * 0.032)}px ${Math.round(viewH * 0.08)}px`,
                borderRadius: 999,
                background: "rgba(10,12,16,0.68)",
                border: `1px solid ${rgba("#FFFFFF", 0.22)}`,
                fontFamily: `${C.fontSans}, sans-serif`,
                fontSize: Math.max(9, Math.round(viewH * 0.085)),
                fontWeight: 700,
                color: "#FFFFFF",
                whiteSpace: "nowrap",
              }}
            >
              {card.word}
            </div>
          ) : null}
        </div>
        {/* Mini timeline strip */}
        <div style={{ height: stripH, position: "relative", borderRadius: Math.round(r * 0.42), background: "rgba(255,255,255,0.06)", border: `1px solid ${rgba("#FFFFFF", 0.12)}`, padding: Math.round(stripH * 0.14), boxSizing: "border-box", display: "flex", gap: Math.round(wPx * 0.012), zIndex: 5 }}>
          {clips.slice(0, 4).map((cl, idx) => (
            <div
              key={`${card.id}-ed-${idx}`}
              style={{
                flex: idx === 0 ? 1.3 : idx === 1 ? 0.95 : 1.0,
                borderRadius: Math.round(stripH * 0.16),
                background: idx === 0 ? `linear-gradient(120deg, ${C.accent}, ${accentDeep})` : "rgba(255,255,255,0.16)",
                border: `1px solid ${rgba("#FFFFFF", idx === 0 ? 0.42 : 0.14)}`,
                display: "flex",
                alignItems: "center",
                paddingLeft: Math.round(wPx * 0.018),
                fontFamily: `${C.fontUi}, sans-serif`,
                fontSize: Math.max(8, Math.round(stripH * 0.28)),
                fontWeight: 600,
                color: "#FFFFFF",
                overflow: "hidden",
                whiteSpace: "nowrap",
              }}
            >
              {cl}
            </div>
          ))}
          <div style={{ position: "absolute", left: `${(playU * 100).toFixed(2)}%`, top: 2, bottom: 2, width: Math.max(2, Math.round(2.5 * scaleRef)), background: "#FFFFFF", boxShadow: "0 0 8px rgba(255,255,255,0.8)", borderRadius: 2 }} />
        </div>
      </div>
    );
  };

  // Compute responsive pixel size & transform for one spatial card at time t.
  const renderSpatialCard = (card, idx, t) => {
    const revStart = card.revealAt !== undefined ? card.revealAt : idx * 0.08;
    const revDur = Math.max(0.18, card.revealDur || 0.55);
    const dt = t - revStart;
    if (dt < 0) return null;

    const exitStart = card.exitAt !== undefined ? card.exitAt : 999;
    const exitDur = Math.max(0.18, card.exitDur || 0.35);
    const exitU = clamp((t - exitStart) / exitDur);
    if (exitU >= 1) return null;

    const pop = springPop(dt, 14.5, 0.72);
    const enterAlpha = easeOutCubic(dt / (revDur * 0.55));
    const alpha = (card.opacity !== undefined ? card.opacity : 1) * enterAlpha * (1 - easeInOutCubic(exitU));

    // Portrait layout respects true card/asset aspect ratios and clamps inside 9:16 safe bounds.
    let wPx;
    let hPx;
    if (isPortrait) {
      const aObj = resolveAsset(card.asset);
      const isRawOrPhone = card.kind === "raw" || card.aspect === "phone";
      const targetRatio = card.aspectRatio
        ? card.aspectRatio
        : card.aspect === "phone"
          ? (aObj && aObj.width && aObj.height ? aObj.width / aObj.height : 1 / 2.02)
          : card.kind === "raw" && aObj && aObj.width && aObj.height
            ? aObj.width / aObj.height
            : card.aspect === "square"
              ? 1
              : card.aspect === "pill"
                ? 1 / 0.17
                : card.aspect === "strip"
                  ? 1 / 0.24
                  : 1 / 0.62;
      let bw = width * Math.min(0.78, (card.w || 0.45) * 1.55);
      let bh = isRawOrPhone || !card.h
        ? bw / targetRatio
        : Math.max(height * card.h * 0.72, bw / targetRatio);
      // Clamp strictly inside 9:16 safe box (<= 78% width, <= 62% height) while preserving aspect ratio.
      const maxW = width * 0.78;
      const maxH = height * 0.62;
      const sClamp = Math.min(1, maxW / Math.max(1, bw), maxH / Math.max(1, bh));
      wPx = Math.round(bw * sClamp);
      hPx = Math.round(bh * sClamp);
    } else {
      const baseW = width * (card.w || 0.34);
      wPx = Math.round(baseW);
      hPx = Math.round(
        card.h
          ? height * card.h
          : card.aspect === "phone"
            ? wPx * 2.02
            : card.aspect === "square"
              ? wPx
              : card.aspect === "pill"
                ? wPx * 0.17
                : card.aspect === "strip"
                  ? wPx * 0.24
                  : wPx * 0.60
      );
    }

    // Subtle organic air bob so nothing ever looks dead or frozen.
    const bob = Math.sin(t * 1.35 + idx * 1.7) * height * C.driftAmp;
    const driftTilt = Math.sin(t * 0.85 + idx * 2.1) * 1.4;

    // Touch reaction ("touch at 3.2 s"): crisp pop scale + glow + ripple ring.
    const tTouch = card.touchAt !== undefined ? card.touchAt : -1;
    const dtTouch = tTouch >= 0 ? t - tTouch : -1;
    const touchP = dtTouch >= 0 ? clamp(dtTouch / 0.78) : -1;
    const touchGlow = dtTouch >= 0 ? clamp(1 - dtTouch / 0.95) : 0;
    const touchScale = dtTouch >= 0 && dtTouch < 0.55 ? 1 + 0.09 * Math.sin(clamp(dtTouch / 0.22) * Math.PI) * Math.exp(-dtTouch * 3.5) : 1;

    const slideFromX = (card.slideFromX || 0) * width * (1 - easeOutExpo(dt / revDur));
    const slideFromY = (card.slideFromY !== undefined ? card.slideFromY : 0.04) * height * (1 - easeOutExpo(dt / revDur));
    const exitShiftY = -exitU * exitU * height * 0.06;

    const cx = (card.x !== undefined ? card.x : 0.5) * width + slideFromX;
    const cy = (card.y !== undefined ? card.y : 0.5) * height + slideFromY + bob + exitShiftY;
    const cz = card.z || 0;
    const rx = card.rx || 0;
    const ry = (card.ry || 0) + driftTilt;
    const rz = card.rz || 0;
    const sc = lerp(0.84, 1, clamp(pop, 0.75, 1.09)) * touchScale * (1 - 0.06 * exitU);
    const dofBlur = card.blur && card.blur > 0 ? card.blur * scaleRef : 0;

    return (
      <div
        key={card.id || `card-${idx}`}
        style={{
          position: "absolute",
          left: cx,
          top: cy,
          width: wPx,
          height: hPx,
          opacity: clamp(alpha, 0, 1),
          transform: `translate(-50%, -50%) translate3d(0, 0, ${cz}px) rotateX(${rx.toFixed(2)}deg) rotateY(${ry.toFixed(2)}deg) rotateZ(${rz.toFixed(2)}deg) scale(${sc.toFixed(4)})`,
          transformStyle: "preserve-3d",
          filter: dofBlur > 0.1 ? `blur(${dofBlur.toFixed(2)}px)` : undefined,
          zIndex: 10 + Math.round(cz * 0.1) + idx,
        }}
      >
        {renderCardBody(card, wPx, hPx, t, touchP, touchGlow)}
      </div>
    );
  };

  // MODE 1: BLACK DOT-GRID INTERMISSION (orbiting tilted cards around brand lockup)
  if (C.mode === "intermission") {
    const drawInter = (t) => {
      const introU = easeOutExpo(t / 0.48);
      const brandU = easeOutExpo((t - 0.18) / 0.55);
      const tagU = easeOutExpo((t - 0.42) / 0.52);

      // Orbiting font sizing auto-fits 3-letter to 14+ letter brand names cleanly on 16:9 and 9:16
      const baseBrand = Math.round(unit * (isPortrait ? 0.095 : 0.105));
      const estW = Math.max(1, C.brandName.length) * baseBrand * 0.56;
      const maxW = width * (isPortrait ? 0.82 : 0.48);
      const brandSz = estW > maxW ? Math.max(40, Math.round(baseBrand * (maxW / estW))) : baseBrand;
      const markSz = Math.round(unit * (isPortrait ? 0.072 : 0.068));

      const orbitDrift = t * 0.24;
      const cards = C.cards.slice(0, 8);
      return (
        <div style={{ position: "absolute", inset: 0, perspective: `${Math.round(unit * 1.35)}px`, overflow: "hidden" }}>
          {cards.map((card, i) => {
            const c2 = {
              ...card,
              x: (card.x !== undefined ? card.x : 0.5) + Math.sin(orbitDrift + i * 1.1) * 0.008,
              y: (card.y !== undefined ? card.y : 0.5) + Math.cos(orbitDrift * 0.9 + i * 0.9) * 0.01,
              ry: (card.ry || 0) + Math.sin(orbitDrift + i) * 3.5,
            };
            return renderSpatialCard(c2, i, t);
          })}
          {/* Center brand lockup above cards */}
          <div
            style={{
              position: "absolute",
              left: "50%",
              top: "50%",
              transform: `translate(-50%, -50%) scale(${lerp(0.92, 1, brandU).toFixed(4)})`,
              display: "flex",
              flexDirection: "column",
              alignItems: "center",
              textAlign: "center",
              zIndex: 40,
            }}
          >
            <div style={{ opacity: introU, transform: `translateY(${((1 - introU) * 14).toFixed(1)}px)`, marginBottom: Math.round(unit * 0.022) }}>
              {renderMark(markSz, "#FFFFFF")}
            </div>
            <div
              style={{
                fontFamily: `${C.fontSans}, sans-serif`,
                fontSize: Math.round(unit * (isPortrait ? 0.036 : 0.032)),
                fontWeight: 500,
                color: "rgba(255,255,255,0.88)",
                letterSpacing: "-0.01em",
                opacity: introU,
                transform: `translateY(${((1 - introU) * 10).toFixed(1)}px)`,
                marginBottom: Math.round(unit * 0.006),
              }}
            >
              {C.introLabel}
            </div>
            <div
              style={{
                fontFamily: `${C.fontSans}, sans-serif`,
                fontSize: brandSz,
                fontWeight: 700,
                letterSpacing: "-0.035em",
                lineHeight: 1.02,
                color: "#FFFFFF",
                opacity: brandU,
                transform: `translateY(${((1 - brandU) * 16).toFixed(1)}px)`,
                whiteSpace: "nowrap",
              }}
            >
              <span style={{ color: "#FFFFFF" }}>{C.brandName}</span>
            </div>
            <div
              style={{
                marginTop: Math.round(unit * 0.018),
                height: Math.max(3, Math.round(4 * scaleRef)),
                width: Math.round(brandSz * 1.4 * brandU),
                borderRadius: 99,
                background: `linear-gradient(90deg, ${C.accent}, ${accentSoft})`,
                boxShadow: `0 0 ${Math.round(18 * scaleRef)}px ${accentGlow}`,
              }}
            />
            {C.tagline ? (
              <div
                style={{
                  marginTop: Math.round(unit * 0.02),
                  fontFamily: `${C.fontUi}, sans-serif`,
                  fontSize: Math.round(unit * (isPortrait ? 0.030 : 0.024)),
                  fontWeight: 500,
                  color: "rgba(255,255,255,0.78)",
                  opacity: tagU,
                  transform: `translateY(${((1 - tagU) * 10).toFixed(1)}px)`,
                  whiteSpace: "nowrap",
                }}
              >
                {C.tagline}
              </div>
            ) : null}
          </div>
          {renderCursor(t)}
        </div>
      );
    };

    const inFast = time < 0.45;
    return (
      <div style={{ position: "relative", width, height, overflow: "hidden", background: C.bgColor }}>
        {fontStyleNode}
        {renderDotGrid()}
        {C.useMotionBlur && inFast ? (
          <MotionBlur time={time} fps={fps} shutter={C.shutter} samples={C.blurSamples} render={drawInter} />
        ) : (
          drawInter(time)
        )}
      </div>
    );
  }

  // MODE 2: CYLINDRICAL RING OF SCREENS (transparent overlay behind cutout person)
  if (C.mode === "ring") {
    const drawRing = (t) => {
      const enterU = lerp(0.62, 1, easeOutExpo(t / 0.45));
      const count = Math.max(4, Math.min(12, C.ringCount || 7));
      const rows = isPortrait ? 3 : Math.max(1, C.ringHeightRows || 2);
      const rotProgress = (t / Math.max(0.5, C.duration)) * C.ringRotateDeg;
      const rxBase = isPortrait ? width * 0.74 : width * (C.ringRadiusX || 0.62);
      const cardW = Math.round(isPortrait ? width * 0.42 : width * 0.184);
      const cardH = Math.round(cardW * 0.65);
      const rowStepY = Math.round(cardH * 1.14);
      const items = [];
      for (let r = 0; r < rows; r++) {
        for (let i = 0; i < count; i++) {
          const idx = r * count + i;
          const angleSpan = isPortrait ? 132 : 148;
          const baseDeg = -angleSpan / 2 + (angleSpan / (count - 1)) * i + rotProgress - C.ringRotateDeg * 0.5;
          const rad = (baseDeg * Math.PI) / 180;
          const distCenter = Math.abs(baseDeg) / (angleSpan * 0.5);
          const cx = width * 0.5 + Math.sin(rad) * rxBase;
          const arcLift = Math.pow(clamp(distCenter), 1.8) * height * 0.055;
          const cy = height * (isPortrait ? 0.34 : 0.36) + (r - (rows - 1) / 2) * rowStepY - arcLift;
          const depthScale = lerp(0.9, 1, enterU) * lerp(0.92, 1.14, clamp(distCenter));
          const aKey = C.ringAssets && C.ringAssets.length ? C.ringAssets[idx % C.ringAssets.length] : null;
          const title = C.ringCardTitles && C.ringCardTitles.length ? C.ringCardTitles[idx % C.ringCardTitles.length] : C.brandName;
          items.push(
            <div
              key={`ring-${r}-${i}`}
              style={{
                position: "absolute",
                left: cx,
                top: cy,
                width: cardW,
                height: cardH,
                zIndex: 10 + Math.round(clamp(distCenter) * 30) + r,
                opacity: clamp(enterU * (1 - distCenter * 0.16), 0, 1),
                backfaceVisibility: "hidden",
                transform: `translate(-50%, -50%) perspective(${Math.round(unit * 1.1)}px) rotateY(${(-baseDeg * 0.48).toFixed(2)}deg) rotateX(${C.ringTiltX || 3}deg) scale(${depthScale.toFixed(4)})`,
              }}
            >
              {renderCardBody(
                { id: `r-${r}-${i}`, kind: i % 3 === 1 ? "editor" : "image", asset: aKey, title, meta: `${Math.round(fps)} fps`, clips: ["A", "B", "C"], buttonLabel: "Cut" },
                cardW,
                cardH,
                t,
                -1,
                0
              )}
            </div>
          );
        }
      }
      return (
        <div style={{ position: "absolute", inset: 0, perspective: `${Math.round(unit * 1.1)}px`, overflow: "hidden" }}>
          {items}
        </div>
      );
    };
    return (
      <div style={{ position: "relative", width, height, overflow: "hidden" }}>
        {fontStyleNode}
        {drawRing(time)}
      </div>
    );
  }

  // MODE 3: BLACK DOT-GRID END CARD (mark + brandName + held line or optional slot-swapping word)
  if (C.mode === "endcard") {
    const words = C.endWords && C.endWords.length ? C.endWords : ["Together"];
    const isHold = C.endMode === "hold";
    const baseBrand = Math.round(unit * (isPortrait ? 0.095 : 0.088));
    const estW = Math.max(1, C.brandName.length) * baseBrand * 0.56;
    const maxW = width * (isPortrait ? 0.78 : 0.80);
    const brandSz = estW > maxW ? Math.max(40, Math.round(baseBrand * (maxW / estW))) : baseBrand;
    const wordSz = Math.round(brandSz * 0.54);
    const markSz = Math.round(unit * (isPortrait ? 0.068 : 0.056));

    const elapsed = time - C.endWordStart;
    const rawIdx = elapsed < 0 ? 0 : Math.floor(elapsed / Math.max(0.2, C.endWordStep));
    const idx = clamp(rawIdx, 0, words.length - 1);
    const localT = elapsed < 0 ? 0 : elapsed - idx * C.endWordStep;
    const swapU = isHold
      ? easeOutExpo((time - 0.12) / 0.36)
      : idx === 0
        ? easeOutExpo(localT / 0.28)
        : easeOutExpo(localT / 0.22);
    const isFinal = isHold || idx === words.length - 1;
    const shownLine = isHold ? (C.endLine || words[0] || "") : words[idx];
    const wordColor = isFinal ? (C.endFinalColor || "#FFFFFF") : idx % 2 === 0 ? C.accent : accentSoft;
    const lockU = easeOutExpo(time / 0.42);
    // "hold": mark and name stand from the first frame to the last; only the line slides in
    const outFade = !isHold && time > C.duration - 0.35 ? clamp((C.duration - time) / 0.35) : 1;

    return (
      <div style={{ position: "relative", width, height, overflow: "hidden", background: C.bgColor }}>
        {fontStyleNode}
        {renderDotGrid()}
        <div
          style={{
            position: "absolute",
            left: "50%",
            top: "50%",
            transform: `translate(-50%, -50%) scale(${lerp(0.96, 1, lockU).toFixed(4)})`,
            opacity: isHold ? 1 : lockU * outFade,
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            textAlign: "center",
          }}
        >
          <div style={{ marginBottom: Math.round(unit * 0.028) }}>{renderMark(markSz, "#FFFFFF")}</div>
          <div
            style={{
              fontFamily: `${C.fontSans}, sans-serif`,
              fontSize: brandSz,
              fontWeight: 700,
              letterSpacing: "-0.035em",
              lineHeight: 1.05,
              color: "#FFFFFF",
              whiteSpace: "nowrap",
            }}
          >
            {C.brandName}
          </div>
          <div
            style={{
              marginTop: Math.round(unit * 0.014),
              height: Math.round(wordSz * 1.38),
              overflow: "hidden",
              position: "relative",
              minWidth: Math.round(width * 0.52),
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
            }}
          >
            <div
              style={{
                fontFamily: `${C.fontSans}, sans-serif`,
                fontSize: wordSz,
                fontWeight: 600,
                letterSpacing: "-0.02em",
                color: wordColor,
                transform: `translateY(${((1 - swapU) * wordSz * 0.92).toFixed(1)}px)`,
                opacity: clamp(swapU * 1.35, 0, 1),
                whiteSpace: "nowrap",
              }}
            >
              {shownLine}
            </div>
          </div>
        </div>
      </div>
    );
  }

  // MODE 4 (DEFAULT): "air" — up to 8 floating 3D cards over live footage
  const drawAir = (t) => {
    const camDur = Math.max(0.1, C.cameraMoveEnd - C.cameraMoveStart);
    const rawU = clamp((t - C.cameraMoveStart) / camDur);
    const camU = C.cameraEase === "cubic-in-out" ? easeInOutCubic(rawU) : easeOutExpo(rawU);
    const camScale = lerp(C.cameraStartScale, C.cameraEndScale, camU);
    const fullU = clamp(t / Math.max(0.1, C.duration));
    const panX = C.cameraDriftX * width * fullU;
    const panY = C.cameraDriftY * height * fullU;

    return (
      <div
        style={{
          position: "absolute",
          inset: 0,
          perspective: `${Math.round(unit * 1.25)}px`,
          overflow: "hidden",
        }}
      >
        <div
          style={{
            position: "absolute",
            inset: 0,
            transform: `translate3d(${panX.toFixed(1)}px, ${panY.toFixed(1)}px, 0) scale(${camScale.toFixed(4)})`,
            transformOrigin: "center center",
            transformStyle: "preserve-3d",
          }}
        >
          {C.cards.slice(0, 8).map((card, i) => renderSpatialCard(card, i, t))}
        </div>
        {renderCursor(t)}
      </div>
    );
  };

  // Only pay MotionBlur cost during active camera move or fast entrance window.
  const movingFast =
    (time >= C.cameraMoveStart && time <= C.cameraMoveEnd && Math.abs(C.cameraEndScale - C.cameraStartScale) > 0.05) ||
    C.cards.slice(0, 8).some((c) => {
      const rs = c.revealAt !== undefined ? c.revealAt : 0;
      const dist = Math.hypot(c.slideFromX || 0, c.slideFromY || 0);
      return dist > 0.04 && time >= rs && time <= rs + (c.revealDur || 0.55) * 0.7;
    });

  return (
    <div style={{ position: "relative", width, height, overflow: "hidden" }}>
      {fontStyleNode}
      {C.useMotionBlur && movingFast ? (
        <MotionBlur time={time} fps={fps} shutter={C.shutter} samples={C.blurSamples} render={drawAir} />
      ) : (
        drawAir(time)
      )}
    </div>
  );
}
