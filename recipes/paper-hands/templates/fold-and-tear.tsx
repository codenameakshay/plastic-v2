export default function Graphic({ time, frame, fps, width, height, assets = {} }) {
  // ── CONFIG (edit only this block to adapt for any object, story, or brand) ──
  const CONFIG = {
    mechanic: "fold-hill", // "sketch-wash" | "fold-hill" | "torn-coast"
    event: "paper-rain",   // "thread-cloud" | "paper-rain" | "paper-fish" | "none"
    accent: "#C84336",
    seaColor: "#3B6B82",
    washColor: "#4E8EA4",
    ink: "#231F1C",
    paperCream: "#EDE6D6",
    paperKraft: "#B69168",
    tableTint: "#9E8464",
    showHands: true,
    duration: 4.8,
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
  const hash = (n) => {
    const x = Math.sin(n * 127.1 + 311.7) * 43758.5453123;
    return x - Math.floor(x);
  };

  // Stop-motion clock on twos (12 positions/s) & smooth integer camera pan on ones
  const exactFps = typeof fps === "number" && fps > 0 ? fps : 24;
  const fIdx = typeof frame === "number" ? frame : Math.round(time * exactFps);
  const stepFrames = Math.max(1, Math.round(exactFps / 12));
  const stopIdx = Math.floor(fIdx / stepFrames);
  const st = (stopIdx * stepFrames) / exactFps;
  const p = clamp(st / Math.max(0.1, CONFIG.duration));
  const boil = stopIdx % 3;
  const boilDX = boil === 0 ? 0 : boil === 1 ? 0.9 : -0.8;
  const boilDY = boil === 0 ? 0 : boil === 1 ? -0.6 : 0.7;
  const wobX = Math.round((hash(stopIdx + 3.7) - 0.5) * u * 0.0022);
  const wobY = Math.round((hash(stopIdx + 9.2) - 0.5) * u * 0.0022);
  const wobR = (hash(stopIdx + 17.4) - 0.5) * 0.42;
  const flickerAlpha = Math.abs(hash(stopIdx + 41.3) - 0.5) * 0.028;
  const flickerLight = hash(stopIdx + 41.3) >= 0.5;
  const flickOverlay = (
    <div style={{ position: "absolute", inset: 0, background: flickerLight ? `rgba(255,248,228,${flickerAlpha.toFixed(4)})` : `rgba(28,18,8,${flickerAlpha.toFixed(4)})`, pointerEvents: "none" }} />
  );

  const camP = easeInOut(time / Math.max(0.1, CONFIG.duration));
  const camX = Math.round(width * 0.014 * (0.5 - camP));
  const camY = isPortrait ? Math.round(height * 0.014 * (0.5 - camP)) : 0;

  const parseVB = (vb, fallback = [0, 0, 320, 200]) => {
    const parts = String(vb || "").trim().split(/[\s,]+/).map(Number);
    return parts.length === 4 && parts.every((n) => Number.isFinite(n)) && parts[2] > 0 && parts[3] > 0 ? parts : fallback;
  };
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

  // Consistent scale: hero & hand share realistic table proportion using hero's true aspect ratio
  const heroVB = parseVB(CONFIG.hero.viewBox);
  const heroImgKey = CONFIG.hero.imageKey || (texUrl("hero") ? "hero" : "");
  const heroImgUrl = heroImgKey ? texUrl(heroImgKey) : null;
  const heroAspect = heroImgUrl
    ? (CONFIG.hero.imageAspect > 0 ? CONFIG.hero.imageAspect : (texAspect(heroImgKey) || heroVB[3] / heroVB[2]))
    : heroVB[3] / heroVB[2];
  const maxHeroW = isPortrait ? width * 0.42 : width * 0.24;
  const maxHeroH = isPortrait ? width * 0.46 : height * 0.28;
  const heroW = heroAspect > maxHeroH / maxHeroW ? maxHeroH / heroAspect : maxHeroW;
  const heroH = heroW * heroAspect;

  const renderHero = (styleMode, x, y, rot = 0, scale = 1, washMix = 1) => {
    if (heroImgUrl) {
      return (
        <div
          style={{
            position: "absolute",
            left: x - (heroW * scale) / 2,
            top: y - (heroH * scale) * 0.80,
            width: heroW * scale,
            height: heroH * scale,
            transform: `translate(${boilDX}px, ${boilDY}px) rotate(${rot + wobR * 1.4}deg)`,
            transformOrigin: "50% 80%",
            opacity: styleMode === "pencil" ? 0.78 : 1,
            pointerEvents: "none",
          }}
        >
          <img src={heroImgUrl} style={{ width: "100%", height: "100%", objectFit: "contain", display: "block", pointerEvents: "none" }} />
        </div>
      );
    }
    const inkStroke = styleMode === "pencil" ? `color-mix(in srgb, ${CONFIG.ink} 78%, ${CONFIG.paperKraft})` : CONFIG.ink;
    return (
      <div
        style={{
          position: "absolute",
          left: x - (heroW * scale) / 2,
          top: y - (heroH * scale) * 0.80,
          width: heroW * scale,
          height: heroH * scale,
          transform: `rotate(${rot + wobR * 1.4}deg)`,
          transformOrigin: "50% 80%",
          pointerEvents: "none",
        }}
      >
        <svg width="100%" height="100%" viewBox={CONFIG.hero.viewBox} style={{ overflow: "visible" }}>
          <g transform={`translate(${boilDX + 7}, ${boilDY + 11})`} opacity={0.24}>
            {CONFIG.hero.fills.map((f, idx) => (
              <path key={`sh-${idx}`} d={f.d} fill="#181008" />
            ))}
          </g>
          <g transform={`translate(${boilDX}, ${boilDY})`}>
            {styleMode === "wash" || (styleMode === "ink" && washMix > 0.02)
              ? CONFIG.hero.fills.map((f, idx) => (
                  <path key={`wf-${idx}`} d={f.d} fill={f.fill === "accent" ? CONFIG.accent : f.fill} opacity={styleMode === "wash" ? 0.90 : 0.78 * washMix} />
                ))
              : null}
            {CONFIG.hero.paths.map((pt, idx) => (
              <path
                key={`hp-${idx}`}
                d={pt.d}
                fill="none"
                stroke={inkStroke}
                style={{
                  strokeWidth: styleMode === "pencil" ? (pt.role === "hull" || pt.role === "sail" ? 2.5 : 1.4) : pt.role === "hull" || pt.role === "sail" ? 4.0 : 2.1,
                  strokeLinecap: "round",
                  strokeLinejoin: "round",
                }}
              />
            ))}
            {styleMode !== "wash" && CONFIG.hero.accentDot ? (
              <circle cx={CONFIG.hero.accentDot.cx} cy={CONFIG.hero.accentDot.cy} r={CONFIG.hero.accentDot.r} fill={CONFIG.accent} opacity={0.9 * Math.max(0.4, washMix)} />
            ) : null}
          </g>
        </svg>
      </div>
    );
  };

  // Helper: jagged deckled torn tracing-paper wave polygon
  const tornWavePts = (baseY, amp, seed, shiftX, bottomY) => {
    const pts = [];
    const steps = 26;
    for (let i = 0; i <= steps; i++) {
      const fx = i / steps;
      const x = Math.round(-80 + fx * (width + 160));
      const wave = Math.sin((fx * 4.2 + shiftX * 0.002) * Math.PI) * amp;
      const jag = (hash(i * 17.3 + seed) - 0.5) * amp * 0.85;
      pts.push(`${x},${Math.round(baseY + wave + jag)}`);
    }
    pts.push(`${width + 80},${bottomY}`, `-80,${bottomY}`);
    return pts.join(" ");
  };

  // ── Extra paper life helper: cloud pulled on cotton thread ──
  const renderThreadCloud = (cxP, topFrac) => {
    const cloudX = Math.round(width * cxP);
    const cloudY = Math.round(height * topFrac + Math.sin(stopIdx * 0.55) * u * 0.006);
    const cw = u * 0.16;
    return (
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
        {/* Crisp cotton thread pulling horizontally across frame */}
        <line x1={cloudX + cw * 0.45} y1={cloudY} x2={width + 20} y2={cloudY - 6} stroke="rgba(42,34,26,0.42)" style={{ strokeWidth: 1.4, strokeDasharray: "none" }} />
        <g transform={`translate(${cloudX}, ${cloudY}) rotate(${wobR})`}>
          <polygon points={`${-cw * 0.48},14 ${-cw * 0.34},-12 ${-cw * 0.08},-22 ${cw * 0.22},-16 ${cw * 0.44},2 ${cw * 0.36},18 ${-cw * 0.42},18`} fill="rgba(28,18,8,0.16)" transform="translate(5,7)" />
          <polygon points={`${-cw * 0.48},14 ${-cw * 0.34},-12 ${-cw * 0.08},-22 ${cw * 0.22},-16 ${cw * 0.44},2 ${cw * 0.36},18 ${-cw * 0.42},18`} fill="#F4EEE1" stroke="rgba(160,148,128,0.55)" style={{ strokeWidth: 1.6, strokeLinejoin: "round" }} />
        </g>
      </svg>
    );
  };

  // ── MECHANIC 1: SKETCH -> INK + 3-LAYER TORN TRACING-PAPER STREAM ──────────
  if (CONFIG.mechanic === "sketch-wash") {
    const slideIn = easeOut(p / 0.20);
    const washP = easeInOut((p - 0.18) / 0.32);
    const boatX = width * (0.20 + 0.58 * easeInOut((p - 0.10) / 0.80));
    const horizonY = Math.round(height * 0.58);
    const bobY = Math.sin(stopIdx * 0.8) * u * 0.010;
    // Vertical sheet entry on 9:16, horizontal on 16:9!
    const sheetX = isPortrait ? 0 : Math.round((1 - slideIn) * width * 0.72);
    const sheetY = isPortrait ? Math.round((1 - slideIn) * height * 0.78) : 0;

    // 3 torn tracing-paper wave strips moving AGAINST each other on twos!
    const driftA = stopIdx * 10;
    const driftB = -stopIdx * 13;
    const driftC = stopIdx * 16;

    return (
      <div style={{ position: "relative", width, height, overflow: "hidden", background: CONFIG.tableTint }}>
        <div style={{ position: "absolute", left: 0, top: 0, width, height, backgroundColor: CONFIG.tableTint, overflow: "hidden" }}>
          {renderTex("table", CONFIG.tableTint)}
        </div>
        <div style={{ position: "absolute", inset: 0, transform: `translate(${isPortrait ? 0 : camX}px, ${camY}px)` }}>
          {/* Cream spiral sketchbook sheet */}
          <div
            style={{
              position: "absolute",
              left: width * 0.04 + sheetX + wobX,
              top: height * 0.05 + sheetY + wobY,
              width: width * 0.92,
              height: height * 0.90,
              backgroundColor: CONFIG.paperCream,
              boxShadow: "-12px 14px 28px rgba(28,18,8,0.32), inset 0 0 0 2px rgba(255,252,244,0.75)",
              overflow: "hidden",
            }}
          >
            {renderTex("cream", CONFIG.paperCream)}
            {/* Spiral binding holes */}
            {Array.from({ length: 11 }).map((_, i) => (
              <div
                key={`hole-${i}`}
                style={{
                  position: "absolute",
                  left: isPortrait ? `${8 + i * 8.2}%` : u * 0.016,
                  top: isPortrait ? u * 0.016 : `${8 + i * 8.2}%`,
                  width: u * 0.015,
                  height: u * 0.015,
                  borderRadius: "50%",
                  background: `color-mix(in srgb, ${CONFIG.tableTint} 78%, ${CONFIG.ink})`,
                  boxShadow: "inset 1px 1px 3px rgba(0,0,0,0.38)",
                }}
              />
            ))}

            {/* 3 TORN TRACING-PAPER WAVE LAYERS moving against each other — real paper fiber in back & front! */}
            <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0 }}>
              <defs>
                <clipPath id="stream-back-wave"><polygon points={tornWavePts(horizonY - 26, u * 0.022, 1.3, driftA, height)} /></clipPath>
              </defs>
              {/* Layer 1 (back, slow right) — real blueSea paper texture tinted translucent teal */}
              <g clipPath="url(#stream-back-wave)">
                {texUrl("blueSea") ? <image href={texUrl("blueSea")} x={-80} y={horizonY - 80} width={width + 160} height={height - horizonY + 120} preserveAspectRatio="xMidYMid slice" opacity={0.55} /> : <rect x={0} y={0} width={width} height={height} fill={`color-mix(in srgb, ${CONFIG.washColor} 34%, transparent)`} />}
                <rect x={-80} y={horizonY - 80} width={width + 160} height={height - horizonY + 120} fill="rgba(244,240,230,0.36)" />
              </g>
              <polygon points={tornWavePts(horizonY - 22, u * 0.022, 1.3, driftA, height)} fill="none" stroke="rgba(255,252,244,0.82)" style={{ strokeWidth: 3.5 }} />

              {/* Distant ink hills sketched on sketchbook page */}
              <path
                d={`M ${width * 0.04} ${horizonY - 24} Q ${width * 0.24} ${horizonY - height * 0.14} ${width * 0.44} ${horizonY - 24} M ${width * 0.56} ${horizonY - 20} Q ${width * 0.78} ${horizonY - height * 0.16} ${width * 0.96} ${horizonY - 22}`}
                fill="none"
                stroke={`color-mix(in srgb, ${CONFIG.ink} 60%, transparent)`}
                style={{ strokeWidth: 2.0, strokeLinecap: "round" }}
              />
            </svg>
          </div>

          {/* Extra paper life: torn cream cloud pulled by a cotton thread */}
          {CONFIG.event === "thread-cloud" ? renderThreadCloud(0.18 + 0.62 * p, 0.22) : null}

          {/* Hero boat evolving pencil -> crisp ink + soft wash */}
          {renderHero(washP > 0.35 ? "ink" : "pencil", boatX + wobX, horizonY + bobY + height * 0.05, Math.sin(stopIdx * 0.7) * 2.4, 1.0, washP)}

          {/* Foreground 2 torn tracing-paper wave layers passing IN FRONT of boat hull moving opposite! */}
          <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", left: width * 0.04 + sheetX, top: height * 0.05 + sheetY, width: width * 0.92, height: height * 0.90, pointerEvents: "none" }}>
            <defs>
              <clipPath id="stream-mid-wave"><polygon points={tornWavePts(horizonY + 12, u * 0.020, 4.7, driftB, height)} /></clipPath>
              <clipPath id="stream-front-wave"><polygon points={tornWavePts(horizonY + 56, u * 0.024, 8.9, driftC, height)} /></clipPath>
            </defs>
            <g clipPath="url(#stream-mid-wave)">
              {texUrl("blueSea") ? <image href={texUrl("blueSea")} x={-80} y={horizonY - 40} width={width + 160} height={height - horizonY + 80} preserveAspectRatio="xMidYMid slice" opacity={0.62} /> : <rect x={0} y={0} width={width} height={height} fill={`color-mix(in srgb, ${CONFIG.seaColor} 44%, transparent)`} />}
              <rect x={-80} y={horizonY - 40} width={width + 160} height={height - horizonY + 80} fill="rgba(244,240,230,0.26)" />
            </g>
            <polygon points={tornWavePts(horizonY + 10, u * 0.020, 4.7, driftB, height)} fill="none" stroke="rgba(255,252,244,0.88)" style={{ strokeWidth: 4 }} />

            <g clipPath="url(#stream-front-wave)">
              {texUrl("blueSea") ? <image href={texUrl("blueSea")} x={-80} y={horizonY + 10} width={width + 160} height={height - horizonY + 60} preserveAspectRatio="xMidYMid slice" opacity={0.78} /> : <rect x={0} y={0} width={width} height={height} fill="rgba(42,84,104,0.56)" />}
              <rect x={-80} y={horizonY + 10} width={width + 160} height={height - horizonY + 60} fill="rgba(24,52,66,0.22)" />
            </g>
            <polygon points={tornWavePts(horizonY + 54, u * 0.024, 8.9, driftC, height)} fill="none" stroke="rgba(255,252,244,0.85)" style={{ strokeWidth: 3.5 }} />
          </svg>
        </div>
        {flickOverlay}
        <div style={{ position: "absolute", inset: 0, background: "radial-gradient(ellipse at 32% 25%, rgba(255,248,228,0.08) 0%, transparent 58%, rgba(36,22,10,0.34) 100%)", pointerEvents: "none" }} />
      </div>
    );
  }

  // ── MECHANIC 2: FOLDED PAPER HILL (hands push up from LOWER edge & LEAVE!) ─
  if (CONFIG.mechanic === "fold-hill") {
    const foldP = easeOut((p - 0.06) / 0.30);
    const hillH = Math.round(height * (0.04 + 0.30 * foldP));
    const baseLine = Math.round(height * 0.74);
    const peakX = Math.round(width * 0.52);
    const peakY = baseLine - hillH;
    const uBoat = easeInOut((p - 0.08) / 0.82);
    const boatX = width * (0.14 + 0.72 * uBoat);
    let boatY = baseLine;
    let boatRot = 0;
    if (boatX <= peakX) {
      const f = clamp((boatX - width * 0.04) / (peakX - width * 0.04));
      boatY = baseLine - hillH * f;
      boatRot = -Math.atan2(hillH, peakX - width * 0.04) * (180 / Math.PI) * 0.72;
    } else {
      const f = clamp((boatX - peakX) / (width * 0.96 - peakX));
      boatY = peakY + hillH * f;
      boatRot = Math.atan2(hillH, width * 0.96 - peakX) * (180 / Math.PI) * 0.72;
    }

    // Hands push up from the LOWER edge (0.04->0.38), then slide cleanly DOWN OFF the frame!
    const handPush = easeOut((p - 0.03) / 0.14) * (1 - easeInOut((p - 0.36) / 0.18));
    const handLUrl = texUrl("hB_holdL");
    const handRUrl = texUrl("hA_flat");
    const handH = u * 0.44;

    return (
      <div style={{ position: "relative", width, height, overflow: "hidden", background: CONFIG.paperCream }}>
        <div style={{ position: "absolute", left: 0, top: 0, width, height, backgroundColor: CONFIG.paperCream, overflow: "hidden" }}>
          {renderTex("creamCrisp", CONFIG.paperCream)}
        </div>
        <div style={{ position: "absolute", left: 0, right: 0, top: 0, height: height * 0.56, background: `linear-gradient(180deg, color-mix(in srgb, ${CONFIG.washColor} 14%, transparent), transparent)` }} />
        <div style={{ position: "absolute", inset: 0, transform: `translate(${camX}px, ${camY}px)` }}>
          {/* Extra paper life: punched paper rain dots drifting down across sky */}
          {CONFIG.event === "paper-rain" ? (
            <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
              {Array.from({ length: 18 }).map((_, i) => {
                const rx = ((hash(i * 11.3) * 1.1 + stopIdx * 0.012) % 1.0) * width;
                const ry = ((hash(i * 29.7) * 0.8 + stopIdx * 0.038) % 0.78) * height;
                return <circle key={`rn-${i}`} cx={rx} cy={ry} r={u * (0.006 + hash(i * 5.1) * 0.006)} fill={i % 3 === 0 ? CONFIG.accent : "#F4EEE1"} opacity={0.72} />;
              })}
            </svg>
          ) : null}

          {/* Layered cast shadow behind the rising ridge */}
          <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
            <polygon points={`0,${baseLine - 8} ${peakX + 26},${peakY - 6} ${width},${baseLine - 8} ${width},${height} 0,${height}`} fill="rgba(34,22,10,0.08)" />
            <polygon points={`0,${baseLine + 2} ${peakX + 18},${peakY + 4} ${width},${baseLine + 2} ${width},${height} 0,${height}`} fill="rgba(34,22,10,0.12)" />
            <polygon points={`0,${baseLine + 10} ${peakX + 12},${peakY + 12} ${width},${baseLine + 10} ${width},${height} 0,${height}`} fill="rgba(34,22,10,0.16)" />
          </svg>

          {/* Two kraft facets clipped via deterministic SVG <clipPath> */}
          <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0, transform: `translate(${Math.round(wobX * 0.5)}px, ${Math.round(wobY * 0.5)}px)`, pointerEvents: "none" }}>
            <defs>
              <clipPath id="paper-hill-left"><polygon points={`0,${baseLine} ${peakX},${peakY} ${peakX},${height} 0,${height}`} /></clipPath>
              <clipPath id="paper-hill-right"><polygon points={`${peakX},${peakY} ${width},${baseLine} ${width},${height} ${peakX},${height}`} /></clipPath>
            </defs>
            <g clipPath="url(#paper-hill-left)">
              {texUrl("kraftCrumple") ? <image href={texUrl("kraftCrumple")} x={0} y={0} width={width} height={height} preserveAspectRatio="xMidYMid slice" /> : <rect x={0} y={0} width={width} height={height} fill={CONFIG.paperKraft} />}
              <rect x={0} y={0} width={width} height={height} fill="rgba(255,244,220,0.14)" />
            </g>
            <g clipPath="url(#paper-hill-right)">
              {texUrl("kraftCrumple") ? <image href={texUrl("kraftCrumple")} x={0} y={0} width={width} height={height} preserveAspectRatio="xMidYMid slice" /> : <rect x={0} y={0} width={width} height={height} fill={CONFIG.paperKraft} />}
              <rect x={0} y={0} width={width} height={height} fill="rgba(42,26,12,0.30)" />
            </g>
            <polyline points={`0,${baseLine} ${peakX},${peakY} ${width},${baseLine}`} fill="none" stroke="rgba(255,248,232,0.84)" style={{ strokeWidth: 3.5 }} />
            <line x1={peakX} y1={peakY} x2={peakX} y2={height} stroke="rgba(255,248,232,0.52)" style={{ strokeWidth: 2.2, strokeDasharray: "10 8" }} />
          </svg>

          {/* Hero boat in wash style climbing the ridge */}
          {renderHero("wash", boatX + wobX, boatY + wobY, boatRot, 1.04, 1)}

          {/* Hands push UP strictly from LOWER edge (forearms cut cleanly by bottom border!) and exit */}
          {CONFIG.showHands && handLUrl && handPush > 0.02 ? (
            <img
              src={handLUrl}
              style={{
                position: "absolute",
                left: width * 0.22 - handH * 0.34,
                top: Math.round(height - handH * 0.56 * handPush),
                width: handH * 0.72,
                height: handH,
                objectFit: "contain",
                transform: `rotate(${-8 + wobR}deg)`,
                pointerEvents: "none",
              }}
            />
          ) : null}
          {CONFIG.showHands && handRUrl && handPush > 0.02 ? (
            <img
              src={handRUrl}
              style={{
                position: "absolute",
                left: width * 0.72 - handH * 0.34,
                top: Math.round(height - handH * 0.56 * handPush),
                width: handH * 0.72,
                height: handH,
                objectFit: "contain",
                transform: `rotate(${7 - wobR}deg)`,
                pointerEvents: "none",
              }}
            />
          ) : null}
        </div>
        {flickOverlay}
        <div style={{ position: "absolute", inset: 0, background: "radial-gradient(ellipse at 28% 22%, rgba(255,248,228,0.08) 0%, transparent 58%, rgba(36,22,10,0.30) 100%)", pointerEvents: "none" }} />
      </div>
    );
  }

  // ── MECHANIC 3: TORN PAPER COAST (self-tearing with stop-motion shake) ──────
  const tearP = easeInOut((p - 0.08) / 0.36);
  const seaY = Math.round(height * 0.56);
  const pullY = -height * 0.36 * tearP;
  const boatX = width * (0.18 + 0.64 * easeInOut((p - 0.12) / 0.80));
  const boatWaveY = seaY + height * 0.08 + Math.sin(stopIdx * 0.75) * u * 0.015;

  const buildTearPts = (offsetY) => {
    const pts = [];
    const steps = 28;
    for (let i = 0; i <= steps; i++) {
      const fx = i / steps;
      const x = Math.round(fx * width);
      const ridge = Math.sin(fx * Math.PI * 2.1) * height * 0.03 + (hash(i * 19.7 + 2.3) - 0.5) * height * 0.065;
      pts.push(`${x},${Math.round(seaY - height * 0.06 + ridge + offsetY)}`);
    }
    return pts;
  };
  const tearBottom = buildTearPts(pullY);
  const tearCoreBottom = buildTearPts(pullY + 12);
  const tearShadowBottom = buildTearPts(pullY + 26);
  const svgKraftPts = `0,0 ${width},0 ${tearBottom.reverse().join(" ")}`;
  const svgCorePts = `0,0 ${width},0 ${tearCoreBottom.reverse().join(" ")}`;
  const svgShadowPts = `0,0 ${width},0 ${tearShadowBottom.reverse().join(" ")}`;

  // Coast tears by itself with a crisp small stop-motion shake (no floating arm inside the frame)
  const tearing = p >= 0.08 && p <= 0.44;
  const tearShakeX = tearing ? Math.round((hash(stopIdx * 3.1 + 5.7) - 0.5) * u * 0.008) : 0;
  const tearShakeY = tearing ? Math.round((hash(stopIdx * 7.3 + 2.9) - 0.5) * u * 0.008) : 0;

  // Extra paper life: cut-out paper fish leaping out of the sea waves!
  const fishP = clamp((p - 0.36) / 0.44);
  const fishX = width * (0.64 + 0.12 * fishP);
  const fishY = seaY + height * 0.18 - Math.sin(fishP * Math.PI) * u * 0.16;

  return (
    <div style={{ position: "relative", width, height, overflow: "hidden", background: CONFIG.seaColor }}>
      {/* Unscaled real textured blueSea back ocean via <img> locked at 0,0 */}
      <div style={{ position: "absolute", left: 0, top: 0, width, height, backgroundColor: CONFIG.seaColor, overflow: "hidden" }}>
        {renderTex("blueSea", CONFIG.seaColor)}
      </div>
      <div style={{ position: "absolute", inset: 0, transform: `translate(${camX + tearShakeX}px, ${camY + tearShakeY}px)` }}>
        {/* Foreground textured wave strip + torn kraft coast */}
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
          <defs>
            <clipPath id="paper-torn-kraft"><polygon points={svgKraftPts} /></clipPath>
            <clipPath id="paper-fore-wave">
              <polygon points={`-40,${Math.round(seaY + height * 0.18)} ${Math.round(width * 0.14)},${Math.round(seaY + height * 0.13)} ${Math.round(width * 0.30)},${Math.round(seaY + height * 0.19)} ${Math.round(width * 0.46)},${Math.round(seaY + height * 0.12)} ${Math.round(width * 0.62)},${Math.round(seaY + height * 0.18)} ${Math.round(width * 0.78)},${Math.round(seaY + height * 0.13)} ${width + 40},${Math.round(seaY + height * 0.17)} ${width + 40},${height + 40} -40,${height + 40}`} />
            </clipPath>
          </defs>
          {/* Leaping paper fish behind front wave strip */}
          {CONFIG.event === "paper-fish" && fishP > 0.02 && fishP < 0.98 ? (
            <g transform={`translate(${fishX}, ${fishY}) rotate(${-50 + fishP * 105})`}>
              <polygon points="-24,0 -44,-14 -40,14" fill={CONFIG.accent} stroke={CONFIG.ink} style={{ strokeWidth: 2 }} />
              <ellipse cx={0} cy={0} rx={28} ry={13} fill="#F4EEE1" stroke={CONFIG.ink} style={{ strokeWidth: 2.2 }} />
              <circle cx={14} cy={-3} r={2.4} fill={CONFIG.ink} />
            </g>
          ) : null}
          <polygon points={`-40,${Math.round(seaY + height * 0.165)} ${Math.round(width * 0.14)},${Math.round(seaY + height * 0.115)} ${Math.round(width * 0.30)},${Math.round(seaY + height * 0.175)} ${Math.round(width * 0.46)},${Math.round(seaY + height * 0.105)} ${Math.round(width * 0.62)},${Math.round(seaY + height * 0.165)} ${Math.round(width * 0.78)},${Math.round(seaY + height * 0.115)} ${width + 40},${Math.round(seaY + height * 0.155)} ${width + 40},${height + 40} -40,${height + 40}`} fill="rgba(10,20,28,0.34)" />
          <g clipPath="url(#paper-fore-wave)">
            {texUrl("blueSea") ? <image href={texUrl("blueSea")} x={-40} y={Math.round(seaY + height * 0.08)} width={width + 80} height={Math.round(height * 0.45)} preserveAspectRatio="xMidYMid slice" /> : <rect x={-40} y={Math.round(seaY + height * 0.08)} width={width + 80} height={Math.round(height * 0.45)} fill={CONFIG.seaColor} />}
            <rect x={-40} y={Math.round(seaY + height * 0.08)} width={width + 80} height={Math.round(height * 0.45)} fill="rgba(16,36,48,0.44)" />
          </g>
          <polyline points={`-40,${Math.round(seaY + height * 0.18)} ${Math.round(width * 0.14)},${Math.round(seaY + height * 0.13)} ${Math.round(width * 0.30)},${Math.round(seaY + height * 0.19)} ${Math.round(width * 0.46)},${Math.round(seaY + height * 0.12)} ${Math.round(width * 0.62)},${Math.round(seaY + height * 0.18)} ${Math.round(width * 0.78)},${Math.round(seaY + height * 0.13)} ${width + 40},${Math.round(seaY + height * 0.17)}`} fill="none" stroke="rgba(220,238,246,0.40)" style={{ strokeWidth: 2.5 }} />

          <polygon points={svgShadowPts} fill="rgba(10,20,28,0.34)" />
          <polygon points={svgCorePts} fill="#F4EEE1" />
          <g clipPath="url(#paper-torn-kraft)">
            {texUrl("kraftAged") ? <image href={texUrl("kraftAged")} x={0} y={0} width={width} height={height} preserveAspectRatio="xMidYMid slice" /> : <rect x={0} y={0} width={width} height={height} fill={CONFIG.paperKraft} />}
          </g>
        </svg>

        {renderHero("wash", boatX + wobX, boatWaveY + wobY, Math.sin(stopIdx * 0.7) * 3.8, 1.05, 1)}
      </div>
      {flickOverlay}
      <div style={{ position: "absolute", inset: 0, background: "radial-gradient(ellipse at 32% 24%, rgba(255,248,228,0.08) 0%, transparent 58%, rgba(16,20,26,0.34) 100%)", pointerEvents: "none" }} />
    </div>
  );
}
