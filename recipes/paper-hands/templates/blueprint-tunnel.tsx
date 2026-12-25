export default function Graphic({ time, frame, fps, width, height, assets = {} }) {
  // ── CONFIG (edit only this block to adapt for any object, story, or brand) ──
  const CONFIG = {
    mechanic: "blueprint", // "blueprint" | "roll-tunnel" | "harbour"
    event: "punched-dots", // "punched-dots" | "tunnel-gulls" | "fish-beacon" | "none"
    accent: "#C84336",
    blueprintColor: "#2F568D",
    seaColor: "#3B6B82",
    ink: "#231F1C",
    paperCream: "#EDE6D6",
    tableTint: "#9E8464",
    showHands: true,
    duration: 4.8,
    hero: {
      imageKey: "", // optional asset key for a photo/scan hero (e.g. "hero")
      imageAspect: 0, // optional height / width override if asset omits dimensions
      viewBox: "0 0 320 200",
      accentDot: { cx: 198, cy: 35, r: 8 }, // optional blueprint callout circle in hero viewBox coords; null to omit
      blueprintFrame: true, // set false to hide drafted border box + center axis in blueprint mode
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
    // Optional destination landmark card for the "harbour" mechanic (set null to omit, or imageKey for photo)
    landmark: {
      imageKey: "",
      viewBox: "0 0 100 130",
      elements: [
        { kind: "polygon", points: "36,118 42,38 58,38 64,118", fill: "#F4EFE4", stroke: "ink", strokeWidth: 3 },
        { kind: "polygon", points: "40,74 60,74 62,92 38,92", fill: "accent" },
        { kind: "rect", x: 40, y: 24, width: 20, height: 14, fill: "#F2D48A", stroke: "ink", strokeWidth: 2.5 },
        { kind: "polygon", points: "34,24 50,8 66,24", fill: "accent", stroke: "ink", strokeWidth: 2.5 },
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

  // Stop-motion clock on twos (12 positions/s) & subtle camera on ones
  const exactFps = typeof fps === "number" && fps > 0 ? fps : 24;
  const fIdx = typeof frame === "number" ? frame : Math.round(time * exactFps);
  const stepFrames = Math.max(1, Math.round(exactFps / 12));
  const stopIdx = Math.floor(fIdx / stepFrames);
  const st = (stopIdx * stepFrames) / exactFps;
  const p = clamp(st / Math.max(0.1, CONFIG.duration));
  const boil = stopIdx % 3;
  const boilDX = boil === 0 ? 0 : boil === 1 ? 0.8 : -0.7;
  const boilDY = boil === 0 ? 0 : boil === 1 ? -0.6 : 0.6;
  const wobX = Math.round((hash(stopIdx + 5.1) - 0.5) * u * 0.0022);
  const wobY = Math.round((hash(stopIdx + 11.4) - 0.5) * u * 0.0022);
  const wobR = (hash(stopIdx + 21.8) - 0.5) * 0.42;
  const flickerAlpha = Math.abs(hash(stopIdx + 37.2) - 0.5) * 0.028;
  const flickerLight = hash(stopIdx + 37.2) >= 0.5;
  const flickOverlay = (
    <div style={{ position: "absolute", inset: 0, background: flickerLight ? `rgba(255,248,228,${flickerAlpha.toFixed(4)})` : `rgba(20,16,10,${flickerAlpha.toFixed(4)})`, pointerEvents: "none" }} />
  );

  const camP = easeInOut(time / Math.max(0.1, CONFIG.duration));
  const camX = Math.round(width * 0.012 * (0.5 - camP));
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

  const heroVB = parseVB(CONFIG.hero.viewBox);
  const [vbX, vbY, vbW, vbH] = heroVB;
  const heroImgKey = CONFIG.hero.imageKey || (texUrl("hero") ? "hero" : "");
  const heroImgUrl = heroImgKey ? texUrl(heroImgKey) : null;
  const heroAspect = heroImgUrl
    ? (CONFIG.hero.imageAspect > 0 ? CONFIG.hero.imageAspect : (texAspect(heroImgKey) || vbH / vbW))
    : vbH / vbW;
  const maxHeroW = isPortrait ? width * 0.42 : width * 0.24;
  const maxHeroH = isPortrait ? width * 0.46 : height * 0.28;
  const heroW = heroAspect > maxHeroH / maxHeroW ? maxHeroH / heroAspect : maxHeroW;
  const heroH = heroW * heroAspect;

  const renderHero = (styleMode, x, y, rot = 0, scale = 1) => {
    const isBP = styleMode === "blueprint";
    if (heroImgUrl) {
      return (
        <div
          style={{
            position: "absolute",
            left: x - (heroW * scale) / 2,
            top: y - (heroH * scale) * 0.78,
            width: heroW * scale,
            height: heroH * scale,
            transform: `translate(${boilDX}px, ${boilDY}px) rotate(${rot + wobR * 1.4}deg)`,
            transformOrigin: "50% 78%",
            border: isBP ? "2px dashed rgba(242,246,250,0.72)" : "none",
            padding: isBP ? u * 0.012 : 0,
            background: isBP ? "rgba(242,246,250,0.10)" : "transparent",
            boxSizing: "border-box",
            pointerEvents: "none",
          }}
        >
          <img
            src={heroImgUrl}
            style={{
              width: "100%",
              height: "100%",
              objectFit: "contain",
              display: "block",
              opacity: isBP ? 0.86 : 1,
              pointerEvents: "none",
            }}
          />
        </div>
      );
    }
    return (
      <div
        style={{
          position: "absolute",
          left: x - (heroW * scale) / 2,
          top: y - (heroH * scale) * 0.78,
          width: heroW * scale,
          height: heroH * scale,
          transform: `rotate(${rot + wobR * 1.4}deg)`,
          transformOrigin: "50% 78%",
          pointerEvents: "none",
        }}
      >
        <svg width="100%" height="100%" viewBox={CONFIG.hero.viewBox} style={{ overflow: "visible" }}>
          {!isBP ? (
            <g transform={`translate(${boilDX + 7}, ${boilDY + 11})`} opacity={0.26}>
              {CONFIG.hero.fills.map((f, idx) => (
                <path key={`csh-${idx}`} d={f.d} fill="#181008" />
              ))}
            </g>
          ) : null}
          <g transform={`translate(${boilDX}, ${boilDY})`}>
            {isBP ? (
              <>
                {CONFIG.hero.blueprintFrame ? (
                  <>
                    <rect x={vbX + vbW * 0.05} y={vbY + vbH * 0.07} width={vbW * 0.90} height={vbH * 0.82} fill="none" stroke="rgba(242,246,250,0.40)" style={{ strokeWidth: 1.2, strokeDasharray: "6 6" }} />
                    <line x1={vbX + vbW * 0.5} y1={vbY + vbH * 0.04} x2={vbX + vbW * 0.5} y2={vbY + vbH * 0.93} stroke="rgba(242,246,250,0.48)" style={{ strokeWidth: 1.1, strokeDasharray: "4 4" }} />
                  </>
                ) : null}
                {CONFIG.hero.accentDot ? (
                  <circle cx={CONFIG.hero.accentDot.cx} cy={CONFIG.hero.accentDot.cy} r={CONFIG.hero.accentDot.r} fill="none" stroke="#F4F8FC" style={{ strokeWidth: 1.6 }} />
                ) : null}
              </>
            ) : (
              CONFIG.hero.fills.map((f, idx) => (
                <path key={`cf-${idx}`} d={f.d} fill={f.fill === "accent" ? CONFIG.accent : f.fill} />
              ))
            )}
            {CONFIG.hero.paths.map((pt, idx) => (
              <path
                key={`cp-${idx}`}
                d={pt.d}
                fill="none"
                stroke={isBP ? "#F4F8FC" : CONFIG.ink}
                style={{
                  strokeWidth: isBP ? (pt.role === "hull" || pt.role === "sail" ? 3.2 : 1.8) : pt.role === "hull" || pt.role === "sail" ? 4.0 : 2.2,
                  strokeLinecap: "round",
                  strokeLinejoin: "round",
                }}
              />
            ))}
          </g>
        </svg>
      </div>
    );
  };

  // ── MECHANIC 1: BLUEPRINT CYANOTYPE CROSSING ───────────────────────────────
  if (CONFIG.mechanic === "blueprint") {
    const flipIn = easeOut(p / 0.18);
    const routeP = easeInOut((p - 0.10) / 0.80);
    const boatX = width * (0.20 + 0.60 * routeP);
    const boatY = height * (0.56 - 0.06 * Math.sin(routeP * Math.PI));
    const handR = texUrl("hA_corner");
    const handSize = u * 0.44;
    const handIn = easeOut(p / 0.08) * (1 - easeInOut((p - 0.24) / 0.12));

    return (
      <div style={{ position: "relative", width, height, overflow: "hidden", background: CONFIG.tableTint }}>
        <div style={{ position: "absolute", left: 0, top: 0, width, height, backgroundColor: CONFIG.tableTint, overflow: "hidden" }}>
          {renderTex("table", CONFIG.tableTint)}
        </div>
        <div style={{ position: "absolute", inset: 0, transform: `translate(${isPortrait ? 0 : camX}px, ${camY}px)` }}>
          {/* Deep cyanotype blueprint sheet sliding UP on 9:16, left on 16:9 */}
          <div
            style={{
              position: "absolute",
              left: width * 0.04,
              top: height * 0.06,
              width: width * 0.92,
              height: height * 0.88,
              backgroundColor: CONFIG.blueprintColor,
              transform: isPortrait
                ? `translate(${wobX}px, ${Math.round((1 - flipIn) * height * 0.55) + wobY}px) rotate(${(1 - flipIn) * 4 + wobR * 0.4}deg)`
                : `translate(${Math.round((1 - flipIn) * -width * 0.42) + wobX}px, ${wobY}px) rotate(${(1 - flipIn) * -6 + wobR * 0.4}deg)`,
              boxShadow: "14px 18px 34px rgba(14,22,36,0.46), inset 0 0 0 2px rgba(242,246,250,0.42)",
              overflow: "hidden",
            }}
          >
            {renderTex("blueBp", CONFIG.blueprintColor)}
            <svg width="100%" height="100%" viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0 }}>
              {Array.from({ length: 24 }).map((_, i) => (
                <line key={`vg-${i}`} x1={i * (width / 23)} y1={0} x2={i * (width / 23)} y2={height} stroke="rgba(242,246,250,0.16)" style={{ strokeWidth: i % 4 === 0 ? 1.5 : 0.7 }} />
              ))}
              {Array.from({ length: 16 }).map((_, i) => (
                <line key={`hg-${i}`} x1={0} y1={i * (height / 15)} x2={width} y2={i * (height / 15)} stroke="rgba(242,246,250,0.16)" style={{ strokeWidth: i % 4 === 0 ? 1.5 : 0.7 }} />
              ))}
              <rect x={width * 0.03} y={height * 0.04} width={width * 0.86} height={height * 0.80} fill="none" stroke="rgba(242,246,250,0.68)" style={{ strokeWidth: 2 }} />
              <g transform={`translate(${width * 0.76}, ${height * 0.24})`}>
                <circle cx={0} cy={0} r={u * 0.08} fill="none" stroke="rgba(242,246,250,0.72)" style={{ strokeWidth: 1.6 }} />
                <line x1={-u * 0.095} y1={0} x2={u * 0.095} y2={0} stroke="rgba(242,246,250,0.6)" style={{ strokeWidth: 1.2 }} />
                <line x1={0} y1={-u * 0.095} x2={0} y2={u * 0.095} stroke="rgba(242,246,250,0.6)" style={{ strokeWidth: 1.2 }} />
                <polygon points={`0,${-u * 0.08} ${u * 0.014},0 0,${u * 0.02} ${-u * 0.014},0`} fill="#F4F8FC" />
              </g>
              <path d={`M ${width * 0.08} ${height * 0.54} Q ${width * 0.45} ${height * 0.42} ${width * 0.82} ${height * 0.52}`} fill="none" stroke="#F4F8FC" style={{ strokeWidth: 2.6, strokeDasharray: "12 10", opacity: 0.78 }} />
              {/* Extra paper life: punched white compass dots popping along plotted route */}
              {CONFIG.event === "punched-dots"
                ? [0.16, 0.28, 0.40, 0.52, 0.64, 0.76].map((fx, i) => {
                    const vis = clamp((routeP - (fx - 0.12)) / 0.10);
                    return vis > 0.02 ? (
                      <circle key={`bpd-${i}`} cx={width * fx} cy={height * (0.54 - 0.06 * Math.sin(fx * Math.PI))} r={u * 0.009 * vis} fill="#F4F8FC" opacity={0.9 * vis} />
                    ) : null;
                  })
                : null}
            </svg>
          </div>

          {renderHero("blueprint", boatX + wobX, boatY + wobY, -3 * Math.cos(routeP * Math.PI), 1.02)}

          {/* ONE crisp corner hand bleeding cleanly off the top-right edge (no floating bottom-left arm!) */}
          {CONFIG.showHands && handR && handIn > 0.02 ? (
            <img
              src={handR}
              style={{
                position: "absolute",
                left: Math.round(width * 0.88 - handSize * 0.36 + (1 - handIn) * u * 0.30),
                top: Math.round(-handSize * 0.12),
                width: handSize * 0.92,
                height: handSize * 0.92,
                objectFit: "contain",
                transform: `rotate(${8 - wobR}deg)`,
                pointerEvents: "none",
              }}
            />
          ) : null}
        </div>
        {flickOverlay}
        <div style={{ position: "absolute", inset: 0, background: "radial-gradient(ellipse at 32% 24%, rgba(255,255,255,0.06) 0%, transparent 58%, rgba(8,14,24,0.34) 100%)", pointerEvents: "none" }} />
      </div>
    );
  }

  // ── MECHANIC 2: ROLLED PAPER TUNNEL (self-rolling tube, NO pointing finger!) ─
  if (CONFIG.mechanic === "roll-tunnel") {
    const rollP = easeInOut((p - 0.03) / 0.22);
    const boatP = easeInOut((p - 0.08) / 0.82);
    // Horizontal roll crossing top->bottom on 9:16, vertical roll crossing left->right on 16:9!
    const splitPos = isPortrait ? height * 0.50 : width * 0.50;
    const tubeSize = isPortrait ? height * 0.22 : width * 0.22;
    const boatX = isPortrait ? width * 0.50 : width * (0.12 + 0.76 * boatP);
    const boatY = isPortrait ? height * (0.14 + 0.72 * boatP) : height * 0.58;
    const gullP = clamp((boatP - 0.52) / 0.44);

    return (
      <div style={{ position: "relative", width, height, overflow: "hidden", background: CONFIG.paperCream }}>
        {/* Half 1: cyanotype blueprint world with real paper + white grid */}
        <div style={{ position: "absolute", left: 0, top: 0, width: isPortrait ? width : splitPos, height: isPortrait ? splitPos : height, backgroundColor: CONFIG.blueprintColor, overflow: "hidden" }}>
          {renderTex("blueBp", CONFIG.blueprintColor)}
          <svg width={isPortrait ? width : splitPos} height={isPortrait ? splitPos : height} viewBox={`0 0 ${isPortrait ? width : splitPos} ${isPortrait ? splitPos : height}`} style={{ position: "absolute", inset: 0 }}>
            {Array.from({ length: 12 }).map((_, i) => (
              <line key={`tgv-${i}`} x1={i * ((isPortrait ? width : splitPos) / 11)} y1={0} x2={i * ((isPortrait ? width : splitPos) / 11)} y2={height} stroke="rgba(242,246,250,0.16)" style={{ strokeWidth: i % 3 === 0 ? 1.4 : 0.7 }} />
            ))}
            {Array.from({ length: 14 }).map((_, i) => (
              <line key={`tgh-${i}`} x1={0} y1={i * ((isPortrait ? splitPos : height) / 13)} x2={width} y2={i * ((isPortrait ? splitPos : height) / 13)} stroke="rgba(242,246,250,0.16)" style={{ strokeWidth: i % 3 === 0 ? 1.4 : 0.7 }} />
            ))}
          </svg>
        </div>
        {/* Half 2: warm cream + textured sea-blue colour world */}
        <div style={{ position: "absolute", left: isPortrait ? 0 : splitPos, top: isPortrait ? splitPos : 0, width: isPortrait ? width : width - splitPos, height: isPortrait ? height - splitPos : height, backgroundColor: CONFIG.paperCream, overflow: "hidden" }}>
          {renderTex("cream", CONFIG.paperCream)}
        </div>
        <div style={{ position: "absolute", left: isPortrait ? 0 : splitPos, right: 0, top: isPortrait ? splitPos + height * 0.10 : boatY - height * 0.04, bottom: 0, backgroundColor: CONFIG.seaColor, overflow: "hidden" }}>
          {renderTex("blueSea", CONFIG.seaColor)}
        </div>

        {/* Boat clipped cleanly inside each half so blueprint -> full colour happens INSIDE tunnel! */}
        <div style={{ position: "absolute", inset: 0, clipPath: isPortrait ? `inset(0 0 ${height - splitPos}px 0)` : `inset(0 ${width - splitPos}px 0 0)` }}>
          {renderHero("blueprint", boatX + wobX, boatY + wobY, Math.sin(stopIdx * 0.7) * 2.5, 1.04)}
        </div>
        <div style={{ position: "absolute", inset: 0, clipPath: isPortrait ? `inset(${splitPos}px 0 0 0)` : `inset(0 0 0 ${splitPos}px)` }}>
          {renderHero("color", boatX + wobX, boatY + wobY, Math.sin(stopIdx * 0.7) * 2.5, 1.04)}
        </div>

        {/* Extra paper life: gulls + accent dots bursting out as boat exits in full colour */}
        {CONFIG.event === "tunnel-gulls" && gullP > 0.02 ? (
          <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
            {[0, 1].map((g) => {
              const gx = isPortrait ? width * (0.34 + g * 0.30) : splitPos + tubeSize * 0.4 + gullP * width * (0.28 + g * 0.08);
              const gy = isPortrait ? splitPos + tubeSize * 0.4 + gullP * height * (0.20 + g * 0.08) : height * (0.34 - g * 0.10) - Math.sin(gullP * Math.PI) * u * 0.05;
              const flap = (stopIdx + g) % 2 === 0 ? -9 : 8;
              return (
                <g key={`tg-${g}`} transform={`translate(${gx}, ${gy})`} opacity={clamp(gullP * 3)}>
                  <polygon points={`0,0 -26,${-12 + flap} -6,-8`} fill="#F4EEE1" stroke={CONFIG.ink} style={{ strokeWidth: 1.8 }} />
                  <polygon points={`0,0 26,${-14 + flap * 0.8} 6,-8`} fill="#E2D5BC" stroke={CONFIG.ink} style={{ strokeWidth: 1.8 }} />
                </g>
              );
            })}
            {[0, 1, 2, 3].map((i) => (
              <circle
                key={`td-${i}`}
                cx={isPortrait ? width * (0.25 + i * 0.16) : splitPos + tubeSize * 0.4 + gullP * width * (0.14 + i * 0.06)}
                cy={isPortrait ? splitPos + tubeSize * 0.4 + gullP * height * (0.12 + i * 0.05) : height * (0.48 + (i % 2 === 0 ? -0.10 : 0.08))}
                r={u * 0.008 * clamp(gullP * 4)}
                fill={i % 2 === 0 ? CONFIG.accent : "#F4EEE1"}
              />
            ))}
          </svg>
        ) : null}

        {/* Cast cylindrical shadow */}
        <div
          style={{
            position: "absolute",
            left: isPortrait ? 0 : splitPos - tubeSize * 0.56 + 22,
            top: isPortrait ? splitPos - tubeSize * 0.56 + 20 : 0,
            width: isPortrait ? width : tubeSize * 1.15,
            height: isPortrait ? tubeSize * 1.15 : height,
            background: isPortrait
              ? "linear-gradient(180deg, rgba(16,12,8,0.0), rgba(16,12,8,0.42) 36%, rgba(16,12,8,0.42) 64%, rgba(16,12,8,0.0))"
              : "linear-gradient(90deg, rgba(16,12,8,0.0), rgba(16,12,8,0.42) 36%, rgba(16,12,8,0.42) 64%, rgba(16,12,8,0.0))",
            transform: isPortrait ? `scaleX(${rollP})` : `scaleY(${rollP})`,
            transformOrigin: isPortrait ? "0% 50%" : "50% 0%",
          }}
        />
        {/* Curved rolled paper tube (cylindrical lighting + recessed arch on both 16:9 and 9:16) */}
        <div
          style={{
            position: "absolute",
            left: isPortrait ? 0 : splitPos - tubeSize * 0.5,
            top: isPortrait ? splitPos - tubeSize * 0.5 : 0,
            width: isPortrait ? width : tubeSize,
            height: isPortrait ? tubeSize : height,
            backgroundColor: CONFIG.paperCream,
            transform: isPortrait ? `scaleX(${rollP})` : `scaleY(${rollP})`,
            transformOrigin: isPortrait ? "0% 50%" : "50% 0%",
            boxShadow: isPortrait ? "0 -12px 26px rgba(10,16,24,0.36), 0 16px 28px rgba(10,16,24,0.36)" : "-12px 0 26px rgba(10,16,24,0.36), 16px 0 28px rgba(10,16,24,0.36)",
            overflow: "hidden",
          }}
        >
          {renderTex("creamCrisp", CONFIG.paperCream)}
          <div
            style={{
              position: "absolute",
              left: 0,
              top: 0,
              width: "100%",
              height: "100%",
              background: isPortrait
                ? "linear-gradient(180deg, rgba(52,38,22,0.42) 0%, rgba(255,252,244,0.68) 28%, rgba(255,252,244,0.20) 52%, rgba(52,38,22,0.32) 86%, rgba(28,18,10,0.55) 100%)"
                : "linear-gradient(90deg, rgba(52,38,22,0.42) 0%, rgba(255,252,244,0.68) 28%, rgba(255,252,244,0.20) 52%, rgba(52,38,22,0.32) 86%, rgba(28,18,10,0.55) 100%)",
            }}
          />
          {!isPortrait ? (
            <div
              style={{
                position: "absolute",
                left: 0,
                right: 0,
                top: boatY - u * 0.18,
                height: u * 0.23,
                borderRadius: "48% 48% 0 0",
                background: "linear-gradient(180deg, rgba(22,18,14,0.42) 0%, rgba(28,22,16,0.18) 52%, rgba(28,22,16,0.04) 100%)",
                boxShadow: "inset 0 10px 18px rgba(18,12,6,0.34)",
                borderTop: "2.5px solid rgba(255,252,244,0.72)",
              }}
            />
          ) : (
            <div
              style={{
                position: "absolute",
                left: boatX - u * 0.20,
                bottom: 0,
                width: u * 0.40,
                height: tubeSize * 0.56,
                borderRadius: "48% 48% 0 0",
                background: "linear-gradient(180deg, rgba(22,18,14,0.44) 0%, rgba(28,22,16,0.20) 54%, rgba(28,22,16,0.04) 100%)",
                boxShadow: "inset 0 10px 18px rgba(18,12,6,0.34)",
                borderTop: "2.5px solid rgba(255,252,244,0.72)",
              }}
            />
          )}
        </div>

        {flickOverlay}
        <div style={{ position: "absolute", inset: 0, background: "radial-gradient(ellipse at 30% 24%, rgba(255,248,228,0.06) 0%, transparent 58%, rgba(22,16,10,0.30) 100%)", pointerEvents: "none" }} />
      </div>
    );
  }

  // ── MECHANIC 3: HARBOUR GRID (clean waves + paper fish + lighthouse beacon!) ─
  const routeP = easeInOut((p - 0.04) / 0.88);
  const boatX = width * (0.18 + 0.50 * routeP);
  const horizonY = Math.round(height * 0.58);
  const fishP = clamp((p - 0.28) / 0.44);
  const beaconOp = 0.22 + 0.14 * Math.sin(stopIdx * 0.7);

  return (
    <div style={{ position: "relative", width, height, overflow: "hidden", background: "#D7DFD4" }}>
      <div style={{ position: "absolute", left: 0, top: 0, width, height, backgroundColor: "#E0E4D8", overflow: "hidden" }}>
        {renderTex("cream", "#E0E4D8")}
        <div style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%", background: "rgba(182, 204, 178, 0.28)" }} />
      </div>
      <div style={{ position: "absolute", inset: 0, transform: `translate(${isPortrait ? 0 : camX}px, ${camY}px)` }}>
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0, opacity: 0.28 }}>
          {Array.from({ length: 28 }).map((_, i) => (
            <line key={`sgv-${i}`} x1={i * (width / 27)} y1={0} x2={i * (width / 27)} y2={height} stroke="#4C6658" style={{ strokeWidth: 1.0 }} />
          ))}
          {Array.from({ length: 18 }).map((_, i) => (
            <line key={`sgh-${i}`} x1={0} y1={i * (height / 17)} x2={width} y2={i * (height / 17)} stroke="#4C6658" style={{ strokeWidth: 1.0 }} />
          ))}
        </svg>

        {/* Textured paper sea + leaping fish + lighthouse beam cone */}
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
          <defs>
            <clipPath id="paper-harbour-sea">
              <polygon points={`${-40 - Math.round(routeP * 60)},${Math.round(horizonY + height * 0.03)} ${Math.round(width * 0.14)},${Math.round(horizonY)} ${Math.round(width * 0.32)},${Math.round(horizonY + height * 0.035)} ${Math.round(width * 0.48)},${Math.round(horizonY - height * 0.005)} ${Math.round(width * 0.66)},${Math.round(horizonY + height * 0.035)} ${Math.round(width * 0.84)},${Math.round(horizonY)} ${width + 60},${Math.round(horizonY + height * 0.03)} ${width + 60},${height + 40} -60,${height + 40}`} />
            </clipPath>
          </defs>
          {CONFIG.event === "fish-beacon" ? (
            <>
              {/* Warm cut-out paper beam cone when a landmark is configured */}
              {CONFIG.landmark ? (
                <polygon points={`${width * (CONFIG.landmark.beaconX || 0.86)},${horizonY + u * (CONFIG.landmark.beaconY || -0.21)} ${width * 0.42},${horizonY - u * 0.34} ${width * 0.42},${horizonY - u * 0.08}`} fill={`rgba(246, 222, 152, ${beaconOp.toFixed(3)})`} />
              ) : null}
              {fishP > 0.02 && fishP < 0.98 ? (
                <g transform={`translate(${width * (0.44 + 0.14 * fishP)}, ${horizonY + height * 0.10 - Math.sin(fishP * Math.PI) * u * 0.14}) rotate(${-48 + fishP * 100})`}>
                  <polygon points="-22,0 -40,-12 -36,12" fill={CONFIG.accent} stroke={CONFIG.ink} style={{ strokeWidth: 2 }} />
                  <ellipse cx={0} cy={0} rx={24} ry={11} fill="#F4EEE1" stroke={CONFIG.ink} style={{ strokeWidth: 2 }} />
                </g>
              ) : null}
            </>
          ) : null}
          <polygon points={`-60,${Math.round(horizonY + height * 0.015)} ${width + 60},${Math.round(horizonY + height * 0.015)} ${width + 60},${height + 40} -60,${height + 40}`} fill="rgba(18,32,42,0.18)" />
          <g clipPath="url(#paper-harbour-sea)">
            {texUrl("blueSea") ? <image href={texUrl("blueSea")} x={-60} y={Math.round(horizonY - 20)} width={width + 120} height={Math.round(height * 0.56)} preserveAspectRatio="xMidYMid slice" /> : <rect x={-60} y={Math.round(horizonY - 20)} width={width + 120} height={Math.round(height * 0.56)} fill={CONFIG.seaColor} />}
          </g>
        </svg>

        {/* Optional folded destination landmark card from CONFIG.landmark */}
        {CONFIG.landmark ? (
          <div
            style={{
              position: "absolute",
              right: width * 0.07,
              top: horizonY - u * 0.27,
              width: u * 0.15,
              height: u * 0.26,
              backgroundColor: CONFIG.paperCream,
              overflow: "hidden",
              transform: `rotate(${2.2 + wobR * 0.5}deg)`,
              boxShadow: "10px 14px 22px rgba(24,18,12,0.32)",
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              padding: u * 0.016,
            }}
          >
            {renderTex("creamCrisp", CONFIG.paperCream)}
            {CONFIG.landmark.imageKey && texUrl(CONFIG.landmark.imageKey) ? (
              <img src={texUrl(CONFIG.landmark.imageKey)} style={{ position: "relative", width: "100%", height: "100%", objectFit: "contain", pointerEvents: "none" }} />
            ) : (
              <svg width="100%" height="92%" viewBox={CONFIG.landmark.viewBox || "0 0 100 130"} style={{ position: "relative" }}>
                {(CONFIG.landmark.elements || []).map((el, i) => {
                  const fill = el.fill === "accent" ? CONFIG.accent : el.fill === "ink" ? CONFIG.ink : el.fill;
                  const stroke = el.stroke === "accent" ? CONFIG.accent : el.stroke === "ink" ? CONFIG.ink : el.stroke;
                  const sw = el.strokeWidth ? { strokeWidth: el.strokeWidth } : undefined;
                  if (el.kind === "rect") return <rect key={`lm-${i}`} x={el.x} y={el.y} width={el.width} height={el.height} fill={fill} stroke={stroke} style={sw} />;
                  if (el.kind === "path") return <path key={`lm-${i}`} d={el.d} fill={fill || "none"} stroke={stroke} style={sw} />;
                  if (el.kind === "circle") return <circle key={`lm-${i}`} cx={el.cx} cy={el.cy} r={el.r} fill={fill} stroke={stroke} style={sw} />;
                  return <polygon key={`lm-${i}`} points={el.points} fill={fill} stroke={stroke} style={sw} />;
                })}
              </svg>
            )}
          </div>
        ) : null}

        {renderHero("color", boatX + wobX, horizonY + height * 0.06 + Math.sin(stopIdx * 0.7) * u * 0.010, Math.sin(stopIdx * 0.65) * 2.4, 1.04)}
      </div>
      {flickOverlay}
      <div style={{ position: "absolute", inset: 0, background: "radial-gradient(ellipse at 32% 24%, rgba(255,248,228,0.06) 0%, transparent 58%, rgba(24,28,22,0.28) 100%)", pointerEvents: "none" }} />
    </div>
  );
}
