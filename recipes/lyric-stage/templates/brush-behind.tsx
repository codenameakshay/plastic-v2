// size: 1920x1080 or 1080x1920
// Lyric Stage: Expressive white brush / calligraphic lettering in a moonlit blue-hour rooftop set,
// seated BEHIND the performer with readable offset/split placement so at most 1-2 letters are grazed.
// Modes:
// - 'wide-behind': wide horizontal calligraphic brush words gliding cleanly past an off-center performer.
// - 'bold-block': towering chunky brush-block words behind a full-body rooftop dancer + string lights.
// - 'float-script': delicate glowing hand-brushed calligraphy floating beside a night performer.
// Edit CONFIG only.

export default function Graphic({ time, frame, fps = 30, width, height, assets = {} }) {
  const CONFIG = {
    mode: "wide-behind", // 'wide-behind' | 'bold-block' | 'float-script'
    accent: "#7CB8FF", // cool moonlit rim / sky tint (all shades derived)
    warmBulb: "#FDE68A", // warm rooftop string-light bulbs
    inkColor: "#F8FAFC",
    fontWide: "Kaushan Script",
    fontBlock: "Permanent Marker",
    // Beat-synced word cues (seconds from clip start)
    cues: [
      { text: "BEAM", at: 0.22 },
      { text: "BRIGHT", at: 0.90 },
    ],
    // For 'float-script' mode, stacked lines appearing on beats
    floatLines: [
      { text: "echo", at: 0.85 },
      { text: "echo", at: 1.48 },
    ],
    showStringLights: true,
    showCornerMoon: false,
    edgeSafe: "cover", // 'cover' | 'full-figure'
    showFloorShadow: false,
    floorShadowY: 0.91,
    performerScale: 1.02,
    performerX: 0.16, // shift performer right so behind-head brush words read clearly on the left
    performerY: 0.0,
    performerAlignY: 0.10,
    duration: 2.467,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const isPortrait = height > width;
  const unit = Math.min(width, height);
  const t = Math.max(0, time);
  const dur = Math.max(0.1, C.duration);
  const u = Math.min(1, t / dur);
  const grainSeed = (frame % 24) + 1;

  // Smooth cinematic camera drift
  const camScale = 1.0 + 0.05 * u;
  const camX = Math.sin(t * 1.4) * unit * 0.004;
  const camY = Math.cos(t * 1.1) * unit * 0.0028;

  // Resolve active cue for wide-behind / bold-block
  let activeCue = null;
  for (let i = 0; i < C.cues.length; i++) {
    if (t >= C.cues[i].at) activeCue = C.cues[i];
  }
  const cueDt = activeCue ? Math.max(0, t - activeCue.at) : 0;
  const revealP = Math.min(1, cueDt / 0.24);
  const easeOut = 1 - Math.pow(1 - revealP, 3);

  // Edge-safe performer rect inside SVG viewBox
  const computePerformerRect = (asset) => {
    const aw = Math.max(1, asset.width || 1920);
    const ah = Math.max(1, asset.height || 1080);
    const coverScale = Math.max(width / aw, height / ah);
    const px = isPortrait ? 0 : (C.performerX || 0);
    if (C.edgeSafe === "cover") {
      const reqScale = Math.max(1.0, C.performerScale || 1.0, 1 + 2 * Math.abs(px));
      const imgW = aw * coverScale * reqScale;
      const imgH = ah * coverScale * reqScale;
      let imgX = (width - imgW) / 2 + px * width;
      let imgY = (height - imgH) * (C.performerAlignY ?? 0.10) + (C.performerY || 0) * height;
      imgX = Math.min(0, Math.max(width - imgW, imgX));
      imgY = Math.min(0, Math.max(height - imgH, imgY));
      return { imgX, imgY, imgW, imgH };
    }
    const containScale = isPortrait ? (height * 0.72) / ah : coverScale;
    const imgW = aw * containScale * (C.performerScale || 0.92);
    const imgH = ah * containScale * (C.performerScale || 0.92);
    const imgX = (width - imgW) / 2 + px * width;
    const imgY = (height - imgH) + (C.performerY || 0) * height;
    return { imgX, imgY, imgW, imgH };
  };

  // Auto-fit huge behind-head typography for 3..14 char words cleanly without blocking the middle!
  const activeText = activeCue ? activeCue.text : "";
  const isBlock = C.mode === "bold-block";
  const words = activeText.trim().split(/\s+/).filter(Boolean);
  const splitTwoWords = Boolean(isBlock && assets.performer && !isPortrait && words.length >= 2);
  const shiftLeftForReadability = Boolean(!splitTwoWords && assets.performer && !isPortrait && (C.performerX || 0) > 0.06);

  const targetMaxW = shiftLeftForReadability ? width * 0.68 : width * (isPortrait ? 0.84 : 0.90);
  const baseFont = Math.round(unit * (isBlock ? (isPortrait ? 0.24 : 0.30) : (isPortrait ? 0.22 : 0.29)));
  const charRatio = 0.80;
  const rawW = Math.max(1, activeText.length) * baseFont * charRatio;
  const fontSize = rawW > targetMaxW ? Math.max(30, Math.floor(baseFont * (targetMaxW / rawW))) : baseFont;

  // Decorative catenary rooftop string lights (warm fairy bulbs)
  const renderStringLights = () => {
    if (!C.showStringLights) return null;
    const bulbs = [];
    for (let i = 0; i < 15; i++) {
      const f = (i + 0.5) / 15;
      const sag = Math.sin(f * Math.PI) * height * 0.085;
      const bx = width * (-0.02 + f * 1.04);
      const by = height * (isPortrait ? 0.13 : 0.16) + sag;
      const twinkle = 0.74 + 0.26 * Math.sin(t * 5.2 + i * 1.7);
      bulbs.push({ bx, by, twinkle, r: Math.max(3, Math.round(unit * 0.0055)) });
    }
    return (
      <svg
        width={width}
        height={height}
        viewBox={`0 0 ${width} ${height}`}
        style={{ ...A, inset: 0, zIndex: 7, pointerEvents: "none" }}
      >
        <defs>
          <radialGradient id="bulbBokeh" cx="50%" cy="50%" r="50%">
            <stop offset="0%" stopColor="#FFFDF4" stopOpacity="0.98" />
            <stop offset="28%" stopColor={C.warmBulb} stopOpacity="0.62" />
            <stop offset="65%" stopColor={C.warmBulb} stopOpacity="0.20" />
            <stop offset="100%" stopColor={C.warmBulb} stopOpacity="0" />
          </radialGradient>
        </defs>
        <path
          d={`M ${-width * 0.02} ${height * (isPortrait ? 0.13 : 0.16)} Q ${width * 0.5} ${height * (isPortrait ? 0.24 : 0.27)} ${width * 1.02} ${height * (isPortrait ? 0.13 : 0.16)}`}
          fill="none"
          stroke="rgba(255,255,255,0.28)"
          style={{ strokeWidth: 1.6 }}
        />
        {bulbs.map((b, bi) => (
          <circle
            key={`bulb-${bi}`}
            cx={b.bx}
            cy={b.by}
            r={b.r * 5.4}
            fill="url(#bulbBokeh)"
            style={{ opacity: b.twinkle }}
          />
        ))}
      </svg>
    );
  };

  const moonR = Math.round(unit * (isPortrait ? 0.18 : 0.19));
  const perfRect = assets.performer ? computePerformerRect(assets.performer) : null;
  const shadowX = width * (0.5 + (isPortrait ? 0 : (C.performerX || 0)));
  const shadowY = height * (C.floorShadowY || 0.91);

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: "hidden", background: "#0d1a32" }}>
      <div
        style={{
          ...A,
          inset: 0,
          transform: `translate(${camX}px, ${camY}px) scale(${camScale})`,
          transformOrigin: "50% 48%",
        }}
      >
        {/* LAYER 1: Night rooftop skyline set — well-lit blue hour so rooftop ledge & city skyline read at a glance */}
        {assets.set ? (
          <img
            src={assets.set.url}
            style={{
              ...A,
              inset: 0,
              width: "100%",
              height: "100%",
              objectFit: "cover",
              filter: "brightness(0.88) contrast(1.08) saturate(1.12)",
            }}
          />
        ) : (
          <div
            style={{
              ...A,
              inset: 0,
              background: `radial-gradient(ellipse at 50% 25%, color-mix(in srgb, ${C.accent} 36%, #183058), #0b162a 78%)`,
            }}
          />
        )}

        {/* Blue-hour moonlit sky glow (bright twilight, NEVER crushed to black) */}
        <div
          style={{
            ...A,
            inset: 0,
            background: `radial-gradient(circle at 72% 18%, color-mix(in srgb, ${C.accent} 32%, transparent) 0%, transparent 48%),
                         linear-gradient(180deg, rgba(10,20,42,0.22) 0%, rgba(12,24,46,0.04) 52%, rgba(8,14,28,0.34) 100%)`,
          }}
        />

        {/* Optional corner moon in wide bold-block mode */}
        {C.showCornerMoon ? (
          <>
            <div
              style={{
                ...A,
                inset: 0,
                zIndex: 4,
                background: `radial-gradient(circle at ${isPortrait ? "76% 10%" : "76% 14%"}, color-mix(in srgb, ${C.accent} 44%, rgba(255,255,255,0.42)) 0%, color-mix(in srgb, ${C.accent} 16%, transparent) 24%, transparent 46%)`,
              }}
            />
            <div
              style={{
                ...A,
                right: width * 0.14,
                top: -moonR * 0.25,
                width: moonR * 2,
                height: moonR * 2,
                borderRadius: "50%",
                background: "radial-gradient(circle at 38% 36%, #ffffff 0%, #dce6f4 54%, #9bb0cc 88%, #6d819c 100%)",
                zIndex: 5,
              }}
            />
          </>
        ) : null}

        {renderStringLights()}

        {/* LAYER 2 (BEHIND performer): Wide expressive brush or Bold chunky block */}
        {(C.mode === "wide-behind" || C.mode === "bold-block") && activeText ? (
          splitTwoWords ? (
            <div
              style={{
                ...A,
                left: "4%",
                right: "4%",
                top: "52%",
                transform: "translateY(-50%)",
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
                zIndex: 12,
                pointerEvents: "none",
              }}
            >
              {(() => {
                const mid = Math.ceil(words.length / 2);
                const leftStr = words.slice(0, mid).join(" ");
                const rightStr = words.slice(mid).join(" ");
                const sideMaxW = width * 0.36;
                const sFont = Math.max(
                  34,
                  Math.min(
                    fontSize,
                    Math.floor(sideMaxW / Math.max(2.4, Math.max(leftStr.length, rightStr.length) * charRatio)),
                  ),
                );
                const commonText = {
                  fontFamily: `"${C.fontBlock}", "Playfair Display", serif`,
                  fontWeight: 400,
                  fontSize: sFont,
                  lineHeight: 0.95,
                  letterSpacing: "0.02em",
                  color: C.inkColor,
                  whiteSpace: "nowrap",
                  opacity: Math.min(1, revealP * 2.5),
                  textShadow: `0 0 ${Math.round(sFont * 0.16)}px color-mix(in srgb, ${C.accent} 42%, rgba(255,255,255,0.4)), 0 10px 24px rgba(0,0,0,0.52)`,
                };
                return (
                  <>
                    <div style={{ ...commonText, transform: `translateX(${(1 - easeOut) * width * 0.08}px) rotate(-1.5deg)` }}>
                      {leftStr}
                    </div>
                    <div style={{ ...commonText, transform: `translateX(${-(1 - easeOut) * width * 0.08}px) rotate(-1.5deg)` }}>
                      {rightStr}
                    </div>
                  </>
                );
              })()}
            </div>
          ) : (
            <div
              style={{
                ...A,
                inset: 0,
                display: "flex",
                alignItems: isPortrait ? "flex-start" : "center",
                justifyContent: shiftLeftForReadability ? "flex-start" : "center",
                paddingLeft: shiftLeftForReadability ? width * 0.055 : 0,
                paddingTop: isPortrait ? height * 0.22 : (isBlock ? height * 0.02 : height * 0.06),
                zIndex: 12,
                pointerEvents: "none",
              }}
            >
              <div
                style={{
                  fontFamily: `"${isBlock ? C.fontBlock : C.fontWide}", "Playfair Display", serif`,
                  fontWeight: 400,
                  fontSize,
                  lineHeight: 0.95,
                  letterSpacing: isBlock ? "0.02em" : "0.05em",
                  color: C.inkColor,
                  textAlign: shiftLeftForReadability ? "left" : "center",
                  whiteSpace: "nowrap",
                  opacity: Math.min(1, revealP * 2.5),
                  transform: `translateX(${shiftLeftForReadability ? (1 - easeOut) * width * 0.08 : 0}px) translateY(${(1 - easeOut) * unit * 0.04}px) scale(${0.92 + 0.08 * easeOut}) rotate(${isBlock ? -1.5 : -2}deg)`,
                  textShadow: `0 0 ${Math.round(fontSize * 0.16)}px color-mix(in srgb, ${C.accent} 42%, rgba(255,255,255,0.4)), 0 10px 24px rgba(0,0,0,0.52)`,
                  WebkitMaskImage: revealP < 0.98
                    ? `linear-gradient(90deg, #000 ${Math.round(easeOut * 105)}%, transparent ${Math.round(easeOut * 105 + 14)}%)`
                    : "none",
                  maskImage: revealP < 0.98
                    ? `linear-gradient(90deg, #000 ${Math.round(easeOut * 105)}%, transparent ${Math.round(easeOut * 105 + 14)}%)`
                    : "none",
                }}
              >
                {activeText}
              </div>
            </div>
          )
        ) : null}

        {/* Real concrete rooftop terrace floor & parapet ledge in 'bold-block' so full-figure dancer stands on a roof, never in mid-air */}
        {C.mode === "bold-block" ? (
          <div style={{ ...A, left: 0, right: 0, bottom: 0, height: height * (isPortrait ? 0.16 : 0.17), zIndex: 9, pointerEvents: "none" }}>
            {/* Subtle dark roof safety rail behind performer's ankles */}
            <div
              style={{
                ...A,
                left: 0,
                right: 0,
                top: -height * 0.065,
                height: height * 0.065,
                borderTop: "3px solid rgba(160,185,220,0.34)",
                borderBottom: "2px solid rgba(120,145,180,0.22)",
                background: "repeating-linear-gradient(90deg, rgba(22,30,46,0.68) 0px, rgba(22,30,46,0.68) 4px, transparent 4px, transparent 140px)",
              }}
            />
            {/* Concrete parapet coping lip catching cool moonlight */}
            <div
              style={{
                ...A,
                left: 0,
                right: 0,
                top: 0,
                height: Math.max(8, Math.round(unit * 0.012)),
                background: `linear-gradient(180deg, color-mix(in srgb, ${C.accent} 28%, #3c485e) 0%, #242c3b 100%)`,
                boxShadow: "0 -4px 16px rgba(4,8,16,0.55)",
              }}
            />
            {/* Solid rooftop concrete terrace deck */}
            <div
              style={{
                ...A,
                left: 0,
                right: 0,
                top: Math.max(8, Math.round(unit * 0.012)),
                bottom: 0,
                background: `radial-gradient(ellipse 64% 85% at 50% 0%, color-mix(in srgb, ${C.accent} 16%, #232b3a) 0%, #151b26 62%, #0e131c 100%)`,
              }}
            />
          </div>
        ) : null}

        {/* Contact shadow on rooftop floor when full-figure feet are visible */}
        {assets.performer && C.showFloorShadow ? (
          <div
            style={{
              ...A,
              left: shadowX - unit * 0.19,
              top: shadowY - unit * 0.032,
              width: unit * 0.38,
              height: unit * 0.070,
              borderRadius: "50%",
              background: "radial-gradient(ellipse at 50% 50%, rgba(4,8,18,0.72) 0%, rgba(4,8,18,0.32) 48%, transparent 76%)",
              zIndex: 18,
              pointerEvents: "none",
            }}
          />
        ) : null}

        {/* LAYER 3: Integrated cut-out performer (eroded+softened matte, cool moonlight + warm bulb wrap INSIDE matte ONLY, ZERO outer glow, ZERO hue-rotate) */}
        {assets.performer && perfRect ? (
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ ...A, inset: 0, width: "100%", height: "100%", zIndex: 20, pointerEvents: "none" }}
          >
            <defs>
              <filter id="rooftopPersonInt" colorInterpolationFilters="sRGB" x="0%" y="0%" width="100%" height="100%">
                <feMorphology in="SourceAlpha" operator="erode" radius="1.5" result="eroded" />
                <feGaussianBlur in="eroded" stdDeviation="0.9" result="softAlpha" />
                {/* Natural well-lit skin with cool night shadow floor — ZERO hue-rotate! */}
                <feComponentTransfer in="SourceGraphic" result="graded">
                  <feFuncR type="linear" slope="1.05" intercept="0.020" />
                  <feFuncG type="linear" slope="1.06" intercept="0.024" />
                  <feFuncB type="linear" slope="1.09" intercept="0.034" />
                </feComponentTransfer>
                <feComposite in="graded" in2="softAlpha" operator="in" result="cleanPerson" />
                {/* Cool moonlight rim wrap strictly INSIDE matte */}
                <feComponentTransfer in="softAlpha" result="invAlpha">
                  <feFuncA type="table" tableValues="1 0" />
                </feComponentTransfer>
                <feGaussianBlur in="invAlpha" stdDeviation="15" result="invBlur" />
                <feOffset in="invBlur" dx="-7" dy="7" result="moonRimMask" />
                <feFlood floodColor={C.accent} floodOpacity="0.34" result="moonFlood" />
                <feComposite in="moonFlood" in2="moonRimMask" operator="in" result="moonRaw" />
                <feComposite in="moonRaw" in2="softAlpha" operator="in" result="moonIn" />
                <feBlend in="cleanPerson" in2="moonIn" mode="screen" result="litPerson" />
                <feComposite in="litPerson" in2="softAlpha" operator="in" />
              </filter>

              <filter id="rooftopMatteMask" colorInterpolationFilters="sRGB" x="0%" y="0%" width="100%" height="100%">
                <feMorphology in="SourceAlpha" operator="erode" radius="1.5" result="eroded" />
                <feGaussianBlur in="eroded" stdDeviation="0.9" result="softAlpha" />
                <feFlood floodColor="#FFFFFF" floodOpacity="1" result="w" />
                <feComposite in="w" in2="softAlpha" operator="in" />
              </filter>
              <mask id="rooftopPersonMask" maskUnits="userSpaceOnUse" x="0" y="0" width={width} height={height}>
                <image
                  href={assets.performer.url}
                  x={perfRect.imgX}
                  y={perfRect.imgY}
                  width={perfRect.imgW}
                  height={perfRect.imgH}
                  preserveAspectRatio="xMidYMid slice"
                  filter="url(#rooftopMatteMask)"
                />
              </mask>
              <linearGradient id="rooftopKeyGrad" x1="85%" y1="0%" x2="15%" y2="85%">
                <stop offset="0%" stopColor={C.accent} stopOpacity="0.32" />
                <stop offset="48%" stopColor={C.warmBulb} stopOpacity="0.14" />
                <stop offset="100%" stopColor={C.accent} stopOpacity="0" />
              </linearGradient>
            </defs>

            <image
              href={assets.performer.url}
              x={perfRect.imgX}
              y={perfRect.imgY}
              width={perfRect.imgW}
              height={perfRect.imgH}
              preserveAspectRatio="xMidYMid slice"
              filter="url(#rooftopPersonInt)"
            />

            {/* Soft moonlit & warm string-light gradient strictly INSIDE matte */}
            <rect
              x="0"
              y="0"
              width={width}
              height={height}
              fill="url(#rooftopKeyGrad)"
              mask="url(#rooftopPersonMask)"
              style={{ mixBlendMode: "soft-light" }}
            />
          </svg>
        ) : null}

        {/* Subtle rooftop moonlight mist & warm bulb air-glow passing IN FRONT of the performer */}
        <div
          style={{
            ...A,
            inset: 0,
            zIndex: 24,
            pointerEvents: "none",
            background: `radial-gradient(circle at 75% 16%, color-mix(in srgb, ${C.accent} 20%, transparent) 0%, transparent 46%),
                         radial-gradient(ellipse 68% 18% at 50% 20%, color-mix(in srgb, ${C.warmBulb} 14%, transparent) 0%, transparent 65%)`,
            mixBlendMode: "screen",
          }}
        />

        {/* LAYER 4: Delicate floating calligraphic brush script in 'float-script' mode */}
        {C.mode === "float-script" ? (
          <div
            style={{
              ...A,
              right: isPortrait ? width * 0.08 : width * 0.09,
              top: isPortrait ? height * 0.18 : height * 0.24,
              display: "flex",
              flexDirection: "column",
              alignItems: "flex-end",
              gap: Math.round(unit * 0.015),
              zIndex: 26,
            }}
          >
            {(C.floatLines || []).map((fl, fi) => {
              if (t < fl.at) return null;
              const fp = Math.min(1, (t - fl.at) / 0.28);
              const fe = 1 - Math.pow(1 - fp, 3);
              const floatSize = Math.max(
                32,
                Math.min(
                  Math.round(unit * (isPortrait ? 0.115 : 0.112)),
                  Math.floor((width * (isPortrait ? 0.78 : 0.42)) / Math.max(3, fl.text.length * 0.54)),
                ),
              );
              const drift = Math.sin(t * 2.4 + fi * 1.5) * unit * 0.006;
              return (
                <div
                  key={`fl-${fi}`}
                  style={{
                    fontFamily: `"${C.fontWide}", "Playfair Display", serif`,
                    fontSize: floatSize,
                    lineHeight: 1.02,
                    color: "#FFFDF6",
                    opacity: fe,
                    transform: `translateY(${(1 - fe) * 18 + drift}px) rotate(${fi === 0 ? -4 : -2}deg)`,
                    textShadow: `0 0 ${Math.round(floatSize * 0.25)}px color-mix(in srgb, ${C.warmBulb} 55%, rgba(255,255,255,0.4)), 0 6px 18px rgba(0,0,0,0.62)`,
                  }}
                >
                  {fl.text}
                </div>
              );
            })}
          </div>
        ) : null}

        {/* Gentle blue-hour vignette */}
        <div
          style={{
            ...A,
            inset: 0,
            zIndex: 35,
            pointerEvents: "none",
            background: "radial-gradient(ellipse at 50% 46%, transparent 60%, rgba(5,10,22,0.38) 100%)",
          }}
        />

        {/* Shared subtle film grain matching person & set */}
        <svg
          width={width}
          height={height}
          viewBox={`0 0 ${width} ${height}`}
          style={{ ...A, inset: 0, zIndex: 38, pointerEvents: "none", opacity: 0.045, mixBlendMode: "overlay" }}
        >
          <filter id="rooftopGrain" x="0%" y="0%" width="100%" height="100%">
            <feTurbulence type="fractalNoise" baseFrequency="0.78" numOctaves="2" seed={grainSeed} />
            <feColorMatrix type="saturate" values="0" />
          </filter>
          <rect x="0" y="0" width={width} height={height} filter="url(#rooftopGrain)" />
        </svg>
      </div>
    </div>
  );
}
