// size: 1920x1080 or 1080x1920
// Lyric Stage: Glossy puffy vinyl pop-sticker lettering in a neon arcade/dance floor.
// Modes:
// - 'scatter': tilted puffy sticker words popping and bouncing around a dancer on every beat.
// - 'feet-beat': glowing neon dance-pad floor cut pulsing on the beat.
// - 'hero-behind': gigantic 2-line puffy sticker words blooming BEHIND a performer (split cleanly around body for full readability).
// Edit CONFIG only.

export default function Graphic({ time, frame, fps = 30, width, height, assets = {} }) {
  const CONFIG = {
    mode: "scatter", // 'scatter' | 'feet-beat' | 'hero-behind'
    accent: "#FF5EB8", // neon pink outer glow & pad pulse (all shades derived)
    secondaryAccent: "#38BDF8", // electric cyan rim light
    font: "Rubik",
    // Used in 'scatter' mode: each sticker pops at `at` seconds with elastic bounce
    stickers: [
      { word: "POP", at: 0.25, x: 0.22, y: 0.56, rot: -10, scale: 1.0, behind: false },
      { word: "POP", at: 0.65, x: 0.50, y: 0.26, rot: 4, scale: 1.04, behind: true },
      { word: "POP", at: 1.05, x: 0.78, y: 0.56, rot: 9, scale: 1.0, behind: false },
    ],
    // Used in 'hero-behind' mode (2 huge lines behind performer, split left/right of body when 2+ words)
    heroLines: ["FEEL THE", "RUSH NOW"],
    heroPopAt: 0.68,
    beatInterval: 0.40,
    edgeSafe: "full-figure", // 'cover' | 'full-figure'
    showFloorShadow: true,
    floorShadowY: 0.90,
    performerScale: 0.94,
    performerX: 0.0,
    performerY: 0.02,
    performerAlignY: 0.14,
    duration: 1.767,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const isPortrait = height > width;
  const unit = Math.min(width, height);
  const t = Math.max(0, time);
  const dur = Math.max(0.1, C.duration);
  const u = Math.min(1, t / dur);
  const grainSeed = (frame % 24) + 1;

  // Beat pulse envelope (peaks on every beatInterval, sharp expo decay)
  const beatPhase = (t % C.beatInterval) / C.beatInterval;
  const beatPulse = Math.exp(-beatPhase * 6.5);

  const backOut = (p) => {
    const x = Math.max(0, Math.min(1, p));
    const c1 = 2.2;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(x - 1, 3) + c1 * Math.pow(x - 1, 2);
  };

  // Edge-safe performer rect inside SVG viewBox
  const computePerformerRect = (asset) => {
    const aw = Math.max(1, asset.width || 1920);
    const ah = Math.max(1, asset.height || 1080);
    const coverScale = Math.max(width / aw, height / ah);
    if (C.edgeSafe === "cover") {
      const reqScale = Math.max(1.0, C.performerScale || 1.0, 1 + 2 * Math.abs(C.performerX || 0));
      const imgW = aw * coverScale * reqScale;
      const imgH = ah * coverScale * reqScale;
      let imgX = (width - imgW) / 2 + (C.performerX || 0) * width;
      let imgY = (height - imgH) * (C.performerAlignY ?? 0.14) + (C.performerY || 0) * height;
      imgX = Math.min(0, Math.max(width - imgW, imgX));
      imgY = Math.min(0, Math.max(height - imgH, imgY));
      return { imgX, imgY, imgW, imgH };
    }
    const containScale = isPortrait ? (height * 0.74) / ah : coverScale;
    const imgW = aw * containScale * (C.performerScale || 0.94);
    const imgH = ah * containScale * (C.performerScale || 0.94);
    const imgX = (width - imgW) / 2 + (C.performerX || 0) * width;
    const imgY = (height - imgH) + (C.performerY || 0) * height;
    return { imgX, imgY, imgW, imgH };
  };

  // Reusable glossy puffy vinyl sticker SVG word renderer
  const renderPuffyWord = (word, fontSize, maxBoxW, keyId, extraStyle = {}) => {
    const clean = String(word || "").toUpperCase();
    const estW = Math.max(1, clean.length) * fontSize * 0.80 + fontSize * 0.44;
    const fittedFont = estW > maxBoxW ? Math.max(22, Math.floor(fontSize * (maxBoxW / estW))) : fontSize;
    const svgW = Math.ceil(Math.max(clean.length * fittedFont * 0.78 + fittedFont * 0.9, fittedFont * 2.2));
    const svgH = Math.ceil(fittedFont * 1.55);
    const outerStroke = Math.max(8, Math.round(fittedFont * 0.22));
    const darkStroke = Math.max(5, Math.round(fittedFont * 0.125));
    const glowId = `pufglow-${keyId}`;
    const gradId = `pufgrad-${keyId}`;

    return (
      <svg
        width={svgW}
        height={svgH}
        viewBox={`0 0 ${svgW} ${svgH}`}
        style={{ overflow: "visible", display: "block", ...extraStyle }}
      >
        <defs>
          <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="#FFFFFF" />
            <stop offset="68%" stopColor="#FFF7FC" />
            <stop offset="100%" stopColor={`color-mix(in srgb, ${C.accent} 22%, #FFFFFF)`} />
          </linearGradient>
          <filter id={glowId} x="-35%" y="-35%" width="170%" height="170%">
            <feGaussianBlur stdDeviation={Math.max(4, Math.round(fittedFont * 0.08))} />
          </filter>
        </defs>
        <text
          x={svgW / 2}
          y={svgH / 2 + fittedFont * 0.06}
          fill={C.accent}
          stroke={C.accent}
          filter={`url(#${glowId})`}
          style={{
            fontFamily: `"${C.font}", "Fredoka", Inter, sans-serif`,
            fontWeight: 900,
            fontSize: fittedFont,
            textAnchor: "middle",
            dominantBaseline: "central",
            strokeWidth: outerStroke * 1.15,
            strokeLinejoin: "round",
            strokeLinecap: "round",
            opacity: 0.78,
          }}
        >
          {clean}
        </text>
        <text
          x={svgW / 2}
          y={svgH / 2 + fittedFont * 0.06}
          fill={C.accent}
          stroke={C.accent}
          style={{
            fontFamily: `"${C.font}", "Fredoka", Inter, sans-serif`,
            fontWeight: 900,
            fontSize: fittedFont,
            textAnchor: "middle",
            dominantBaseline: "central",
            strokeWidth: outerStroke,
            strokeLinejoin: "round",
            strokeLinecap: "round",
          }}
        >
          {clean}
        </text>
        <text
          x={svgW / 2}
          y={svgH / 2 + fittedFont * 0.06}
          fill="#18111E"
          stroke="#18111E"
          style={{
            fontFamily: `"${C.font}", "Fredoka", Inter, sans-serif`,
            fontWeight: 900,
            fontSize: fittedFont,
            textAnchor: "middle",
            dominantBaseline: "central",
            strokeWidth: darkStroke,
            strokeLinejoin: "round",
            strokeLinecap: "round",
          }}
        >
          {clean}
        </text>
        <text
          x={svgW / 2}
          y={svgH / 2 + fittedFont * 0.06}
          fill={`url(#${gradId})`}
          style={{
            fontFamily: `"${C.font}", "Fredoka", Inter, sans-serif`,
            fontWeight: 900,
            fontSize: fittedFont,
            textAnchor: "middle",
            dominantBaseline: "central",
          }}
        >
          {clean}
        </text>
      </svg>
    );
  };

  // Mode: 'feet-beat' (lit neon dance-floor rhythm shot)
  if (C.mode === "feet-beat") {
    const camScale = 1.04 + 0.05 * beatPulse + 0.04 * u;
    const activePad = Math.floor(t / C.beatInterval) % 4;
    const padColors = [C.accent, C.secondaryAccent, `color-mix(in srgb, ${C.accent} 50%, ${C.secondaryAccent})`, C.accent];
    return (
      <div style={{ ...A, inset: 0, width, height, overflow: "hidden", background: "#090b18" }}>
        <div
          style={{
            ...A,
            inset: 0,
            transform: `scale(${camScale})`,
            transformOrigin: "50% 56%",
          }}
        >
          {assets.performer ? (
            <img
              src={assets.performer.url}
              style={{
                ...A,
                inset: 0,
                width: "100%",
                height: "100%",
                objectFit: "cover",
                filter: "brightness(1.02) contrast(1.18) saturate(1.22)",
              }}
            />
          ) : (
            <div
              style={{
                ...A,
                inset: 0,
                background: `radial-gradient(circle at 50% 60%, color-mix(in srgb, ${padColors[activePad]} 40%, #10142a), #070914 78%)`,
              }}
            />
          )}
          <div
            style={{
              ...A,
              left: 0,
              right: 0,
              bottom: 0,
              height: height * 0.44,
              background: `radial-gradient(ellipse at 50% 72%, color-mix(in srgb, ${padColors[activePad]} ${Math.round(30 + beatPulse * 35)}%, transparent) 0%, transparent 68%)`,
              mixBlendMode: "screen",
            }}
          />
          <div
            style={{
              ...A,
              inset: 0,
              background: "radial-gradient(ellipse at 50% 52%, transparent 56%, rgba(4,5,14,0.48) 100%)",
            }}
          />
        </div>
      </div>
    );
  }

  // Shared camera motion for 'scatter' and 'hero-behind'
  const camScale = C.mode === "hero-behind"
    ? 1.0 + 0.055 * u + 0.015 * beatPulse
    : 1.0 + 0.045 * u + 0.012 * beatPulse;
  const camRot = Math.sin(t * 2.6) * 0.50;

  const perfRect = assets.performer ? computePerformerRect(assets.performer) : null;
  const shadowX = width * (0.5 + (C.performerX || 0));
  const shadowY = height * (C.floorShadowY || 0.90);

  const renderStickerItem = (s, idx) => {
    if (t < s.at) return null;
    const dt = t - s.at;
    const popP = Math.min(1, dt / 0.24);
    const sc = backOut(popP) * (s.scale ?? 1);
    const squash = dt < 0.26 ? Math.sin((dt / 0.26) * Math.PI * 2) * (1 - dt / 0.26) * 0.14 : 0;
    const bobY = Math.sin(dt * 6.5 + idx * 1.3) * unit * 0.008;
    const baseFont = Math.round(unit * (isPortrait ? 0.108 : 0.132));
    const maxW = width * (isPortrait ? 0.42 : 0.34);
    const cleanLen = Math.max(1, String(s.word || "").length);
    const estRawW = cleanLen * baseFont * 0.80 + baseFont * 0.44;
    const fittedF = estRawW > maxW ? Math.max(22, Math.floor(baseFont * (maxW / estRawW))) : baseFont;
    const estHalfW = (cleanLen * fittedF * 0.80 + fittedF * 0.44) * (s.scale ?? 1) * 0.56;
    const edgePad = width * 0.055;
    const minX = Math.min(0.45, (estHalfW + edgePad) / width);
    const safeX = Math.max(minX, Math.min(1 - minX, s.x));
    const staggerY = isPortrait ? (((idx % 3) - 1) * 0.085) : 0;

    return (
      <div
        key={`stk-${idx}`}
        style={{
          ...A,
          left: `${safeX * 100}%`,
          top: `${(s.y + staggerY) * 100}%`,
          transform: `translate(-50%, -50%) translateY(${bobY}px) rotate(${s.rot || 0}deg) scaleX(${sc * (1 + squash)}) scaleY(${sc * (1 - squash)})`,
          zIndex: s.behind ? 12 : 28,
        }}
      >
        {renderPuffyWord(s.word, baseFont, maxW, `s${idx}`)}
      </div>
    );
  };

  // Hero-behind 2 huge lines: split 2-word lines cleanly around the center performer so EVERY word is 100% readable!
  const heroPopP = C.mode === "hero-behind" && t >= C.heroPopAt ? Math.min(1, (t - C.heroPopAt) / 0.26) : 0;
  const heroScale = heroPopP > 0 ? backOut(heroPopP) : 0;
  const heroBaseFont = Math.round(unit * (isPortrait ? 0.165 : 0.172));
  const heroMaxFullW = width * (isPortrait ? 0.80 : 0.86);
  const heroMaxSideW = width * (isPortrait ? 0.42 : 0.29);

  const renderHeroRow = (line, li) => {
    const words = String(line || "").trim().split(/\s+/).filter(Boolean);
    if (assets.performer && !isPortrait && words.length >= 2) {
      const mid = Math.ceil(words.length / 2);
      const leftWord = words.slice(0, mid).join(" ");
      const rightWord = words.slice(mid).join(" ");
      return (
        <div
          key={`hl-${li}`}
          style={{
            width: "96%",
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
          }}
        >
          {renderPuffyWord(leftWord, heroBaseFont, heroMaxSideW, `heroL${li}`)}
          {renderPuffyWord(rightWord, heroBaseFont, heroMaxSideW, `heroR${li}`)}
        </div>
      );
    }
    return (
      <div key={`hl-${li}`}>
        {renderPuffyWord(line, heroBaseFont, heroMaxFullW, `hero${li}`)}
      </div>
    );
  };

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: "hidden", background: "#0c0f22" }}>
      <div
        style={{
          ...A,
          inset: 0,
          transform: `scale(${camScale}) rotate(${camRot}deg)`,
          transformOrigin: "50% 50%",
        }}
      >
        {/* LAYER 1: Neon arcade / club set */}
        {assets.set ? (
          <img
            src={assets.set.url}
            style={{
              ...A,
              inset: 0,
              width: "100%",
              height: "100%",
              objectFit: "cover",
              filter: C.mode === "hero-behind"
                ? "brightness(0.66) contrast(1.14) saturate(1.24) blur(3px)"
                : "brightness(0.76) contrast(1.14) saturate(1.20)",
            }}
          />
        ) : (
          <div
            style={{
              ...A,
              inset: 0,
              background: `radial-gradient(ellipse at 50% 42%, color-mix(in srgb, ${C.accent} 34%, #161a38), #090c1a 78%)`,
            }}
          />
        )}

        {/* Electric neon pink & cyan ambient atmosphere */}
        <div
          style={{
            ...A,
            inset: 0,
            background: `radial-gradient(circle at 22% 72%, color-mix(in srgb, ${C.secondaryAccent} 24%, transparent) 0%, transparent 46%),
                         radial-gradient(circle at 78% 34%, color-mix(in srgb, ${C.accent} ${Math.round(22 + beatPulse * 16)}%, transparent) 0%, transparent 48%),
                         linear-gradient(180deg, rgba(10,12,26,0.28) 0%, rgba(10,12,24,0.06) 50%, rgba(8,10,20,0.48) 100%)`,
          }}
        />

        {/* Glowing arcade dance floor rim at bottom in scatter mode */}
        {C.mode === "scatter" ? (
          <div
            style={{
              ...A,
              left: "12%",
              right: "12%",
              bottom: -height * 0.04,
              height: height * 0.16,
              borderRadius: "50%",
              background: `radial-gradient(ellipse at 50% 50%, color-mix(in srgb, ${C.accent} ${Math.round(38 + beatPulse * 24)}%, transparent) 0%, color-mix(in srgb, ${C.secondaryAccent} 22%, transparent) 48%, transparent 72%)`,
              zIndex: 6,
            }}
          />
        ) : null}

        {/* LAYER 2 (BEHIND performer): behind-stickers or huge 2-line hero-behind */}
        {C.mode === "scatter" ? C.stickers.filter((s) => s.behind).map((s, i) => renderStickerItem(s, i)) : null}

        {C.mode === "hero-behind" && heroScale > 0 ? (
          <div
            style={{
              ...A,
              inset: 0,
              display: "flex",
              flexDirection: "column",
              alignItems: "center",
              justifyContent: "space-between",
              padding: `${Math.round(height * (isPortrait ? 0.10 : 0.05))}px 0 ${Math.round(height * (isPortrait ? 0.24 : 0.35))}px`,
              boxSizing: "border-box",
              transform: `scale(${heroScale})`,
              zIndex: 12,
            }}
          >
            {(C.heroLines || []).slice(0, 2).map((line, li) => renderHeroRow(line, li))}
          </div>
        ) : null}

        {/* Contact shadow on arcade floor when full-figure feet are visible */}
        {assets.performer && C.showFloorShadow && C.mode === "scatter" ? (
          <div
            style={{
              ...A,
              left: shadowX - unit * 0.19,
              top: shadowY - unit * 0.032,
              width: unit * 0.38,
              height: unit * 0.070,
              borderRadius: "50%",
              background: "radial-gradient(ellipse at 50% 50%, rgba(4,4,12,0.74) 0%, rgba(4,4,12,0.34) 48%, transparent 76%)",
              zIndex: 18,
              pointerEvents: "none",
            }}
          />
        ) : null}

        {/* LAYER 3: Integrated cut-out dancer (eroded+softened matte, bright eyes/skin, neon wrap INSIDE matte ONLY, ZERO outer glow, ZERO hue shift) */}
        {assets.performer && perfRect ? (
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ ...A, inset: 0, width: "100%", height: "100%", zIndex: 20, pointerEvents: "none" }}
          >
            <defs>
              <filter id="arcadePersonInt" colorInterpolationFilters="sRGB" x="0%" y="0%" width="100%" height="100%">
                <feMorphology in="SourceAlpha" operator="erode" radius="1.5" result="eroded" />
                <feGaussianBlur in="eroded" stdDeviation="0.9" result="softAlpha" />
                {/* Natural well-lit skin with lifted shadow floor so faces & eyes shine clearly */}
                <feComponentTransfer in="SourceGraphic" result="graded">
                  <feFuncR type="linear" slope="1.12" intercept="0.026" />
                  <feFuncG type="linear" slope="1.09" intercept="0.022" />
                  <feFuncB type="linear" slope="1.10" intercept="0.028" />
                </feComponentTransfer>
                <feComposite in="graded" in2="softAlpha" operator="in" result="cleanPerson" />
                {/* Neon pink right-side rim wrap strictly INSIDE matte */}
                <feComponentTransfer in="softAlpha" result="invAlpha">
                  <feFuncA type="table" tableValues="1 0" />
                </feComponentTransfer>
                <feGaussianBlur in="invAlpha" stdDeviation="15" result="invBlur" />
                <feOffset in="invBlur" dx="-8" dy="4" result="pinkRimMask" />
                <feFlood floodColor={C.accent} floodOpacity="0.34" result="pinkFlood" />
                <feComposite in="pinkFlood" in2="pinkRimMask" operator="in" result="pinkRaw" />
                <feComposite in="pinkRaw" in2="softAlpha" operator="in" result="pinkIn" />
                {/* Electric cyan left-side rim wrap strictly INSIDE matte */}
                <feOffset in="invBlur" dx="8" dy="4" result="cyanRimMask" />
                <feFlood floodColor={C.secondaryAccent} floodOpacity="0.26" result="cyanFlood" />
                <feComposite in="cyanFlood" in2="cyanRimMask" operator="in" result="cyanRaw" />
                <feComposite in="cyanRaw" in2="softAlpha" operator="in" result="cyanIn" />
                <feBlend in="cleanPerson" in2="pinkIn" mode="screen" result="lit1" />
                <feBlend in="lit1" in2="cyanIn" mode="screen" result="lit2" />
                <feComposite in="lit2" in2="softAlpha" operator="in" />
              </filter>

              <filter id="arcadeMatteMask" colorInterpolationFilters="sRGB" x="0%" y="0%" width="100%" height="100%">
                <feMorphology in="SourceAlpha" operator="erode" radius="1.5" result="eroded" />
                <feGaussianBlur in="eroded" stdDeviation="0.9" result="softAlpha" />
                <feFlood floodColor="#FFFFFF" floodOpacity="1" result="w" />
                <feComposite in="w" in2="softAlpha" operator="in" />
              </filter>
              <mask id="arcadePersonMask" maskUnits="userSpaceOnUse" x="0" y="0" width={width} height={height}>
                <image
                  href={assets.performer.url}
                  x={perfRect.imgX}
                  y={perfRect.imgY}
                  width={perfRect.imgW}
                  height={perfRect.imgH}
                  preserveAspectRatio="xMidYMid slice"
                  filter="url(#arcadeMatteMask)"
                />
              </mask>
              <linearGradient id="arcadeKeyGrad" x1="0%" y1="20%" x2="100%" y2="30%">
                <stop offset="0%" stopColor={C.secondaryAccent} stopOpacity="0.28" />
                <stop offset="50%" stopColor={C.accent} stopOpacity="0.06" />
                <stop offset="100%" stopColor={C.accent} stopOpacity="0.34" />
              </linearGradient>
            </defs>

            <image
              href={assets.performer.url}
              x={perfRect.imgX}
              y={perfRect.imgY}
              width={perfRect.imgW}
              height={perfRect.imgH}
              preserveAspectRatio="xMidYMid slice"
              filter="url(#arcadePersonInt)"
            />

            {/* Soft neon cyan/pink club lighting gradient strictly INSIDE matte */}
            <rect
              x="0"
              y="0"
              width={width}
              height={height}
              fill="url(#arcadeKeyGrad)"
              mask="url(#arcadePersonMask)"
              style={{ mixBlendMode: "soft-light" }}
            />
          </svg>
        ) : null}

        {/* Subtle neon club haze passing IN FRONT of the dancer */}
        <div
          style={{
            ...A,
            inset: 0,
            zIndex: 24,
            pointerEvents: "none",
            background: `radial-gradient(circle at 82% 28%, color-mix(in srgb, ${C.accent} 18%, transparent) 0%, transparent 46%),
                         radial-gradient(circle at 18% 72%, color-mix(in srgb, ${C.secondaryAccent} 16%, transparent) 0%, transparent 46%)`,
            mixBlendMode: "screen",
          }}
        />

        {/* LAYER 4 (IN FRONT of dancer): foreground bouncing stickers */}
        {C.mode === "scatter" ? C.stickers.filter((s) => !s.behind).map((s, i) => renderStickerItem(s, i + 50)) : null}

        {/* Soft vignette */}
        <div
          style={{
            ...A,
            inset: 0,
            zIndex: 35,
            pointerEvents: "none",
            background: "radial-gradient(ellipse at 50% 48%, transparent 60%, rgba(4,6,16,0.40) 100%)",
          }}
        />

        {/* Shared subtle film grain matching person & set */}
        <svg
          width={width}
          height={height}
          viewBox={`0 0 ${width} ${height}`}
          style={{ ...A, inset: 0, zIndex: 38, pointerEvents: "none", opacity: 0.045, mixBlendMode: "overlay" }}
        >
          <filter id="arcadeGrain" x="0%" y="0%" width="100%" height="100%">
            <feTurbulence type="fractalNoise" baseFrequency="0.78" numOctaves="2" seed={grainSeed} />
            <feColorMatrix type="saturate" values="0" />
          </filter>
          <rect x="0" y="0" width={width} height={height} filter="url(#arcadeGrain)" />
        </svg>
      </div>
    </div>
  );
}
