// size: 1920x1080 (16:9) or 1080x1920 (9:16)
// Nature documentary — prestige serif title card (opening over planet/habitat OR quiet closing card).
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    title: "THE OFFICE KITCHEN",          // Main film title (rendered uppercase with wide classical tracking)
    subtitle: "A Field Study",            // Optional quiet line underneath ("" to hide)
    eyebrow: "",                          // Optional small eyebrow above ("" to hide)
    accent: "#8EBAB2",                    // Single cool sage/teal rule accent (all tints derive from this)
    ink: "#F2F5F4",                       // Soft documentary off-white ink (never harsh #FFFFFF)
    titleFont: "Cinzel",                  // Engraved classical Roman serif display face (override for brand font)
    subFont: "Cormorant Garamond",        // Editorial book serif for subtitle (override for brand font)
    eyebrowFont: "IBM Plex Mono",         // Mono font for optional eyebrow (override for brand font)
    markPath: "",                         // Optional SVG path for closing brand mark ("" to hide)
    markViewBox: "0 0 100 100",           // Any viewBox matching markPath (e.g. "0 0 240 60")
    markColor: "",                        // Optional mark fill colour (defaults to CONFIG.ink)
    markSizePct: 0.085,                   // Mark height as fraction of min(width, height)
    mode: "opening",                      // 'opening' (soft fade in + settle + fade out) | 'closing' (gentle fade in + hold)
    duration: 3.40,                       // Total clip duration in seconds (keep closing <= 2.0 s by default)
    fadeIn: 0.75,                         // Title entrance duration (s)
    fadeOut: 0.55,                        // Exit fade duration (s, ignored when mode === 'closing')
    scrimOpacity: 0.64,                   // Soft dark radial scrim behind title for bright/cloudy footage
    showRule: true,                       // Hairline rule dividing title and subtitle
    verticalOffset: 0.0,                  // Vertical shift as fraction of height (-0.25 up .. +0.25 down)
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
  const enter = easeOutCubic(t / Math.max(0.05, C.fadeIn));
  const exit =
    C.mode === "closing"
      ? 1
      : 1 - easeInOutSine((t - (C.duration - C.fadeOut)) / Math.max(0.05, C.fadeOut));
  const opacity = clamp(enter * exit, 0, 1);

  const isPortrait = height > width;
  const unit = Math.min(width, height);

  // Subtle living optical settle (never static): gentle tracking breathe + slight drift
  const driftU = easeInOutSine(t / Math.max(0.1, C.duration));
  const scale = 0.985 + 0.015 * enter + 0.018 * driftU;
  const trackEm = (isPortrait ? 0.14 : 0.21) + 0.025 * driftU;

  // Auto-fit title width inside safe margin for 3-letter to 24+ letter titles
  const titleUpper = String(C.title || "").toUpperCase();
  const baseTitleSize = Math.round(unit * (isPortrait ? 0.074 : 0.072));
  const estCharFactor = isPortrait ? 0.76 + trackEm * 1.05 : 0.72 + trackEm * 0.92;
  // Portrait safe band is 8%..86% width (78% span); leave headroom for max scale drift (1.018x)
  const maxTitleW = isPortrait ? (width * 0.74) / 1.02 : width * 0.80;
  const estW = isPortrait
    ? baseTitleSize * (titleUpper.length * 0.76 + Math.max(0, titleUpper.length - 1) * trackEm * 1.05)
    : Math.max(1, titleUpper.length) * baseTitleSize * estCharFactor;
  const titleSize =
    estW > maxTitleW && titleUpper.length > 0
      ? Math.max(28, Math.round(baseTitleSize * (maxTitleW / estW)))
      : baseTitleSize;

  const subSize = Math.round(isPortrait ? Math.max(width * 0.044, 44) : Math.max(height * 0.035, 36));
  const eyebrowSize = Math.round(isPortrait ? Math.max(width * 0.034, 35) : Math.max(height * 0.028, 29));
  const ruleW = Math.round(Math.min(maxTitleW * 0.42, unit * (0.28 * easeOutCubic((t - 0.18) / 0.8))));

  const subEnter = easeOutCubic((t - 0.30) / 0.70);
  const subOpacity = clamp(subEnter * exit, 0, 1);

  const markImg = assets && assets.mark ? assets.mark : null;
  const vbParts = String(C.markViewBox || "0 0 100 100").trim().split(/[\s,]+/).map(Number);
  const vbW = vbParts.length === 4 && vbParts[2] > 0 ? vbParts[2] : 100;
  const vbH = vbParts.length === 4 && vbParts[3] > 0 ? vbParts[3] : 100;
  const markH = Math.round(unit * (C.markSizePct || 0.085));
  const markW = Math.round(Math.min(width * 0.72, markH * (vbW / vbH)));

  const topPct = 50 + C.verticalOffset * 100;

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
      {/* Soft borderless radial scrim so white serif stays legible over bright planet/clouds */}
      {C.scrimOpacity > 0 && (
        <div
          style={{
            position: "absolute",
            left: 0,
            top: 0,
            width,
            height,
            opacity: opacity * C.scrimOpacity,
            background: `radial-gradient(ellipse ${isPortrait ? "82% 28%" : "62% 34%"} at 50% ${topPct}%, rgba(4, 10, 11, 0.94) 0%, rgba(4, 10, 11, 0.58) 54%, rgba(4, 10, 11, 0) 100%)`,
          }}
        />
      )}

      {/* Centered classical serif lockup */}
      <div
        style={{
          position: "absolute",
          left: 0,
          top: `${topPct}%`,
          width,
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          textAlign: "center",
          transform: `translateY(-50%) scale(${scale.toFixed(4)})`,
          transformOrigin: isPortrait ? "47% 50%" : "50% 50%",
          opacity,
          padding: `0 ${Math.round(width * (isPortrait ? 0.14 : 0.07))}px 0 ${Math.round(width * (isPortrait ? 0.08 : 0.07))}px`,
          boxSizing: "border-box",
        }}
      >
        {markImg ? (
          <img
            src={markImg.url}
            style={{
              height: markH,
              maxWidth: Math.round(width * 0.72),
              objectFit: "contain",
              marginBottom: Math.round(unit * 0.022),
              filter: "drop-shadow(0 4px 18px rgba(0,0,0,0.65))",
            }}
          />
        ) : C.markPath ? (
          <svg
            viewBox={C.markViewBox || "0 0 100 100"}
            width={markW}
            height={markH}
            style={{
              marginBottom: Math.round(unit * 0.022),
              overflow: "visible",
              filter: "drop-shadow(0 4px 18px rgba(0,0,0,0.65))",
            }}
          >
            <path d={C.markPath} style={{ fill: C.markColor || C.ink, fillRule: "evenodd" }} />
          </svg>
        ) : null}

        {C.eyebrow ? (
          <div
            style={{
              fontFamily: `"${C.eyebrowFont}", "IBM Plex Mono", Inter, sans-serif`,
              fontSize: eyebrowSize,
              fontWeight: 400,
              letterSpacing: "0.28em",
              textTransform: "uppercase",
              color: rgba(C.accent, 0.92),
              marginBottom: Math.round(unit * 0.018),
              textShadow: "0 2px 14px rgba(0,0,0,0.65)",
            }}
          >
            {C.eyebrow}
          </div>
        ) : null}

        <div
          style={{
            fontFamily: `"${C.titleFont}", "Cormorant Garamond", Inter, sans-serif`,
            fontSize: titleSize,
            fontWeight: 500,
            letterSpacing: `${trackEm.toFixed(3)}em`,
            marginRight: `-${trackEm.toFixed(3)}em`, // optical centering for wide letter-spacing
            lineHeight: 1.18,
            color: C.ink,
            textShadow: "0 4px 28px rgba(0,0,0,0.72), 0 1px 4px rgba(0,0,0,0.55)",
            whiteSpace: isPortrait && titleUpper.length > 14 ? "normal" : "nowrap",
          }}
        >
          {titleUpper}
        </div>

        {C.showRule && (C.subtitle || C.eyebrow) ? (
          <div
            style={{
              width: ruleW,
              height: Math.max(1.5, unit * 0.0018),
              marginTop: Math.round(unit * 0.022),
              marginBottom: Math.round(unit * 0.020),
              background: `linear-gradient(90deg, ${rgba(C.accent, 0)} 0%, ${rgba(C.accent, 0.85)} 50%, ${rgba(C.accent, 0)} 100%)`,
              opacity: subOpacity,
            }}
          />
        ) : null}

        {C.subtitle ? (
          <div
            style={{
              fontFamily: `"${C.subFont}", Inter, sans-serif`,
              fontSize: subSize,
              fontWeight: 400,
              fontStyle: "italic",
              letterSpacing: "0.08em",
              color: rgba(C.ink, 0.96),
              opacity: subOpacity,
              transform: `translateY(${Math.round((1 - subEnter) * unit * 0.012)}px)`,
              textShadow: "0 2px 20px rgba(0,0,0,0.92), 0 0 8px rgba(0,0,0,0.75)",
            }}
          >
            {C.subtitle}
          </div>
        ) : null}
      </div>
    </div>
  );
}
