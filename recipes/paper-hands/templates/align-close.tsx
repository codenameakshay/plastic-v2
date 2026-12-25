export default function Graphic({ time, frame, fps, width, height, assets = {} }) {
  // ── CONFIG (edit only this block to adapt for any object, story, or brand) ──
  const CONFIG = {
    closingTitle: "Home by paper",
    accent: "#C84336",
    ink: "#231F1C",
    paperCream: "#EDE6D6",
    paperAged: "#CBB692",
    tableTint: "#9E8464",
    fonts: {
      display: "Fraunces, Georgia, serif",
      mono: "IBM Plex Mono, Inter, sans-serif",
    },
    markPath: "", // optional SVG path for brand mark
    markViewBox: "0 0 100 100",
    markImageKey: "", // optional image asset key for brand mark (takes priority over markPath)
    showHands: true,
    duration: 3.6,
    // 6 journey tiles in route order — hero travels across and STOPS inside the last tile!
    // Each tile accepts imageKey (photo/scan crop), motifPaths + motifViewBox, or a preset motif.
    tiles: [
      { tex: "parchmentMottled", bg: "#CBB692", fromX: -0.45, fromY: -0.35, rot: -12, motif: "compass" },
      { tex: "cream", bg: "#EDE6D6", fromX: 0.0, fromY: -0.48, rot: 9, motif: "stream" },
      { tex: "kraftCrumple", bg: "#B69168", fromX: 0.45, fromY: -0.35, rot: 11, motif: "ridge" },
      { tex: "blueSea", bg: "#3B6B82", fromX: -0.45, fromY: 0.35, rot: 9, motif: "coast" },
      { tex: "blueBp", bg: "#2F568D", fromX: 0.0, fromY: 0.48, rot: -8, motif: "plan" },
      { tex: "creamCrisp", bg: "#E3E5DA", fromX: 0.45, fromY: 0.35, rot: -11, motif: "home" },
    ],
    hero: {
      imageKey: "", // optional asset key for a photo/scan hero (e.g. "hero")
      imageAspect: 0, // optional height / width override if asset omits dimensions
      viewBox: "0 0 320 200",
      paths: [
        { d: "M 28 116 L 96 164 L 222 164 L 292 108 L 214 106 L 160 132 L 106 108 Z", role: "hull" },
        { d: "M 160 26 L 100 112 L 160 132 L 220 110 Z", role: "sail" },
        { d: "M 160 26 L 160 164", role: "crease" },
        { d: "M 28 116 L 106 108 L 160 164", role: "crease" },
        { d: "M 292 108 L 214 106 L 160 164", role: "crease" },
        { d: "M 160 26 L 198 35 L 160 47", role: "flag" },
      ],
      fills: [
        { d: "M 28 116 L 106 108 L 160 164 L 96 164 Z", fill: "#F2EBDD" },
        { d: "M 292 108 L 214 106 L 160 164 L 222 164 Z", fill: "#D9CCB3" },
        { d: "M 160 26 L 100 112 L 160 132 Z", fill: "#F7F2E8" },
        { d: "M 160 26 L 220 110 L 160 132 Z", fill: "#E1D2B8" },
        { d: "M 160 26 L 198 35 L 160 47 Z", fill: "accent" },
      ],
    },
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
    const c1 = 1.15;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(x - 1, 3) + c1 * Math.pow(x - 1, 2);
  };
  const hash = (n) => {
    const x = Math.sin(n * 127.1 + 311.7) * 43758.5453123;
    return x - Math.floor(x);
  };

  // Stop-motion clock on twos (12 positions/s) & camera on ones
  const exactFps = typeof fps === "number" && fps > 0 ? fps : 24;
  const fIdx = typeof frame === "number" ? frame : Math.round(time * exactFps);
  const stepFrames = Math.max(1, Math.round(exactFps / 12));
  const stopIdx = Math.floor(fIdx / stepFrames);
  const st = (stopIdx * stepFrames) / exactFps;
  const p = clamp(st / Math.max(0.1, CONFIG.duration));
  const boil = stopIdx % 3;
  const boilDX = boil === 0 ? 0 : boil === 1 ? 0.7 : -0.6;
  const boilDY = boil === 0 ? 0 : boil === 1 ? -0.5 : 0.6;
  const wobX = Math.round((hash(stopIdx + 6.3) - 0.5) * u * 0.0018);
  const wobY = Math.round((hash(stopIdx + 12.1) - 0.5) * u * 0.0018);
  const wobR = (hash(stopIdx + 23.9) - 0.5) * 0.35;
  const flickerAlpha = Math.abs(hash(stopIdx + 43.7) - 0.5) * 0.026;
  const flickerLight = hash(stopIdx + 43.7) >= 0.5;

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
  // Use <img> (not CSS backgroundImage) so Plastic export always waits for texture decode!
  const renderTex = (key, fallbackColor) => {
    const url = texUrl(key);
    return url ? (
      <img src={url} style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%", objectFit: "cover", pointerEvents: "none" }} />
    ) : (
      <div style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%", backgroundColor: fallbackColor, pointerEvents: "none" }} />
    );
  };

  // 3x2 grid on 16:9, 2x3 grid on 9:16 (kept inside phone safe zone: 8%-86% W, 12%-78% H)
  const cols = isPortrait ? 2 : 3;
  const rows = isPortrait ? 3 : 2;
  const gridW = isPortrait ? width * 0.74 : width * 0.74;
  const gridH = isPortrait ? height * 0.52 : height * 0.56;
  const gap = u * 0.016;
  const tileW = (gridW - gap * (cols - 1)) / cols;
  const tileH = (gridH - gap * (rows - 1)) / rows;
  const startX = isPortrait ? width * 0.095 : (width - gridW) / 2;
  const startY = isPortrait ? height * 0.145 : (height - gridH) / 2 - height * 0.04;

  // Target center inside the LAST tile (home = index tiles.length - 1, bottom-right)
  const lastC = (CONFIG.tiles.length - 1) % cols;
  const lastR = Math.floor((CONFIG.tiles.length - 1) / cols);
  const homeX = startX + lastC * (tileW + gap) + tileW * 0.44;
  const homeY = startY + lastR * (tileH + gap) + tileH * 0.60;

  // Hero enters and glides cleanly INTO the final tile, stopping there!
  const sailP = easeOut((p - 0.24) / 0.34);
  const boatX = isPortrait ? startX + tileW * 0.5 + (homeX - (startX + tileW * 0.5)) * sailP : startX + tileW * 0.45 + (homeX - (startX + tileW * 0.45)) * sailP;
  const boatY = isPortrait ? startY + tileH * 0.5 + (homeY - (startY + tileH * 0.5)) * sailP : homeY - Math.sin(sailP * Math.PI) * u * 0.05;

  const heroVB = parseVB(CONFIG.hero.viewBox, [0, 0, 320, 200]);
  const heroImgKey = CONFIG.hero.imageKey || (texUrl("hero") ? "hero" : "");
  const heroImgUrl = heroImgKey ? texUrl(heroImgKey) : null;
  const markImgUrl = CONFIG.markImageKey ? texUrl(CONFIG.markImageKey) : null;
  const heroAspect = heroImgUrl
    ? (CONFIG.hero.imageAspect > 0 ? CONFIG.hero.imageAspect : (texAspect(heroImgKey) || heroVB[3] / heroVB[2]))
    : heroVB[3] / heroVB[2];
  const maxHeroW = Math.min(tileW * 0.64, u * 0.28);
  const maxHeroH = tileH * 0.72;
  const heroW = heroAspect > maxHeroH / maxHeroW ? maxHeroH / heroAspect : maxHeroW;
  const heroH = heroW * heroAspect;

  // ONE clean stamped title strip held calmly <= 2 s
  const stampIn = backOut((p - 0.46) / 0.14);
  const handOut = easeInOut((p - 0.28) / 0.16);
  // A long title first gets smaller, down to 0.7 of its size, then wraps inside the strip
  const titleBase = Math.max(28, Math.round(u * 0.058));
  const titleRoom = width * (isPortrait ? 0.76 : 0.88) - u * 0.092 - (markImgUrl || CONFIG.markPath ? titleBase * 0.8 * (markImgUrl ? 1.5 : markAspect) + u * 0.014 : 0);
  const titleFit = titleRoom / Math.max(1, String(CONFIG.closingTitle).length * titleBase * 0.54);
  const titleSize = Math.round(titleBase * clamp(titleFit, 0.7, 1));
  const titleWraps = titleFit < 0.7;
  const handA = texUrl("hA_slide");
  const handSize = u * 0.42;

  return (
    <div style={{ position: "relative", width, height, overflow: "hidden", background: CONFIG.tableTint }}>
      <div style={{ position: "absolute", left: 0, top: 0, width, height, backgroundColor: CONFIG.tableTint, overflow: "hidden" }}>
        {renderTex("table", CONFIG.tableTint)}
      </div>
      <div
        style={{
          position: "absolute",
          left: width * 0.04,
          top: height * 0.05,
          width: width * 0.92,
          height: height * 0.90,
          backgroundColor: CONFIG.paperAged,
          overflow: "hidden",
          opacity: 0.85,
          transform: "rotate(-0.6deg)",
          boxShadow: "0 18px 42px rgba(28,18,8,0.28)",
        }}
      >
        {renderTex("parchment", CONFIG.paperAged)}
      </div>

      {/* 6 Journey Tiles sliding inward on twos (vertical emphasis on 9:16!) — ZERO tile numbers/words */}
      {CONFIG.tiles.map((tile, idx) => {
        const c = idx % cols;
        const r = Math.floor(idx / cols);
        const delay = idx * 0.035;
        const tp = backOut((p - delay) / 0.28);
        const fx = isPortrait ? tile.fromX * 0.4 : tile.fromX;
        const fy = isPortrait ? tile.fromY * 1.25 : tile.fromY;
        const tx = startX + c * (tileW + gap) + (1 - tp) * fx * width + wobX * 0.5;
        const ty = startY + r * (tileH + gap) + (1 - tp) * fy * height + wobY * 0.5;
        const rot = (1 - tp) * tile.rot + (idx % 2 === 0 ? -0.45 : 0.45) + wobR * 0.35;
        const isDark = tile.tex === "blueBp" || tile.tex === "blueSea";
        return (
          <div
            key={`tile-${idx}`}
            style={{
              position: "absolute",
              left: tx,
              top: ty,
              width: tileW,
              height: tileH,
              backgroundColor: tile.bg,
              transform: `rotate(${rot}deg)`,
              boxShadow: "8px 12px 24px rgba(28,18,8,0.34), inset 0 0 0 2px rgba(255,252,244,0.68)",
              overflow: "hidden",
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
            }}
          >
            {tile.imageKey && texUrl(tile.imageKey) ? (
              <img src={texUrl(tile.imageKey)} style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%", objectFit: "cover", pointerEvents: "none" }} />
            ) : (
              <>
                {renderTex(tile.tex, tile.bg)}
                {tile.motifPaths && tile.motifPaths.length ? (
                  <svg width="80%" height="74%" viewBox={tile.motifViewBox || "0 0 180 110"} style={{ position: "relative", opacity: isDark ? 0.66 : 0.52 }}>
                    {tile.motifPaths.map((mp, mIdx) => (
                      <path
                        key={`mp-${mIdx}`}
                        d={mp.d}
                        fill={mp.fill === "accent" ? CONFIG.accent : mp.fill || "none"}
                        stroke={mp.stroke === "accent" ? CONFIG.accent : mp.stroke || (isDark ? "#F4F8FC" : CONFIG.ink)}
                        style={{ strokeWidth: mp.strokeWidth || 2.8, strokeLinecap: "round", strokeLinejoin: "round", strokeDasharray: mp.dash || "none" }}
                      />
                    ))}
                  </svg>
                ) : tile.motif ? (
                  <svg width="80%" height="74%" viewBox="0 0 180 110" style={{ position: "relative", opacity: isDark ? 0.58 : 0.42 }}>
                    {tile.motif === "compass" ? (
                      <>
                        <circle cx={90} cy={55} r={32} fill="none" stroke={CONFIG.ink} style={{ strokeWidth: 2, strokeDasharray: "6 5" }} />
                        <line x1={46} y1={55} x2={134} y2={55} stroke={CONFIG.ink} style={{ strokeWidth: 1.8 }} />
                        <line x1={90} y1={14} x2={90} y2={96} stroke={CONFIG.ink} style={{ strokeWidth: 1.8 }} />
                      </>
                    ) : null}
                    {tile.motif === "stream" ? (
                      <path d="M 8 66 Q 48 34 90 66 T 172 56" fill="none" stroke={CONFIG.ink} style={{ strokeWidth: 3.2, strokeLinecap: "round" }} />
                    ) : null}
                    {tile.motif === "ridge" ? (
                      <polyline points="8,88 92,20 172,88" fill="none" stroke={CONFIG.ink} style={{ strokeWidth: 3.2, strokeLinejoin: "round" }} />
                    ) : null}
                    {tile.motif === "coast" ? (
                      <polyline points="4,56 32,38 58,60 86,34 114,58 142,36 176,54" fill="none" stroke="#F4F8FC" style={{ strokeWidth: 3.2, strokeLinejoin: "round" }} />
                    ) : null}
                    {tile.motif === "plan" ? (
                      <>
                        <line x1={12} y1={34} x2={168} y2={34} stroke="#F4F8FC" style={{ strokeWidth: 1.4, strokeDasharray: "6 6" }} />
                        <path d="M 16 74 Q 90 26 164 62" fill="none" stroke="#F4F8FC" style={{ strokeWidth: 3.0, strokeDasharray: "10 8" }} />
                      </>
                    ) : null}
                    {tile.motif === "home" ? (
                      <g transform="translate(36, 0)" opacity={0.95}>
                        <polygon points="82,92 86,40 98,40 102,92" fill="#F4EFE4" stroke={CONFIG.ink} style={{ strokeWidth: 2.6 }} />
                        <polygon points="80,40 92,22 104,40" fill={CONFIG.accent} stroke={CONFIG.ink} style={{ strokeWidth: 2 }} />
                      </g>
                    ) : null}
                  </svg>
                ) : null}
              </>
            )}
          </div>
        );
      })}

      {/* Settling celebratory punched dots around the home tile */}
      {sailP > 0.72 ? (
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
          {[0, 1, 2, 3, 4].map((i) => {
            const dp = clamp((p - 0.50 - i * 0.04) / 0.14);
            return (
              <circle
                key={`hd-${i}`}
                cx={homeX + (i - 2) * u * 0.055}
                cy={homeY - heroH * 0.72 - Math.sin(dp * Math.PI) * u * 0.04}
                r={u * 0.008 * dp}
                fill={i % 2 === 0 ? CONFIG.accent : CONFIG.ink}
                opacity={0.75 * dp}
              />
            );
          })}
        </svg>
      ) : null}

      {/* Hero travels across mosaic and STOPS cleanly inside the LAST tile (home) */}
      <div
        style={{
          position: "absolute",
          left: boatX - heroW / 2,
          top: boatY - heroH * 0.55,
          width: heroW,
          height: heroH,
          transform: `translate(${boilDX}px, ${boilDY}px) rotate(${-1.0 + wobR}deg)`,
          opacity: clamp((p - 0.22) / 0.08),
          pointerEvents: "none",
        }}
      >
        {heroImgUrl ? (
          <img src={heroImgUrl} style={{ width: "100%", height: "100%", objectFit: "contain", display: "block", pointerEvents: "none" }} />
        ) : (
          <svg width="100%" height="100%" viewBox={CONFIG.hero.viewBox} style={{ overflow: "visible" }}>
            <g transform="translate(6, 9)" opacity={0.28}>
              {CONFIG.hero.fills.map((f, idx) => (
                <path key={`hsh-${idx}`} d={f.d} fill="#181008" />
              ))}
            </g>
            <g>
              {CONFIG.hero.fills.map((f, idx) => (
                <path key={`hf-${idx}`} d={f.d} fill={f.fill === "accent" ? CONFIG.accent : f.fill} />
              ))}
              {CONFIG.hero.paths.map((pt, idx) => (
                <path key={`hp-${idx}`} d={pt.d} fill="none" stroke={CONFIG.ink} style={{ strokeWidth: pt.role === "hull" || pt.role === "sail" ? 4.4 : 2.4, strokeLinecap: "round", strokeLinejoin: "round" }} />
              ))}
            </g>
          </svg>
        )}
      </div>

      {/* ONE clean stamped closing title inside phone safe zone (<= 2 s hold) */}
      <div
        style={{
          position: "absolute",
          left: isPortrait ? startX + gridW * 0.5 : "50%",
          top: startY + gridH + u * (isPortrait ? 0.036 : 0.048),
          transform: `translate(-50%, ${(1 - stampIn) * u * 0.04}px) scale(${0.92 + 0.08 * stampIn}) rotate(-0.8deg)`,
          opacity: clamp((p - 0.45) / 0.08),
          padding: `${u * 0.016}px ${u * 0.046}px`,
          backgroundColor: CONFIG.paperCream,
          overflow: "hidden",
          boxShadow: "10px 14px 26px rgba(24,16,8,0.36), inset 0 0 0 2px rgba(255,252,244,0.85)",
          borderBottom: `4px solid ${CONFIG.accent}`,
          whiteSpace: titleWraps ? "normal" : "nowrap",
          width: "max-content",
          textAlign: "center",
          boxSizing: "border-box",
          maxWidth: isPortrait ? "76%" : "88%",
        }}
      >
        {renderTex("creamCrisp", CONFIG.paperCream)}
        {markImgUrl ? (
          <img src={markImgUrl} style={{ position: "relative", height: titleSize * 0.8, width: "auto", objectFit: "contain", verticalAlign: "middle", marginRight: u * 0.014 }} />
        ) : CONFIG.markPath ? (
          <svg width={Math.max(12, Math.round(titleSize * 0.72 * markAspect))} height={titleSize * 0.72} viewBox={CONFIG.markViewBox} style={{ position: "relative", verticalAlign: "middle", marginRight: u * 0.014 }}>
            <path d={CONFIG.markPath} fill={CONFIG.accent} />
          </svg>
        ) : null}
        <span style={{ position: "relative", fontFamily: CONFIG.fonts.display, fontWeight: 700, fontSize: titleSize, color: CONFIG.ink, letterSpacing: "-0.02em" }}>
          {CONFIG.closingTitle}
        </span>
      </div>

      {/* Brief top-edge hand sliding the top row in, wrist always extending past y=0 */}
      {CONFIG.showHands && handA && handOut < 0.98 ? (
        <img
          src={handA}
          style={{
            position: "absolute",
            left: Math.round(width * 0.46 - handSize * 0.28),
            top: Math.round(startY - handSize * 0.78 - handOut * u * 0.42),
            width: handSize * 0.56,
            height: handSize * 1.04,
            objectFit: "contain",
            transform: `rotate(${-2 + wobR}deg)`,
            pointerEvents: "none",
          }}
        />
      ) : null}

      <div style={{ position: "absolute", inset: 0, background: flickerLight ? `rgba(255,248,228,${flickerAlpha.toFixed(4)})` : `rgba(28,18,8,${flickerAlpha.toFixed(4)})`, pointerEvents: "none" }} />
      <div style={{ position: "absolute", inset: 0, background: "radial-gradient(ellipse at 32% 24%, rgba(255,248,228,0.08) 0%, transparent 58%, rgba(28,18,8,0.34) 100%)", pointerEvents: "none" }} />
    </div>
  );
}
