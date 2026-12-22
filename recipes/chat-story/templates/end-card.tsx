// size: 1440x1080 (4:3), 1920x1080 (16:9), or 1080x1920 (9:16)
// Chat story — Scene 3: pure white closing wordmark card, then hard cut to a small centered editorial illustration that completes the final joke.
// Supports illustrationMode: 'muted-call' (mark with headphones + accent muted-mic badge + coffee steam), 'coffee-break', 'party-hat', or bound assets.illustration.
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height, fps = 30, assets }) {
  const CONFIG = {
    brandName: "Plastic",
    accent: "#0F52C7",
    ink: "#0D0E11",
    markPath:
      "M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z",
    wordmarkFont: "Fraunces",
    illustrationMode: "muted-call", // 'muted-call' | 'coffee-break' | 'party-hat' | 'custom'
    illustrationAt: 1.00, // hard cut from brand name to illustration
    duration: 2.70,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const springPop = (dt, freq = 19, damp = 0.64) => {
    if (dt <= 0) return 0;
    if (dt > 0.45) return 1;
    const wd = freq * Math.sqrt(1 - damp * damp);
    const env = Math.exp(-damp * freq * dt);
    return 1 - env * (Math.cos(wd * dt) + (damp * freq / wd) * Math.sin(wd * dt));
  };

  const hexToRgb = (hex) => {
    const h = String(hex || "#0F52C7").replace("#", "");
    const f = h.length === 3 ? h.split("").map((c) => c + c).join("") : h.slice(0, 6);
    const n = parseInt(f, 16) || 0;
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const mixHex = (hexA, hexB, weightA) => {
    const [r1, g1, b1] = hexToRgb(hexA);
    const [r2, g2, b2] = hexToRgb(hexB);
    const w = clamp(weightA, 0, 1);
    const ch = (a, b) => Math.round(a * w + b * (1 - w)).toString(16).padStart(2, "0");
    return `#${ch(r1, r2)}${ch(g1, g2)}${ch(b1, b2)}`;
  };

  const accentLight = mixHex(C.accent, "#FFFFFF", 0.25);
  const accentDark = mixHex(C.accent, "#000000", 0.72);
  const unit = Math.min(width, height);

  // Auto-size wordmark cleanly for 3-letter names ("Arc") through 14+ letter names ("QuillhavenLabs") at 4:3, 16:9, and 9:16
  const baseWordSize = Math.round(unit * 0.102);
  const estCharW = 0.59;
  const maxWordW = width * 0.80;
  const rawWordW = Math.max(1, C.brandName.length) * baseWordSize * estCharW;
  const wordFontSize = rawWordW > maxWordW
    ? Math.max(36, Math.round(baseWordSize * (maxWordW / rawWordW)))
    : baseWordSize;

  const illSize = Math.round(unit * 0.285);
  const customImg = assets && assets.illustration ? assets.illustration : null;

  const renderIllustration = (dt) => {
    if (customImg && customImg.url) {
      return (
        <img
          src={customImg.url}
          style={{ width: illSize, height: illSize, objectFit: "contain", display: "block" }}
        />
      );
    }

    // Gentle living steam / sparkle wiggle for the first 0.9s before settling into a clean hold
    const sway = Math.sin(dt * 4.2) * Math.exp(-dt * 1.4) * 2.5;
    const badgePop = springPop(dt - 0.08, 20, 0.56);

    if (C.illustrationMode === "coffee-break") {
      return (
        <svg width={illSize} height={illSize} viewBox="0 0 180 180" style={{ display: "block", overflow: "visible" }}>
          {/* Brand mark on left-center */}
          <g transform="translate(22, 44) scale(0.92)">
            <path d={C.markPath} fill={C.ink} style={{ fillRule: "evenodd" }} />
          </g>
          {/* Steaming coffee cup tucked cleanly beside the mark */}
          <g transform={`translate(114, 92) scale(${clamp(badgePop, 0.01, 1.2).toFixed(3)})`}>
            {/* Rising steam curls */}
            <path
              d={`M16 -8 C12 -18, 22 -24, ${16 + sway * 0.5} -34`}
              fill="none"
              stroke={C.accent}
              style={{ strokeWidth: 4.5, strokeLinecap: "round" }}
            />
            <path
              d={`M30 -6 C26 -15, 36 -21, ${30 - sway * 0.5} -30`}
              fill="none"
              stroke={C.accent}
              style={{ strokeWidth: 4, strokeLinecap: "round", opacity: 0.72 }}
            />
            {/* Mug body */}
            <rect x="4" y="2" width="38" height="34" rx="8" fill="#FFFFFF" stroke={C.ink} style={{ strokeWidth: 5 }} />
            <path d="M42 10 H48 C54 10 54 26 48 26 H42" fill="none" stroke={C.ink} style={{ strokeWidth: 5, strokeLinecap: "round" }} />
            <rect x="11" y="12" width="24" height="10" rx="3" fill={C.accent} />
          </g>
        </svg>
      );
    }

    if (C.illustrationMode === "party-hat") {
      return (
        <svg width={illSize} height={illSize} viewBox="0 0 180 180" style={{ display: "block", overflow: "visible" }}>
          {/* Brand mark centered */}
          <g transform="translate(40, 56) scale(1.0)">
            <path d={C.markPath} fill={C.ink} style={{ fillRule: "evenodd" }} />
          </g>
          {/* Jaunty tilted accent party hat */}
          <g transform={`translate(90, 56) rotate(${(-12 + sway * 0.6).toFixed(2)}) scale(${clamp(badgePop, 0.01, 1.2).toFixed(3)})`}>
            <polygon points="0,-46 -26,8 26,8" fill={C.accent} stroke={C.ink} style={{ strokeWidth: 5, strokeLinejoin: "round" }} />
            <circle cx="0" cy="-48" r="8" fill={C.ink} />
            <path d="M-12 -14 L14 -6" fill="none" stroke="#FFFFFF" style={{ strokeWidth: 4, strokeLinecap: "round" }} />
          </g>
          {/* 3 crisp sparks */}
          <circle cx="38" cy="44" r="5" fill={C.accent} />
          <circle cx="146" cy="52" r="4" fill={C.ink} />
          <circle cx="148" cy="128" r="5" fill={C.accent} />
        </svg>
      );
    }

    // Default 'muted-call': bold black mark wearing over-ear headphones + vivid accent muted-mic badge on lower right
    // Directly completes the "please don't invite me to the 'quick 5-min notes call'" joke!
    return (
      <svg width={illSize} height={illSize} viewBox="0 0 180 180" style={{ display: "block", overflow: "visible" }}>
        {/* Sleek over-ear headphone headband arching cleanly over the mark */}
        <path
          d="M36 92 C36 32, 144 32, 144 92"
          fill="none"
          stroke={C.ink}
          style={{ strokeWidth: 9.5, strokeLinecap: "round" }}
        />
        {/* Left & right ear cushions */}
        <rect x="24" y="76" width="18" height="40" rx="9" fill={C.ink} />
        <rect x="138" y="76" width="18" height="40" rx="9" fill={C.ink} />
        <rect x="29" y="84" width="5" height="24" rx="2.5" fill={accentLight} />
        <rect x="146" y="84" width="5" height="24" rx="2.5" fill={accentLight} />

        {/* Center geometric brand mark */}
        <g transform="translate(46, 52) scale(0.88)">
          <path d={C.markPath} fill={C.ink} style={{ fillRule: "evenodd" }} />
        </g>

        {/* Tiny floating music note above-left (headphones on, unbothered!) */}
        <g transform={`translate(28, ${(44 + sway * 0.7).toFixed(2)})`}>
          <path d="M4 16 V4 L14 1 V13" fill="none" stroke={C.accent} style={{ strokeWidth: 3.2, strokeLinecap: "round", strokeLinejoin: "round" }} />
          <circle cx="1.5" cy="16.5" r="3.2" fill={C.accent} />
          <circle cx="11.5" cy="13.5" r="3.2" fill={C.accent} />
        </g>

        {/* Crisp vivid-accent muted-microphone badge popping onto lower-right corner */}
        <g transform={`translate(132, 128) scale(${clamp(badgePop, 0.01, 1.2).toFixed(3)})`}>
          <circle cx="0" cy="0" r="26" fill={C.accent} stroke="#FFFFFF" style={{ strokeWidth: 5 }} />
          {/* Minimal mic silhouette */}
          <rect x="-5.5" y="-13" width="11" height="17" rx="5.5" fill="#FFFFFF" />
          <path d="M-10.5 -1 C-10.5 6.5, 10.5 6.5, 10.5 -1" fill="none" stroke="#FFFFFF" style={{ strokeWidth: 2.6, strokeLinecap: "round" }} />
          <path d="M0 7 V12.5" fill="none" stroke="#FFFFFF" style={{ strokeWidth: 2.6, strokeLinecap: "round" }} />
          {/* Bold diagonal mute slash */}
          <path d="M-13 -13 L13 13" fill="none" stroke={accentDark} style={{ strokeWidth: 6.2, strokeLinecap: "round" }} />
          <path d="M-13 -13 L13 13" fill="none" stroke="#FFFFFF" style={{ strokeWidth: 3.0, strokeLinecap: "round" }} />
        </g>
      </svg>
    );
  };

  const renderFrame = (t) => {
    const showIll = t >= C.illustrationAt;
    const wordScale = t < 0.14 ? 0.972 + 0.028 * clamp(t / 0.14, 0, 1) : 1;
    const illDt = t - C.illustrationAt;
    const illScale = showIll ? 0.88 + 0.12 * springPop(illDt, 20, 0.65) : 1;

    return (
      <div
        style={{
          ...A,
          inset: 0,
          width,
          height,
          overflow: "hidden",
          background: "#FFFFFF",
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
        }}
      >
        {!showIll ? (
          <div
            style={{
              fontFamily: `${C.wordmarkFont}, Georgia, serif`,
              fontSize: wordFontSize,
              fontWeight: 700,
              color: C.ink,
              letterSpacing: "-0.025em",
              lineHeight: 1.05,
              whiteSpace: "nowrap",
              transform: `scale(${wordScale.toFixed(4)})`,
            }}
          >
            {C.brandName}
          </div>
        ) : (
          <div style={{ transform: `scale(${illScale.toFixed(4)})` }}>
            {renderIllustration(illDt)}
          </div>
        )}
      </div>
    );
  };

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: "hidden" }}>
      {renderFrame(time)}
    </div>
  );
}
