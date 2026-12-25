// size: 1920x1080 (16:9) or 1080x1920 (9:16 — safe band 8%..86% width, 12%..78% height)
// Noise-to-calm — Closing Pill-to-Mark Morph End Card (AT MOST 2.0 s — default 1.90 s!).
// The last calm label contracts smoothly into the rounded icon tile while CONFIG.markPath (using CONFIG.markViewBox) OR assets.mark emerges straight from its center.
// Edit CONFIG only. Template defaults below are video-editor example content.

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    name: "Plastic",
    tagline: "Cut the silence. Keep the story.",
    lastLabel: "one clean story",
    pillColor: "#EFA97E",
    footnote: "", // keep empty unless user supplies a credit/note; never invent web addresses
    accent: "#E05A33",
    // Pass any SVG path + its real viewBox (e.g. "0 0 1024 1024"), OR bind a raster PNG via assets.mark (recommended for app icons; plastic media add cannot generate posters for .svg files)
    markPath:
      "M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z",
    markViewBox: "0 0 100 100",
    bgTop: "#FBF8EC",
    bgMid: "#F8F3DA",
    bgBottom: "#F4E9BB",
    ink: "#23211E",
    // Single family name OR full CSS font stack (e.g. "BrandFont, Inter, sans-serif")
    wordmarkFont: "Space Grotesk",
    taglineFont: "Newsreader",
    morphStart: 0.08,
    morphEnd: 0.78,
    textInStart: 0.62,
    textInEnd: 1.12,
    duration: 1.90,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const lerp = (a, b, t) => a + (b - a) * t;
  const easeInOutCubic = (x) => {
    const t = clamp(x, 0, 1);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x, 0, 1), 3);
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

  const unit = Math.min(width, height);
  const isPortrait = height > width;

  // Match reel-column.tsx calm-flip geometry inside 9:16 safe band (8%..86% W)
  const centerX = isPortrait ? width * 0.47 : width * 0.50;
  const startW = Math.round(isPortrait ? width * 0.78 : unit * 0.88);
  const startH = Math.round(isPortrait ? unit * 0.165 : unit * 0.148);
  const startR = Math.round(startH * 0.19);

  const tileSize = Math.round(isPortrait ? unit * 0.25 : unit * 0.215);
  const tileR = Math.round(tileSize * 0.22);

  const morphU = easeInOutCubic((time - C.morphStart) / Math.max(0.1, C.morphEnd - C.morphStart));
  const curW = lerp(startW, tileSize, morphU);
  const curH = lerp(startH, tileSize, morphU);
  const curR = lerp(startR, tileR, morphU);
  const curCenterY = lerp(height * 0.50, height * (isPortrait ? 0.44 : 0.40), morphU);

  const labelOp = 1 - clamp((morphU - 0.04) / 0.36, 0, 1);
  const markOp = clamp((morphU - 0.36) / 0.42, 0, 1);
  const markScale = lerp(0.55, 1.0, easeOutCubic(markOp));

  const tileBg = mixHex(C.pillColor, "#FAF7EB", morphU);
  const textIn = easeOutCubic((time - C.textInStart) / Math.max(0.1, C.textInEnd - C.textInStart));

  const safeW = isPortrait ? width * 0.78 : width * 0.82;
  const nameRaw = Math.round(isPortrait ? unit * 0.105 : unit * 0.088);
  const nameFit = safeW / Math.max(1, C.name.length * 0.60);
  const nameSize = Math.round(Math.min(nameRaw, nameFit));
  const tagRaw = Math.round(isPortrait ? unit * 0.052 : unit * 0.048);
  const tagSize = Math.round(Math.min(tagRaw, safeW / Math.max(1, C.tagline.length * 0.48)));

  const bgTop = mixHex(C.accent, C.bgTop, 0.97);
  const bgMid = mixHex(C.accent, C.bgMid, 0.96);
  const bgBottom = mixHex(C.accent, C.bgBottom, 0.93);
  const labelSize = Math.round(Math.min(startH * 0.36, (startW - startH * 1.4) / Math.max(1, C.lastLabel.length * 0.58)));
  const markSize = Math.round(tileSize * 0.62);
  const customLogo = assets && assets.mark ? assets.mark : null;

  return (
    <div style={{ width, height, position: "relative", overflow: "hidden", background: `linear-gradient(180deg, ${bgTop} 0%, ${bgMid} 52%, ${bgBottom} 100%)` }}>
      <div
        style={{
          ...A,
          left: Math.round(centerX),
          top: `${((curCenterY / height) * 100).toFixed(1)}%`,
          width: unit * 0.96,
          height: unit * 0.96,
          borderRadius: "50%",
          transform: "translate(-50%, -50%)",
          background: `radial-gradient(circle, ${mixHex(C.accent, "#FFFDF5", 0.86)}55 0%, transparent 62%)`,
        }}
      />

      <div
        style={{
          ...A,
          left: Math.round(centerX - curW / 2),
          top: Math.round(curCenterY - curH / 2),
          width: Math.round(curW),
          height: Math.round(curH),
          borderRadius: Math.round(curR),
          background: tileBg,
          border: `2px solid rgba(255,255,255,${(0.75 + 0.15 * morphU).toFixed(2)})`,
          boxShadow: `0 18px 46px ${mixHex(C.accent, "#3A2C1E", 0.78)}26, 0 2px 10px rgba(0,0,0,0.06), inset 0 2px 0 rgba(255,255,255,0.85)`,
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          overflow: "hidden",
        }}
      >
        {labelOp > 0.01 && (
          <div style={{ ...A, fontFamily: fontStack(C.wordmarkFont), fontWeight: 600, fontSize: labelSize, letterSpacing: "-0.015em", color: "#241E18", whiteSpace: "nowrap", opacity: labelOp, transform: `scale(${lerp(1.0, 0.65, morphU).toFixed(3)})` }}>
            {C.lastLabel}
          </div>
        )}
        {markOp > 0.01 && (
          <div style={{ display: "flex", alignItems: "center", justifyContent: "center", opacity: markOp, transform: `scale(${markScale.toFixed(3)})` }}>
            {customLogo && customLogo.url ? (
              <img src={customLogo.url} style={{ width: markSize, height: markSize, objectFit: "contain", display: "block" }} />
            ) : (
              <svg width={markSize} height={markSize} viewBox={C.markViewBox || "0 0 100 100"} style={{ display: "block" }}>
                <path d={C.markPath} fill={C.accent} style={{ fillRule: "evenodd" }} />
              </svg>
            )}
          </div>
        )}
      </div>

      <div
        style={{
          ...A,
          left: isPortrait ? Math.round(width * 0.08) : 0,
          width: isPortrait ? Math.round(width * 0.78) : width,
          top: Math.round(curCenterY + tileSize * 0.5 + unit * 0.04),
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          gap: Math.round(unit * 0.018),
          opacity: textIn,
          transform: `translateY(${((1 - textIn) * 16).toFixed(1)}px)`,
        }}
      >
        <div style={{ fontFamily: fontStack(C.wordmarkFont), fontWeight: 700, fontSize: nameSize, lineHeight: 1.04, letterSpacing: "-0.025em", color: C.ink, textAlign: "center", whiteSpace: "nowrap" }}>
          {C.name}
        </div>
        <div style={{ fontFamily: fontStack(C.taglineFont), fontWeight: 400, fontSize: tagSize, lineHeight: 1.24, color: mixHex("#6E655A", C.ink, 0.48), textAlign: "center", maxWidth: safeW }}>
          {C.tagline}
        </div>
      </div>

      {C.footnote && (
        <div
          style={{
            ...A,
            bottom: isPortrait ? Math.round(height * 0.22) : Math.round(height * 0.05),
            left: isPortrait ? Math.round(width * 0.08) : 0,
            width: isPortrait ? Math.round(width * 0.78) : width,
            textAlign: "center",
            fontFamily: fontStack("Inter"),
            fontSize: Math.round(unit * 0.022),
            color: mixHex("#8B8175", C.ink, 0.35),
            opacity: textIn,
          }}
        >
          {C.footnote}
        </div>
      )}
    </div>
  );
}
