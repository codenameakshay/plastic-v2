export default function Graphic({ time, frame, fps, width, height, assets = {} }) {
  // ── CONFIG (edit only this block to adapt for any object, story, or brand) ──
  const CONFIG = {
    openingTitle: "Desk to sea",
    accent: "#C84336",
    ink: "#231F1C",
    paperCream: "#EDE6D6",
    paperAged: "#CBB692",
    paperKraft: "#B69168",
    tableTint: "#9E8464",
    fonts: {
      display: "Fraunces, Georgia, serif",
      mono: "IBM Plex Mono, Inter, sans-serif",
    },
    markPath: "", // optional SVG path for brand mark
    markViewBox: "0 0 100 100",
    event: "corner-gull", // "corner-gull" | "punched-dots" | "none"
    showHands: true,
    duration: 4.8,
    // One shared hero drawing — replace viewBox, paths, fills & construction for any subject,
    // OR set imageKey (e.g. "hero") to use a real photo/scan asset in its true aspect ratio.
    hero: {
      imageKey: "", // optional asset key for a photo/scan hero (e.g. "hero")
      imageAspect: 0, // optional height / width override if asset omits dimensions
      viewBox: "0 0 320 200",
      accentDot: { cx: 198, cy: 35, r: 5 }, // optional accent dot in hero viewBox coords; null to omit
      paths: [
        { d: "M 28 116 L 96 164 L 222 164 L 292 108 L 214 106 L 160 132 L 106 108 Z", role: "hull" },
        { d: "M 160 26 L 100 112 L 160 132 L 220 110 Z", role: "sail" },
        { d: "M 160 26 L 160 164", role: "crease" },
        { d: "M 28 116 L 106 108 L 160 164", role: "crease" },
        { d: "M 292 108 L 214 106 L 160 164", role: "crease" },
        { d: "M 160 26 L 198 35 L 160 47", role: "flag" },
      ],
      fills: [
        { d: "M 28 116 L 106 108 L 160 164 L 96 164 Z", fill: "#F0E9DA" },
        { d: "M 292 108 L 214 106 L 160 164 L 222 164 Z", fill: "#D9CBB0" },
        { d: "M 160 26 L 100 112 L 160 132 Z", fill: "#F5F0E4" },
        { d: "M 160 26 L 220 110 L 160 132 Z", fill: "#E2D5BC" },
        { d: "M 160 26 L 198 35 L 160 47 Z", fill: "accent" },
      ],
      construction: [
        "M 16 164 L 304 164",
        "M 160 12 L 160 184",
        "M 64 114 L 256 114",
      ],
    },
    markImageKey: "", // optional image asset key for brand mark (takes priority over markPath)
    deskScraps: [
      { x: -0.35, y: -0.27, w: 0.34, h: 0.28, rot: -6, tex: "parchmentMottled" },
      { x: 0.35, y: -0.25, w: 0.33, h: 0.26, rot: 5, tex: "kraftAged" },
      { x: -0.34, y: 0.28, w: 0.34, h: 0.25, rot: 4, tex: "kraft" },
      { x: 0.34, y: 0.28, w: 0.32, h: 0.25, rot: -7, tex: "cream" },
    ],
  };
  // ──────────────────────────────────────────────────────────────────────────

  const isPortrait = height > width;
  const u = Math.min(width, height);
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const easeOut = (t) => 1 - Math.pow(1 - clamp(t), 3);
  const easeInOut = (t) => {
    const x = clamp(t);
    return x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
  };
  const backOut = (t) => {
    const x = clamp(t);
    const c1 = 1.3;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(x - 1, 3) + c1 * Math.pow(x - 1, 2);
  };
  const hash = (n) => {
    const x = Math.sin(n * 127.1 + 311.7) * 43758.5453123;
    return x - Math.floor(x);
  };

  // Stop-motion clock on twos (12 positions/s) & smooth drift on ones
  const exactFps = typeof fps === "number" && fps > 0 ? fps : 24;
  const fIdx = typeof frame === "number" ? frame : Math.round(time * exactFps);
  const stepFrames = Math.max(1, Math.round(exactFps / 12));
  const stopIdx = Math.floor(fIdx / stepFrames);
  const st = (stopIdx * stepFrames) / exactFps;
  const p = st / Math.max(0.1, CONFIG.duration);
  const boil = stopIdx % 3;
  const boilDX = boil === 0 ? 0 : boil === 1 ? 0.9 : -0.8;
  const boilDY = boil === 0 ? 0 : boil === 1 ? -0.6 : 0.7;
  const wobX = Math.round((hash(stopIdx + 1.3) - 0.5) * u * 0.0022);
  const wobY = Math.round((hash(stopIdx + 7.9) - 0.5) * u * 0.0022);
  const wobR = (hash(stopIdx + 13.7) - 0.5) * 0.42;
  const flickerAlpha = Math.abs(hash(stopIdx + 29.1) - 0.5) * 0.028;
  const flickerLight = hash(stopIdx + 29.1) >= 0.5;

  // Smooth slow camera drift on ones (integer px to avoid JPEG mipmap jitter)
  const camP = easeInOut(time / Math.max(0.1, CONFIG.duration));
  const camY = Math.round(-u * 0.016 * camP);

  // Fractional timing so any duration works cleanly
  const openL = easeInOut((p - 0.12) / 0.20);
  const openR = easeInOut((p - 0.28) / 0.20);
  const drawP = clamp((p - 0.22) / 0.42);
  const titleIn = easeOut((p - 0.48) / 0.14);
  const settleTilt = 1.2 * (1 - easeOut(p / 0.14));

  // Paper dimensions (vertical top/bottom gatefold on 9:16, horizontal left/right on 16:9)
  // Portrait keeps flaps + opening title cleanly inside the phone safe zone (8%-86% W, 12%-78% H).
  const panelW = isPortrait ? width * 0.62 : width * 0.24;
  const panelH = isPortrait ? height * 0.175 : height * 0.48;
  const cx = width * 0.5;
  const cy = isPortrait ? height * 0.43 : height * 0.49;

  const angleL = -168 * openL;
  const angleR = 168 * openR;

  // Consistent hand scale (~hero length) and strict off-frame arm exits!
  const handLen = u * 0.46;
  const handLIn = easeOut((p - 0.07) / 0.07) * (1 - easeInOut((p - 0.34) / 0.12));
  const handRIn = easeOut((p - 0.23) / 0.07) * (1 - easeInOut((p - 0.50) / 0.12));

  // Exact moving edge coords for hands
  const edgeLX = isPortrait ? cx : cx - panelW * 0.5 + Math.cos((angleL * Math.PI) / 180) * panelW;
  const edgeLY = isPortrait ? cy - panelH * 0.5 + Math.cos((angleL * Math.PI) / 180) * panelH : cy - panelH * 0.5;
  const edgeRX = isPortrait ? cx : cx + panelW * 0.5 - Math.cos((angleR * Math.PI) / 180) * panelW;
  const edgeRY = isPortrait ? cy + panelH * 0.5 - Math.cos((angleR * Math.PI) / 180) * panelH : cy - panelH * 0.45;

  const parseVB = (vb, fallback = [0, 0, 100, 100]) => {
    const parts = String(vb || "").trim().split(/[\s,]+/).map(Number);
    return parts.length === 4 && parts.every((n) => Number.isFinite(n)) && parts[2] > 0 && parts[3] > 0 ? parts : fallback;
  };
  const markVB = parseVB(CONFIG.markViewBox);
  const markAspect = markVB[2] / markVB[3];

  const texUrl = (key) => (key && assets && assets[key] && assets[key].url ? assets[key].url : null);
  const texAspect = (key) => {
    const a = key && assets && assets[key];
    return a && a.width > 0 && a.height > 0 ? a.height / a.width : 0;
  };
  const heroImgKey = CONFIG.hero.imageKey || (texUrl("hero") ? "hero" : "");
  const heroImgUrl = heroImgKey ? texUrl(heroImgKey) : null;
  const heroImgAspect = CONFIG.hero.imageAspect > 0 ? CONFIG.hero.imageAspect : texAspect(heroImgKey);
  const markImgUrl = CONFIG.markImageKey ? texUrl(CONFIG.markImageKey) : null;

  // Use <img> (not CSS backgroundImage) so Plastic export always waits for texture decode!
  const renderTex = (key, fallbackColor) => {
    const url = texUrl(key);
    return url ? (
      <img src={url} style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%", objectFit: "cover", pointerEvents: "none" }} />
    ) : (
      <div style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%", backgroundColor: fallbackColor, pointerEvents: "none" }} />
    );
  };

  // Extra paper life: corner-folded origami gull lifting from upper-right scrap!
  const gullP = easeInOut((p - 0.46) / 0.44);
  const gullX = width * (0.72 - 0.46 * gullP);
  const gullY = height * (0.24 - 0.11 * Math.sin(gullP * Math.PI));
  const gullFlap = stopIdx % 2 === 0 ? -12 : 10;

  // A long title first gets smaller, down to 0.7 of its size, then wraps inside the strip
  const titleBase = Math.max(30, Math.round(u * 0.056));
  const titleRoom = width * (isPortrait ? 0.78 : 0.88) - u * 0.076 - (markImgUrl || CONFIG.markPath ? titleBase * 0.8 * (markImgUrl ? 1.5 : markAspect) + u * 0.014 : 0);
  const titleFit = titleRoom / Math.max(1, String(CONFIG.openingTitle).length * titleBase * 0.54);
  const titleSize = Math.round(titleBase * clamp(titleFit, 0.7, 1));
  const titleWraps = titleFit < 0.7;
  const handLUrl = texUrl("hA_slide");
  const handRUrl = texUrl("hA_corner");

  return (
    <div style={{ position: "relative", width, height, overflow: "hidden", background: CONFIG.tableTint }}>
      {/* Unscaled real overhead oak table locked at 0,0 (no negative inset edge bars) */}
      <div style={{ position: "absolute", left: 0, top: 0, width, height, backgroundColor: CONFIG.tableTint, overflow: "hidden" }}>
        {renderTex("table", CONFIG.tableTint)}
      </div>
      <div style={{ position: "absolute", inset: 0, transform: `translate(0, ${camY}px)` }}>
        {/* Aged parchment desk mat */}
        <div
          style={{
            position: "absolute",
            left: width * 0.04,
            top: height * 0.05,
            width: width * 0.92,
            height: height * 0.90,
            backgroundColor: CONFIG.paperAged,
            overflow: "hidden",
            opacity: 0.88,
            transform: "rotate(-0.6deg)",
            boxShadow: "0 18px 42px rgba(28,18,8,0.28)",
          }}
        >
          {renderTex("parchment", CONFIG.paperAged)}
        </div>

        {/* Layered scraps (zero clutter text) */}
        {CONFIG.deskScraps.map((s, idx) => (
          <div
            key={`scrap-${idx}`}
            style={{
              position: "absolute",
              left: cx + s.x * width - (s.w * width) / 2,
              top: cy + s.y * height - (s.h * height) / 2,
              width: s.w * width,
              height: s.h * height,
              backgroundColor: CONFIG.paperAged,
              overflow: "hidden",
              transform: `rotate(${s.rot}deg)`,
              boxShadow: "10px 14px 26px rgba(32,20,10,0.30), inset 0 0 0 1px rgba(255,248,230,0.32)",
            }}
          >
            {renderTex(s.tex, CONFIG.paperAged)}
          </div>
        ))}

        {/* Folded origami guide lines etched faintly on mat */}
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0, opacity: 0.20, pointerEvents: "none" }}>
          <circle cx={cx} cy={cy} r={u * 0.34} fill="none" stroke={CONFIG.ink} style={{ strokeWidth: 1.4, strokeDasharray: "10 8" }} />
          <line x1={width * 0.08} y1={cy} x2={width * 0.92} y2={cy} stroke={CONFIG.ink} style={{ strokeWidth: 1.2, strokeDasharray: "6 8" }} />
        </svg>

        {/* ── 3-PANEL GATEFOLD (left/right on 16:9, top/bottom on 9:16!) ── */}
        <div
          style={{
            position: "absolute",
            inset: 0,
            transform: `translate(${wobX}px, ${wobY}px) rotate(${wobR + settleTilt}deg)`,
            transformOrigin: `${cx}px ${cy}px`,
            perspective: `${Math.round(u * 1.9)}px`,
          }}
        >
          {/* Soft shadow under card */}
          <div
            style={{
              position: "absolute",
              left: isPortrait ? cx - panelW * 0.5 + 14 : cx - panelW * (0.5 + 0.92 * openL) + 14,
              top: isPortrait ? cy - panelH * (0.5 + 0.92 * openL) + 18 : cy - panelH * 0.5 + 18,
              width: isPortrait ? panelW : panelW * (1 + 0.92 * openL + 0.92 * openR),
              height: isPortrait ? panelH * (1 + 0.92 * openL + 0.92 * openR) : panelH,
              background: "rgba(28, 18, 8, 0.26)",
              boxShadow: "0 0 26px 14px rgba(28, 18, 8, 0.24)",
            }}
          />

          {/* Center cream panel holding the boiling pencil hero */}
          <div
            style={{
              position: "absolute",
              left: cx - panelW * 0.5,
              top: cy - panelH * 0.5,
              width: panelW,
              height: panelH,
              backgroundColor: CONFIG.paperCream,
              boxShadow: "0 4px 10px rgba(30,20,10,0.22), inset 0 0 0 1px rgba(255,252,244,0.7)",
              overflow: "hidden",
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              padding: u * 0.03,
            }}
          >
            {renderTex("cream", CONFIG.paperCream)}
            <div style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%", background: isPortrait ? "linear-gradient(180deg, rgba(60,42,22,0.14), transparent 14%, transparent 86%, rgba(60,42,22,0.14))" : "linear-gradient(90deg, rgba(60,42,22,0.14), transparent 14%, transparent 86%, rgba(60,42,22,0.14))" }} />
            {heroImgUrl ? (
              <div style={{ position: "relative", width: "86%", height: "80%", display: "flex", alignItems: "center", justifyContent: "center", transform: `translate(${boilDX}px, ${boilDY}px)` }}>
                <img
                  src={heroImgUrl}
                  style={{
                    maxWidth: "100%",
                    maxHeight: "100%",
                    width: heroImgAspect > 1 ? "auto" : "100%",
                    height: heroImgAspect > 1 ? "100%" : "auto",
                    objectFit: "contain",
                    opacity: 0.72 + 0.28 * drawP,
                    pointerEvents: "none",
                  }}
                />
              </div>
            ) : (
              <svg width="92%" height="78%" viewBox={CONFIG.hero.viewBox} style={{ position: "relative", overflow: "visible" }}>
                {(CONFIG.hero.construction || []).map((d, idx) => (
                  <path key={`con-${idx}`} d={d} fill="none" stroke={CONFIG.ink} style={{ strokeWidth: 1.0, strokeDasharray: "6 6", opacity: 0.24 * Math.min(1, drawP * 2) }} />
                ))}
                {CONFIG.hero.paths.map((pt, idx) => {
                  const segP = clamp((drawP * 1.4 - idx * 0.14) / 0.65);
                  return (
                    <g key={`p-${idx}`} transform={`translate(${boilDX}, ${boilDY})`}>
                      <path
                        d={pt.d}
                        pathLength={1}
                        fill="none"
                        stroke={`color-mix(in srgb, ${CONFIG.ink} 84%, ${CONFIG.paperAged})`}
                        style={{
                          strokeWidth: pt.role === "hull" || pt.role === "sail" ? 2.8 : 1.6,
                          strokeLinecap: "round",
                          strokeLinejoin: "round",
                          strokeDasharray: "1",
                          strokeDashoffset: `${(1 - segP).toFixed(4)}`,
                        }}
                      />
                    </g>
                  );
                })}
                {CONFIG.hero.accentDot ? (
                  <circle cx={CONFIG.hero.accentDot.cx} cy={CONFIG.hero.accentDot.cy} r={CONFIG.hero.accentDot.r} fill={CONFIG.accent} opacity={clamp((drawP - 0.7) / 0.3)} />
                ) : null}
              </svg>
            )}
          </div>

          {/* Flap 1: swings left on 16:9, swings UP on 9:16 */}
          <div
            style={{
              position: "absolute",
              left: cx - panelW * 0.5,
              top: cy - panelH * 0.5,
              width: panelW,
              height: panelH,
              transformOrigin: isPortrait ? "50% 0%" : "0% 50%",
              transform: isPortrait ? `translateZ(2px) rotateX(${-angleL}deg)` : `translateZ(2px) rotateY(${angleL}deg)`,
            }}
          >
            <div style={{ position: "absolute", inset: 0, backgroundColor: CONFIG.paperKraft, overflow: "hidden", boxShadow: "inset -2px 0 0 rgba(255,248,232,0.55)" }}>
              {renderTex("kraft", CONFIG.paperKraft)}
              <svg width="100%" height="100%" viewBox="0 0 240 300" style={{ position: "relative", opacity: 0.36 }}>
                <path d="M 24 180 Q 84 148 144 180 T 236 176" fill="none" stroke={CONFIG.ink} style={{ strokeWidth: 1.8, strokeDasharray: "6 5" }} />
              </svg>
            </div>
          </div>

          {/* Flap 2: swings right on 16:9, swings DOWN on 9:16 */}
          <div
            style={{
              position: "absolute",
              left: cx - panelW * 0.5,
              top: cy - panelH * 0.5,
              width: panelW,
              height: panelH,
              transformOrigin: isPortrait ? "50% 100%" : "100% 50%",
              transform: isPortrait ? `translateZ(3px) rotateX(${-angleR}deg)` : `translateZ(3px) rotateY(${angleR}deg)`,
            }}
          >
            <div style={{ position: "absolute", inset: 0, backgroundColor: CONFIG.paperAged, overflow: "hidden", boxShadow: "inset 2px 0 0 rgba(255,248,232,0.55)" }}>
              {renderTex("kraftAged", CONFIG.paperAged)}
              <svg width="100%" height="100%" viewBox="0 0 240 300" style={{ position: "relative", opacity: 0.32 }}>
                <circle cx={120} cy={150} r={42} fill="none" stroke={CONFIG.ink} style={{ strokeWidth: 1.5, strokeDasharray: "5 5" }} />
              </svg>
            </div>
          </div>

          {/* Extra paper event: folded corner gull flapping gently across the upper desk */}
          {CONFIG.event === "corner-gull" && gullP > 0.01 ? (
            <div
              style={{
                position: "absolute",
                left: gullX,
                top: gullY,
                width: u * 0.11,
                height: u * 0.07,
                transform: `rotate(${-6 + wobR}deg)`,
                opacity: clamp(gullP * 3) * (1 - clamp((gullP - 0.85) / 0.15)),
                pointerEvents: "none",
              }}
            >
              <svg width="100%" height="100%" viewBox="0 0 120 70" style={{ overflow: "visible" }}>
                <polygon points={`60,42 12,${26 + gullFlap} 50,30`} fill="#F4EEE1" stroke={CONFIG.ink} style={{ strokeWidth: 2, strokeLinejoin: "round" }} />
                <polygon points={`60,42 108,${22 + gullFlap * 0.8} 70,30`} fill="#E2D5BC" stroke={CONFIG.ink} style={{ strokeWidth: 2, strokeLinejoin: "round" }} />
                <polygon points="48,38 72,38 60,48" fill={CONFIG.accent} opacity={0.85} />
              </svg>
            </div>
          ) : null}
          {CONFIG.event === "punched-dots" ? (
            <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
              {[0, 1, 2, 3, 4].map((i) => {
                const dp = clamp((p - 0.35 - i * 0.06) / 0.12);
                return <circle key={`pd-${i}`} cx={cx + (i - 2) * u * 0.08} cy={cy - panelH * 0.62 - dp * u * 0.04} r={u * 0.008 * dp} fill={CONFIG.accent} opacity={0.85 * dp} />;
              })}
            </svg>
          ) : null}

          {/* Opening title strip (ONE title at start, kept inside 9:16 safe zone) */}
          <div
            style={{
              position: "absolute",
              left: "50%",
              top: isPortrait ? cy + panelH * 1.5 + u * 0.025 : cy + panelH * 0.5 + u * 0.055,
              transform: `translate(-50%, ${(1 - titleIn) * u * 0.035}px) rotate(-0.8deg)`,
              opacity: titleIn,
              padding: `${u * 0.014}px ${u * 0.038}px`,
              backgroundColor: CONFIG.paperCream,
              overflow: "hidden",
              boxShadow: "6px 10px 18px rgba(32,20,10,0.28), inset 0 0 0 1px rgba(255,252,244,0.85)",
              borderBottom: `3px solid ${CONFIG.accent}`,
              whiteSpace: titleWraps ? "normal" : "nowrap",
              width: "max-content",
              textAlign: "center",
              boxSizing: "border-box",
              maxWidth: isPortrait ? "78%" : "88%",
            }}
          >
            {renderTex("creamCrisp", CONFIG.paperCream)}
            {markImgUrl ? (
              <img src={markImgUrl} style={{ position: "relative", height: titleSize * 0.78, width: "auto", objectFit: "contain", verticalAlign: "middle", marginRight: u * 0.014 }} />
            ) : CONFIG.markPath ? (
              <svg width={Math.max(12, Math.round(titleSize * 0.7 * markAspect))} height={titleSize * 0.7} viewBox={CONFIG.markViewBox} style={{ position: "relative", verticalAlign: "middle", marginRight: u * 0.014 }}>
                <path d={CONFIG.markPath} fill={CONFIG.accent} />
              </svg>
            ) : null}
            <span style={{ position: "relative", fontFamily: CONFIG.fonts.display, fontWeight: 600, fontSize: titleSize, color: CONFIG.ink, letterSpacing: "-0.02em" }}>
              {CONFIG.openingTitle}
            </span>
          </div>
        </div>

        {/* ── HANDS: realistic consistent scale, arms ALWAYS extend past frame border ── */}
        {CONFIG.showHands && handLUrl && handLIn > 0.02 ? (
          <img
            src={handLUrl}
            style={{
              position: "absolute",
              left: isPortrait ? cx - handLen * 0.34 : edgeLX - handLen * 0.28,
              top: isPortrait
                ? Math.min(-6, edgeLY - handLen * 0.88 - (1 - handLIn) * u * 0.22)
                : Math.min(-handLen * 0.06, cy - panelH * 0.5 - handLen * 0.62 - (1 - handLIn) * u * 0.28),
              width: handLen * 0.54,
              height: handLen * 1.04,
              objectFit: "contain",
              transform: `rotate(${isPortrait ? -2 : -5 + wobR * 1.2}deg)`,
              pointerEvents: "none",
            }}
          />
        ) : null}

        {CONFIG.showHands && handRUrl && handRIn > 0.02 ? (
          <img
            src={handRUrl}
            style={{
              position: "absolute",
              left: isPortrait ? cx + u * 0.08 : edgeRX - handLen * 0.30 + (1 - handRIn) * u * 0.34,
              top: isPortrait ? edgeRY - handLen * 0.14 + (1 - handRIn) * u * 0.34 : Math.max(-handLen * 0.10, edgeRY - handLen * 0.56),
              width: handLen * 0.92,
              height: handLen * 0.92,
              objectFit: "contain",
              transform: `rotate(${isPortrait ? 18 : 6 - wobR * 1.2}deg)`,
              pointerEvents: "none",
            }}
          />
        ) : null}
      </div>

      {/* Overhead lamp micro-flicker & warm vignette */}
      <div style={{ position: "absolute", inset: 0, background: flickerLight ? `rgba(255,248,228,${flickerAlpha.toFixed(4)})` : `rgba(28,18,8,${flickerAlpha.toFixed(4)})`, pointerEvents: "none" }} />
      <div style={{ position: "absolute", inset: 0, background: "radial-gradient(ellipse at 32% 26%, rgba(255,248,228,0.08) 0%, transparent 56%, rgba(36,22,10,0.34) 100%)", pointerEvents: "none" }} />
    </div>
  );
}
