// size: 1080x1080 (1:1), 1080x1920 (9:16), or 1920x1080 (16:9)
// Lock screen launch — standalone End Card matching the drifting woven background, wordmark, one-line tagline, and mark icon.
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time = 0, width = 1080, height = 1080, assets }) {
  // =========================================================================
  // CONFIG — edit ONLY this object to customize brand, copy, colors & timing
  // =========================================================================
  const CONFIG = {
    brandName: "PLASTIC",
    tagline: "Your edit, already done.",
    cta: "", // optional short text under the mark (leave empty unless you supply a real URL)
    bgColor: "#0e0629", // deep dark canvas color (checkerboard shades derive from this)
    bgPattern: "grid", // "grid" | "plain"
    bgGlow: true,
    accent: "#6D4AFF", // brand accent hex (glow + icon gradient derive from this)
    ink: "#FFFFFF",
    markPath:
      "M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z",
    markViewBox: "0 0 100 100", // full viewBox string (supports wide/tall marks) or legacy square number
    wordmarkFont: "Unbounded",
    bodyFont: "Plus Jakarta Sans",
    taglineAt: 0.5, // seconds after end-card start
    markAt: 1.0, // seconds after end-card start
    showMark: true,
    gridDriftStart: 10.0, // pass scene start time if continuing drift seamlessly
    duration: 2.0,
  };

  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const springPop = (dt, freq = 18, damp = 0.66) => {
    if (dt <= 0) return 0;
    if (dt > 0.6) return 1;
    const wd = freq * Math.sqrt(1 - damp * damp);
    return 1 - Math.exp(-damp * freq * dt) * (Math.cos(wd * dt) + ((damp * freq) / wd) * Math.sin(wd * dt));
  };
  const easeOutExpo = (u) => (u >= 1 ? 1 : 1 - Math.pow(2, -9 * clamp(u, 0, 1)));

  const hexToRgb = (hex) => {
    const h = String(hex || "#6D4AFF").replace("#", "");
    const f = h.length === 3 ? h.split("").map((c) => c + c).join("") : h.slice(0, 6);
    const n = parseInt(f, 16) || 0;
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const mixHex = (a, b, w) => {
    const [r1, g1, b1] = hexToRgb(a);
    const [r2, g2, b2] = hexToRgb(b);
    const t = clamp(w, 0, 1);
    const c = (x, y) => Math.round(x * t + y * (1 - t)).toString(16).padStart(2, "0");
    return `#${c(r1, r2)}${c(g1, g2)}${c(b1, b2)}`;
  };
  const rgba = (hex, alpha) => {
    const [r, g, b] = hexToRgb(hex);
    return `rgba(${r},${g},${b},${alpha})`;
  };

  const unit = Math.min(width, height);
  const tile = Math.max(28, Math.round(unit * 0.044));
  const tileAlt = mixHex(CONFIG.bgColor, CONFIG.accent, 0.85);
  const tileHi = mixHex(tileAlt, "#FFFFFF", 0.96);
  const driftY = ((time + CONFIG.gridDriftStart) * unit * 0.018) % (tile * 2);

  // Auto-size wordmark cleanly for 3-letter through 14+ letter names at any aspect ratio
  const maxWordW = width * 0.78;
  const baseWordSize = Math.round(unit * 0.098);
  const estCharW = 0.76; // Unbounded is wide
  const rawW = Math.max(1, CONFIG.brandName.length) * baseWordSize * estCharW;
  const wordSize = rawW > maxWordW ? Math.max(36, Math.round(baseWordSize * (maxWordW / rawW))) : baseWordSize;

  const tagSize = Math.round(clamp(unit * 0.036, 26, 46));
  const markBox = Math.round(unit * 0.132);
  const markRadius = Math.round(markBox * 0.24);
  const accentLight = mixHex(CONFIG.accent, "#FFFFFF", 0.22);
  const accentDeep = mixHex(CONFIG.accent, "#000000", 0.35);

  const logoIn = easeOutExpo(time / 0.22);
  const tagIn = easeOutExpo((time - CONFIG.taglineAt) / 0.42);
  const markPop = springPop(time - CONFIG.markAt, 19, 0.6);
  const customIcon = assets && assets.icon && assets.icon.url ? assets.icon.url : null;

  return (
    <div
      style={{
        position: "relative",
        width,
        height,
        overflow: "hidden",
        backgroundColor: CONFIG.bgColor,
        fontFamily: `${CONFIG.bodyFont}, Inter, sans-serif`,
      }}
    >
      {/* Drifting woven checkerboard (or plain ground) derived from bgColor + accent */}
      {CONFIG.bgPattern !== "plain" && (
        <div
          style={{
            position: "absolute",
            left: -tile * 2,
            top: -tile * 4 + driftY,
            width: width + tile * 4,
            height: height + tile * 8,
            backgroundImage: `linear-gradient(45deg, ${tileHi} 25%, transparent 25%), linear-gradient(-45deg, ${tileHi} 25%, transparent 25%), linear-gradient(45deg, transparent 75%, ${tileHi} 75%), linear-gradient(-45deg, transparent 75%, ${tileHi} 75%)`,
            backgroundSize: `${tile * 2}px ${tile * 2}px`,
            backgroundPosition: `0 0, 0 ${tile}px, ${tile}px -${tile}px, -${tile}px 0`,
            opacity: 0.72,
          }}
        />
      )}
      {/* Subtle brand glow + deep edge vignette */}
      {CONFIG.bgGlow !== false && (
        <div
          style={{
            position: "absolute",
            inset: 0,
            background: `radial-gradient(circle at 50% 48%, ${rgba(CONFIG.accent, 0.28)} 0%, ${rgba(CONFIG.bgColor, 0.22)} 48%, ${rgba("#000000", 0.72)} 100%)`,
          }}
        />
      )}

      {/* Centered calm end stack */}
      <div
        style={{
          position: "absolute",
          inset: 0,
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          padding: `${Math.round(unit * 0.08)}px`,
          boxSizing: "border-box",
          gap: Math.round(unit * 0.032),
        }}
      >
        <div
          style={{
            fontFamily: `${CONFIG.wordmarkFont}, Archivo Black, sans-serif`,
            fontWeight: 900,
            fontSize: wordSize,
            lineHeight: 0.98,
            letterSpacing: "-0.03em",
            color: CONFIG.ink,
            textAlign: "center",
            transform: `translateY(${(1 - logoIn) * unit * 0.015}px) scale(${0.96 + 0.04 * logoIn})`,
            opacity: 0.88 + 0.12 * logoIn,
            textShadow: `0 8px 36px ${rgba(CONFIG.accent, 0.42)}`,
          }}
        >
          {CONFIG.brandName}
        </div>

        <div
          style={{
            fontFamily: `${CONFIG.bodyFont}, Inter, sans-serif`,
            fontWeight: 500,
            fontSize: tagSize,
            lineHeight: 1.24,
            letterSpacing: "0.01em",
            color: rgba(CONFIG.ink, 0.86),
            textAlign: "center",
            maxWidth: width * 0.82,
            opacity: tagIn,
            transform: `translateY(${(1 - tagIn) * unit * 0.022}px)`,
          }}
        >
          {CONFIG.tagline}
        </div>

        {CONFIG.showMark && (
          <div
            style={{
              marginTop: Math.round(unit * 0.06),
              display: "flex",
              flexDirection: "column",
              alignItems: "center",
              gap: Math.round(unit * 0.022),
              opacity: clamp(markPop * 1.4, 0, 1),
              transform: `scale(${0.65 + 0.35 * markPop}) translateY(${(1 - clamp(markPop, 0, 1.1)) * unit * 0.02}px)`,
            }}
          >
            <div
              style={{
                width: markBox,
                height: markBox,
                borderRadius: markRadius,
                background: `linear-gradient(145deg, ${accentLight} 0%, ${CONFIG.accent} 58%, ${accentDeep} 100%)`,
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
                boxShadow: `0 18px 48px ${rgba(CONFIG.accent, 0.46)}, inset 0 1.5px 0 ${rgba("#FFFFFF", 0.38)}`,
                overflow: "hidden",
              }}
            >
              {customIcon ? (
                <img src={customIcon} style={{ width: "100%", height: "100%", objectFit: "cover" }} />
              ) : (
                <svg
                  width={Math.round(markBox * 0.64)}
                  height={Math.round(markBox * 0.64)}
                  viewBox={typeof CONFIG.markViewBox === "string" ? CONFIG.markViewBox : `0 0 ${CONFIG.markViewBox} ${CONFIG.markViewBox}`}
                  preserveAspectRatio="xMidYMid meet"
                  style={{ display: "block" }}
                >
                  <path d={CONFIG.markPath} fill="#FFFFFF" style={{ fillRule: "evenodd" }} />
                </svg>
              )}
            </div>
            {CONFIG.cta ? (
              <div
                style={{
                  fontFamily: `${CONFIG.bodyFont}, Inter, sans-serif`,
                  fontWeight: 700,
                  fontSize: Math.round(clamp(unit * 0.022, 18, 28)),
                  letterSpacing: "0.08em",
                  color: rgba(CONFIG.ink, 0.78),
                  textTransform: "uppercase",
                }}
              >
                {CONFIG.cta}
              </div>
            ) : null}
          </div>
        )}
      </div>
    </div>
  );
}
