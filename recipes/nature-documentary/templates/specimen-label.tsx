// size: 1920x1080 (16:9) or 1080x1920 (9:16)
// Nature documentary — tiny field-guide specimen identification label (first third of film).
// Uses invented mock-Latin binomial from CONFIG. Edit CONFIG only. Times are seconds from clip start.

export default function Graphic({ time, width, height }) {
  const CONFIG = {
    latinName: "Collegius breakroomis",   // Invented mock-Latin binomial (italic book serif)
    commonName: "Office forager",         // Plain field-guide common name (uppercase mono)
    habitat: "Third-floor kitchen",       // Short habitat note after dot ("" to hide)
    plateCode: "FIG. 01",                 // Tiny archival plate index ("" to hide)
    accent: "#8EBAB2",                    // Single cool sage/teal field-guide rule accent
    ink: "#EDF2F0",                       // Soft off-white field-guide text
    latinFont: "Cormorant Garamond",      // Italic book serif for mock-Latin binomial (override for brand font)
    monoFont: "IBM Plex Mono",            // Uppercase mono for plate code & metadata (override for brand font)
    scrimBg: "#0B1718",                   // Deep cool teal-charcoal soft feathered backing behind text
    scrimOpacity: 0.72,                   // Soft feathered field-note scrim (0..0.9)
    position: "bottom-left",              // 'bottom-left' | 'bottom-right' | 'top-left' | 'top-right'
    duration: 3.60,                       // Total clip duration in seconds
    enterDuration: 0.55,                  // Calm hairline draw + text settle
    exitDuration: 0.45,                   // Soft fade out
  };

  const C = CONFIG;
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const easeOutCubic = (u) => 1 - Math.pow(1 - clamp(u, 0, 1), 3);
  const easeInOutSine = (u) => -(Math.cos(Math.PI * clamp(u, 0, 1)) - 1) / 2;

  const hexToRgb = (hex) => {
    const h = String(hex || "#8EBAB2").replace("#", "");
    const f = h.length === 3 ? h.split("").map((c) => c + c).join("") : h.slice(0, 6);
    const n = parseInt(f, 16) || 0;
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const rgba = (hex, a) => {
    const [r, g, b] = hexToRgb(hex);
    return `rgba(${r}, ${g}, ${b}, ${a})`;
  };

  const t = clamp(time, 0, C.duration);
  const ruleIn = easeOutCubic(t / Math.max(0.05, C.enterDuration * 0.72));
  const textIn = easeOutCubic((t - 0.14) / Math.max(0.05, C.enterDuration));
  const exit = 1 - easeInOutSine((t - (C.duration - C.exitDuration)) / Math.max(0.05, C.exitDuration));
  const overall = clamp(exit, 0, 1);

  const isPortrait = height > width;
  const unit = Math.min(width, height);

  // Respect safe margins on both 16:9 and 9:16 mobile feeds.
  // At 9:16 bottom-* sits at bottom: 28% so the label lands squarely inside 60%–75% of frame height.
  const isRight = C.position.includes("right");
  const isTop = C.position.includes("top");
  const padX = Math.round(width * (isPortrait ? (isRight ? 0.14 : 0.08) : 0.052));
  const padY = Math.round(height * (isPortrait ? (C.position.includes("top") ? 0.14 : 0.28) : 0.085));

  // Auto-size mock-Latin binomial so long names stay tidy and never clip.
  // Smallest text stays >= 2.6% of frame height (16:9) and >= 3.2% of frame width (9:16).
  const maxCardW = width * (isPortrait ? 0.84 : 0.56);
  const baseLatinSize = Math.round(isPortrait ? width * 0.064 : height * 0.052);
  const rawLatinW = Math.max(1, String(C.latinName).length) * baseLatinSize * 0.47;
  const latinSize =
    rawLatinW > maxCardW - unit * 0.06
      ? Math.max(isPortrait ? 38 : 30, Math.round(baseLatinSize * ((maxCardW - unit * 0.06) / rawLatinW)))
      : baseLatinSize;

  const metaSize = Math.round(isPortrait ? Math.max(width * 0.034, 36) : Math.max(height * 0.0275, 29));
  const plateSize = Math.round(isPortrait ? Math.max(width * 0.032, 35) : Math.max(height * 0.0262, 28));
  const ruleThick = Math.max(2, Math.round(unit * 0.0028));

  const metaText = [C.commonName, C.habitat].filter(Boolean).join("  ·  ");
  const slideDir = isRight ? 1 : -1;
  const driftX = slideDir * Math.round((1 - textIn) * unit * 0.012);

  // Position anchored cleanly in chosen corner
  const boxStyle = {
    position: "absolute",
    ...(isTop ? { top: padY } : { bottom: padY }),
    ...(isRight ? { right: padX } : { left: padX }),
    display: "flex",
    flexDirection: isRight ? "row-reverse" : "row",
    alignItems: "stretch",
    maxWidth: maxCardW,
    opacity: overall,
  };

  return (
    <div
      style={{
        position: "relative",
        width,
        height,
        overflow: "hidden",
        background: "transparent",
        pointerEvents: "none",
      }}
    >
      <div style={boxStyle}>
        {/* Soft feathered dark glow behind text (oversized so radial falloff hits 0 before edge) */}
        <div
          style={{
            position: "absolute",
            left: isRight ? -Math.round(unit * 0.22) : -Math.round(unit * 0.14),
            right: isRight ? -Math.round(unit * 0.14) : -Math.round(unit * 0.22),
            top: -Math.round(unit * 0.14),
            bottom: -Math.round(unit * 0.14),
            background: `radial-gradient(ellipse 46% 42% at 50% 50%, ${rgba(C.scrimBg, C.scrimOpacity)} 0%, ${rgba(C.scrimBg, C.scrimOpacity * 0.35)} 54%, ${rgba(C.scrimBg, 0)} 86%)`,
            pointerEvents: "none",
          }}
        />

        {/* Single thin vertical field-guide rule drawn down smoothly */}
        <div
          style={{
            position: "relative",
            width: ruleThick,
            flexShrink: 0,
            background: rgba(C.accent, 0.95),
            transform: `scaleY(${ruleIn.toFixed(4)})`,
            transformOrigin: "50% 0%",
            boxShadow: `0 0 ${Math.round(unit * 0.012)}px ${rgba(C.accent, 0.35)}`,
          }}
        />

        {/* Borderless field-guide copy sitting cleanly over feathered glow */}
        <div
          style={{
            position: "relative",
            padding: `${Math.round(unit * 0.008)}px ${Math.round(unit * 0.018)}px ${Math.round(unit * 0.010)}px ${Math.round(unit * 0.020)}px`,
            textAlign: isRight ? "right" : "left",
            opacity: textIn,
            transform: `translateX(${driftX}px)`,
          }}
        >
          {C.plateCode ? (
            <div
              style={{
                fontFamily: `"${C.monoFont}", "IBM Plex Mono", Inter, sans-serif`,
                fontSize: plateSize,
                fontWeight: 500,
                letterSpacing: "0.20em",
                textTransform: "uppercase",
                color: rgba(C.accent, 0.98),
                marginBottom: Math.round(unit * 0.006),
                textShadow: "0 2px 10px rgba(0,0,0,0.88)",
              }}
            >
              {C.plateCode}
            </div>
          ) : null}

          <div
            style={{
              fontFamily: `"${C.latinFont}", "Cormorant Garamond", Inter, sans-serif`,
              fontSize: latinSize,
              fontWeight: 600,
              fontStyle: "italic",
              letterSpacing: "0.02em",
              lineHeight: 1.08,
              color: C.ink,
              textShadow: "0 2px 12px rgba(0,0,0,0.72)",
              whiteSpace: "nowrap",
            }}
          >
            {C.latinName}
          </div>

          {metaText ? (
            <div
              style={{
                fontFamily: `"${C.monoFont}", "IBM Plex Mono", Inter, sans-serif`,
                fontSize: metaSize,
                fontWeight: 500,
                letterSpacing: "0.09em",
                textTransform: "uppercase",
                color: rgba(C.ink, 0.94),
                marginTop: Math.round(unit * 0.008),
                textShadow: "0 2px 12px rgba(0,0,0,0.92)",
                whiteSpace: isPortrait && metaText.length > 22 ? "normal" : "nowrap",
              }}
            >
              {metaText}
            </div>
          ) : null}
        </div>
      </div>
    </div>
  );
}
