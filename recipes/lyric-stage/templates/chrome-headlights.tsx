// size: 1920x1080 or 1080x1920
// Lyric Stage: Finale — gigantic 3D beveled metallic chrome letters lit by blazing car headlights
// in a concrete underground garage, with animated golden-amber volumetric headlight flare and kinetic zoom-streak exit.
// Modes:
// - 'headlights-build': garage silhouette with twin car headlights flaring bright (pre-drop silence breath).
// - 'chrome-finale': giant beveled chrome-accent display words swapping on the beat + headlight bloom + zoom-out streak.
// Edit CONFIG only.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, frame, fps = 30, width, height, assets = {} }) {
  const CONFIG = {
    mode: "chrome-finale", // 'headlights-build' | 'chrome-finale'
    accent: "#E6202C", // metallic chrome face hue (all bevels, rims & glows derived)
    headlightColor: "#FFD684", // warm twin car headlight beam
    font: "Archivo Black",
    // Beat-synced finale words (swaps hard on beat)
    cues: [
      { word: "STAY", at: 0.00 },
      { word: "LOUD", at: 0.50 },
    ],
    exitStart: 1.12, // when kinetic radial/vertical zoom-streak whip-out begins
    edgeSafe: "full-figure", // 'cover' | 'full-figure'
    showFloorShadow: true,
    floorShadowY: 0.91,
    performerScale: 0.96,
    performerX: 0.0,
    performerY: 0.02,
    performerAlignY: 0.22,
    duration: 1.767,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const isPortrait = height > width;
  const unit = Math.min(width, height);
  const t = Math.max(0, time);
  const dur = Math.max(0.1, C.duration);
  const grainSeed = (frame % 24) + 1;

  const inExit = C.mode === "chrome-finale" && t >= C.exitStart;

  const getCue = (st) => {
    let cur = C.cues[0] || { word: "LOUD", at: 0 };
    for (let i = 0; i < C.cues.length; i++) {
      if (st >= C.cues[i].at) cur = C.cues[i];
    }
    return cur;
  };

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
      let imgY = (height - imgH) * (C.performerAlignY ?? 0.22) + (C.performerY || 0) * height;
      imgX = Math.min(0, Math.max(width - imgW, imgX));
      imgY = Math.min(0, Math.max(height - imgH, imgY));
      return { imgX, imgY, imgW, imgH };
    }
    const containScale = isPortrait ? (height * 0.72) / ah : coverScale;
    const imgW = aw * containScale * (C.performerScale || 0.96);
    const imgH = ah * containScale * (C.performerScale || 0.96);
    const imgX = (width - imgW) / 2 + px * width;
    const imgY = (height - imgH) + (C.performerY || 0) * height;
    return { imgX, imgY, imgW, imgH };
  };

  // Giant 3D beveled metallic chrome SVG word lit by car headlights
  const renderChromeWord = (word, st, cueAt, fastMode) => {
    const clean = String(word || "LOUD").toUpperCase();
    const dt = Math.max(0, st - cueAt);
    const slamP = Math.min(1, dt / 0.14);
    const slamEase = 1 - Math.pow(1 - slamP, 3);
    const slamScale = 1.16 - 0.16 * slamEase;

    const maxW = width * 0.92;
    const baseFont = Math.round(unit * (isPortrait ? 0.30 : 0.33));
    const charW = 0.72;
    const rawW = Math.max(1, clean.length) * baseFont * charW;
    const fontSize = rawW > maxW ? Math.max(42, Math.floor(baseFont * (maxW / rawW))) : baseFont;
    const svgW = width;
    const svgH = Math.ceil(fontSize * 1.55);
    const depthOffset = Math.max(6, Math.round(fontSize * 0.042));
    const rimStroke = Math.max(4, Math.round(fontSize * 0.032));
    const outerStroke = Math.max(10, Math.round(fontSize * 0.085));

    const sheenX = ((st * 0.85) % 1.4) - 0.2;

    return (
      <svg
        width={svgW}
        height={svgH}
        viewBox={`0 0 ${svgW} ${svgH}`}
        style={{
          overflow: "visible",
          display: "block",
          transform: `scale(${slamScale})`,
          filter: fastMode
            ? "none"
            : `drop-shadow(0 16px 28px rgba(0,0,0,0.82)) drop-shadow(0 0 ${Math.round(fontSize * 0.12)}px color-mix(in srgb, ${C.accent} 55%, transparent))`,
        }}
      >
        <defs>
          <linearGradient id="chromeFace" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor={`color-mix(in srgb, ${C.accent} 62%, #FFFFFF)`} />
            <stop offset="22%" stopColor={C.accent} />
            <stop offset="52%" stopColor={`color-mix(in srgb, ${C.accent} 68%, #1C0408)`} />
            <stop offset="76%" stopColor={C.accent} />
            <stop offset="100%" stopColor={`color-mix(in srgb, ${C.accent} 44%, #0B0204)`} />
          </linearGradient>
          <linearGradient id="chromeRim" x1={`${Math.round(sheenX * 100)}%`} y1="0%" x2={`${Math.round((sheenX + 0.45) * 100)}%`} y2="100%">
            <stop offset="0%" stopColor="#94A3B8" />
            <stop offset="32%" stopColor="#FFFFFF" />
            <stop offset="52%" stopColor={C.headlightColor} />
            <stop offset="78%" stopColor="#CBD5E1" />
            <stop offset="100%" stopColor="#475569" />
          </linearGradient>
          <linearGradient id="chromeSheen" x1="0" y1="0" x2="1" y2="0.2">
            <stop offset={Math.max(0, sheenX - 0.18)} stopColor="rgba(255,255,255,0)" />
            <stop offset={Math.max(0, Math.min(1, sheenX))} stopColor="rgba(255,244,214,0.62)" />
            <stop offset={Math.min(1, sheenX + 0.18)} stopColor="rgba(255,255,255,0)" />
          </linearGradient>
        </defs>

        <text
          x={svgW / 2}
          y={svgH / 2 + depthOffset}
          fill="#120508"
          stroke="#120508"
          style={{
            fontFamily: `"${C.font}", "Anton", Inter, sans-serif`,
            fontWeight: 400,
            fontSize,
            textAnchor: "middle",
            dominantBaseline: "central",
            strokeWidth: outerStroke,
            strokeLinejoin: "round",
            letterSpacing: "-0.02em",
          }}
        >
          {clean}
        </text>
        <text
          x={svgW / 2}
          y={svgH / 2}
          fill="url(#chromeRim)"
          stroke="url(#chromeRim)"
          style={{
            fontFamily: `"${C.font}", "Anton", Inter, sans-serif`,
            fontWeight: 400,
            fontSize,
            textAnchor: "middle",
            dominantBaseline: "central",
            strokeWidth: rimStroke * 2.1,
            strokeLinejoin: "round",
            letterSpacing: "-0.02em",
          }}
        >
          {clean}
        </text>
        <text
          x={svgW / 2}
          y={svgH / 2}
          fill="url(#chromeFace)"
          style={{
            fontFamily: `"${C.font}", "Anton", Inter, sans-serif`,
            fontWeight: 400,
            fontSize,
            textAnchor: "middle",
            dominantBaseline: "central",
            letterSpacing: "-0.02em",
          }}
        >
          {clean}
        </text>
        <text
          x={svgW / 2}
          y={svgH / 2}
          fill="url(#chromeSheen)"
          style={{
            fontFamily: `"${C.font}", "Anton", Inter, sans-serif`,
            fontWeight: 400,
            fontSize,
            textAnchor: "middle",
            dominantBaseline: "central",
            letterSpacing: "-0.02em",
          }}
        >
          {clean}
        </text>
      </svg>
    );
  };

  const renderScene = (st) => {
    const su = Math.min(1, Math.max(0, st) / dur);
    const exitP = C.mode === "chrome-finale" && st >= C.exitStart
      ? Math.min(1, (st - C.exitStart) / Math.max(0.15, dur - C.exitStart))
      : 0;
    const exitExpo = Math.pow(exitP, 2.4);

    const camScale = C.mode === "headlights-build"
      ? 1.0 + 0.08 * su
      : 1.02 + 0.04 * su + exitExpo * 0.42;
    const stretchY = C.mode === "chrome-finale" ? 1 + exitExpo * 0.52 : 1;

    const beamIntensity = C.mode === "headlights-build"
      ? 0.58 + 0.42 * Math.pow(su, 1.4)
      : 0.90 + 0.08 * Math.sin(st * 16);

    const cue = getCue(st);
    const perfRect = assets.performer ? computePerformerRect(assets.performer) : null;
    const shadowX = width * (0.5 + (isPortrait ? 0 : (C.performerX || 0)));
    const shadowY = height * (C.floorShadowY || 0.91);
    const beamY = isPortrait ? "56%" : "58%";
    const lx = isPortrait ? "28%" : "34%";
    const rx = isPortrait ? "72%" : "66%";

    return (
      <div
        style={{
          ...A,
          inset: 0,
          width,
          height,
          transform: `scaleX(${camScale}) scaleY(${camScale * stretchY})`,
          transformOrigin: "50% 52%",
        }}
      >
        {/* LAYER 1: Concrete parking garage — clearly visible pillars, beams & bays behind the headlights */}
        {assets.set ? (
          <img
            src={assets.set.url}
            style={{
              ...A,
              inset: 0,
              width: "100%",
              height: "100%",
              objectFit: "cover",
              filter: "brightness(0.72) contrast(1.16) saturate(0.95)",
            }}
          />
        ) : (
          <div
            style={{
              ...A,
              inset: 0,
              background: "linear-gradient(180deg, #241d20 0%, #16181e 58%, #0e1014 100%)",
            }}
          />
        )}

        {/* Red underground garage ceiling glow + subtle floor bounce */}
        <div
          style={{
            ...A,
            inset: 0,
            background: `radial-gradient(ellipse at 18% 16%, color-mix(in srgb, ${C.accent} 46%, transparent) 0%, transparent 38%),
                         radial-gradient(ellipse at 82% 16%, color-mix(in srgb, ${C.accent} 46%, transparent) 0%, transparent 38%),
                         linear-gradient(180deg, rgba(18,8,10,0.22) 0%, rgba(12,12,16,0.04) 48%, rgba(8,8,12,0.44) 100%)`,
          }}
        />

        {/* Twin Blazing Car Headlights + Feathered Anamorphic Flare */}
        <div
          style={{
            ...A,
            inset: 0,
            zIndex: 8,
            background: `radial-gradient(ellipse 26% 36% at ${lx} ${beamY}, #FFFFFF 0%, ${C.headlightColor} 16%, color-mix(in srgb, ${C.headlightColor} 46%, transparent) 38%, color-mix(in srgb, ${C.headlightColor} 14%, transparent) 62%, transparent 82%),
                         radial-gradient(ellipse 26% 36% at ${rx} ${beamY}, #FFFFFF 0%, ${C.headlightColor} 16%, color-mix(in srgb, ${C.headlightColor} 46%, transparent) 38%, color-mix(in srgb, ${C.headlightColor} 14%, transparent) 62%, transparent 82%),
                         radial-gradient(ellipse 48% 3.5% at 50% ${beamY}, rgba(255,255,255,0.86) 0%, color-mix(in srgb, ${C.headlightColor} 56%, transparent) 44%, transparent 88%)`,
            opacity: beamIntensity,
          }}
        />

        {/* Contact shadow on concrete floor under performer's boots */}
        {assets.performer && C.showFloorShadow ? (
          <div
            style={{
              ...A,
              left: shadowX - unit * 0.22,
              top: shadowY - unit * 0.036,
              width: unit * 0.44,
              height: unit * 0.076,
              borderRadius: "50%",
              background: "radial-gradient(ellipse at 50% 50%, rgba(4,4,6,0.78) 0%, rgba(4,4,6,0.36) 50%, transparent 78%)",
              zIndex: 13,
              pointerEvents: "none",
            }}
          />
        ) : null}

        {/* LAYER 2: Integrated backlit performer standing in front of headlights (eroded+softened matte, warm headlight wrap INSIDE matte ONLY, ZERO outer glow) */}
        {assets.performer && perfRect ? (
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ ...A, inset: 0, width: "100%", height: "100%", zIndex: 15, pointerEvents: "none" }}
          >
            <defs>
              <filter id="chromePersonInt" colorInterpolationFilters="sRGB" x="0%" y="0%" width="100%" height="100%">
                <feMorphology in="SourceAlpha" operator="erode" radius="1.5" result="eroded" />
                <feGaussianBlur in="eroded" stdDeviation="0.9" result="softAlpha" />
                <feComponentTransfer in="SourceGraphic" result="graded">
                  <feFuncR type="linear" slope="1.05" intercept="0.024" />
                  <feFuncG type="linear" slope="1.02" intercept="0.020" />
                  <feFuncB type="linear" slope="0.99" intercept="0.016" />
                </feComponentTransfer>
                <feComposite in="graded" in2="softAlpha" operator="in" result="cleanPerson" />
                {/* Strong warm golden headlight wrap strictly INSIDE edges of matte */}
                <feComponentTransfer in="softAlpha" result="invAlpha">
                  <feFuncA type="table" tableValues="1 0" />
                </feComponentTransfer>
                <feGaussianBlur in="invAlpha" stdDeviation="16" result="invBlur" />
                <feFlood floodColor={C.headlightColor} floodOpacity="0.52" result="hlFlood" />
                <feComposite in="hlFlood" in2="invBlur" operator="in" result="hlRaw" />
                <feComposite in="hlRaw" in2="softAlpha" operator="in" result="hlIn" />
                <feBlend in="cleanPerson" in2="hlIn" mode="screen" result="litPerson" />
                <feComposite in="litPerson" in2="softAlpha" operator="in" />
              </filter>

              <filter id="chromeMatteMask" colorInterpolationFilters="sRGB" x="0%" y="0%" width="100%" height="100%">
                <feMorphology in="SourceAlpha" operator="erode" radius="1.5" result="eroded" />
                <feGaussianBlur in="eroded" stdDeviation="0.9" result="softAlpha" />
                <feFlood floodColor="#FFFFFF" floodOpacity="1" result="w" />
                <feComposite in="w" in2="softAlpha" operator="in" />
              </filter>
              <mask id="chromePersonMask" maskUnits="userSpaceOnUse" x="0" y="0" width={width} height={height}>
                <image
                  href={assets.performer.url}
                  x={perfRect.imgX}
                  y={perfRect.imgY}
                  width={perfRect.imgW}
                  height={perfRect.imgH}
                  preserveAspectRatio="xMidYMid slice"
                  filter="url(#chromeMatteMask)"
                />
              </mask>
              <linearGradient id="chromeKeyGrad" x1="50%" y1="65%" x2="50%" y2="0%">
                <stop offset="0%" stopColor={C.headlightColor} stopOpacity="0.34" />
                <stop offset="55%" stopColor={C.accent} stopOpacity="0.16" />
                <stop offset="100%" stopColor={C.accent} stopOpacity="0.06" />
              </linearGradient>
            </defs>

            <image
              href={assets.performer.url}
              x={perfRect.imgX}
              y={perfRect.imgY}
              width={perfRect.imgW}
              height={perfRect.imgH}
              preserveAspectRatio="xMidYMid slice"
              filter="url(#chromePersonInt)"
            />

            <rect
              x="0"
              y="0"
              width={width}
              height={height}
              fill="url(#chromeKeyGrad)"
              mask="url(#chromePersonMask)"
              style={{ mixBlendMode: "soft-light" }}
            />
          </svg>
        ) : null}

        {/* LAYER 3: Gigantic 3D Beveled Metallic Chrome Word anchored across lower legs so face & dancing arms stay 100% free */}
        {C.mode === "chrome-finale" ? (
          <div
            style={{
              ...A,
              inset: 0,
              display: "flex",
              alignItems: "flex-end",
              justifyContent: "center",
              paddingBottom: Math.round(height * (isPortrait ? 0.16 : 0.05)),
              boxSizing: "border-box",
              zIndex: 25,
              transform: exitP > 0 ? `scaleX(${1 + exitExpo * 0.25}) scaleY(${1 + exitExpo * 1.35})` : "none",
              opacity: Math.max(0, 1 - Math.pow(exitP / 0.62, 1.5)),
            }}
          >
            {renderChromeWord(cue.word, st, cue.at, inExit)}
          </div>
        ) : null}

        {/* Volumetric warm headlight haze wrapping OVER the performer & chrome letters */}
        <div
          style={{
            ...A,
            inset: 0,
            zIndex: 30,
            pointerEvents: "none",
            background: `radial-gradient(ellipse at 50% 60%, color-mix(in srgb, ${C.headlightColor} 28%, transparent) 0%, transparent 56%)`,
            mixBlendMode: "screen",
            opacity: beamIntensity * 0.85,
          }}
        />

        {/* Shared subtle film grain (skipped during exit MotionBlur) */}
        {!inExit ? (
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ ...A, inset: 0, zIndex: 34, pointerEvents: "none", opacity: 0.048, mixBlendMode: "overlay" }}
          >
            <filter id="chromeGrain" x="0%" y="0%" width="100%" height="100%">
              <feTurbulence type="fractalNoise" baseFrequency="0.78" numOctaves="2" seed={grainSeed} />
              <feColorMatrix type="saturate" values="0" />
            </filter>
            <rect x="0" y="0" width={width} height={height} filter="url(#chromeGrain)" />
          </svg>
        ) : null}

        {/* Kinetic vertical metallic light-streak curtain during closing zoom exit */}
        {exitP > 0.05 ? (
          <div
            style={{
              ...A,
              inset: 0,
              zIndex: 38,
              background: `linear-gradient(90deg, rgba(14,12,14,0.96) 0%, rgba(128,44,46,0.72) 18%, rgba(210,165,148,0.82) 34%, rgba(244,234,224,0.92) 48%, rgba(255,244,228,0.96) 53%, rgba(196,132,118,0.82) 68%, rgba(132,42,46,0.74) 84%, rgba(14,12,14,0.96) 100%)`,
              opacity: Math.min(0.96, Math.pow(exitP, 0.95)),
            }}
          />
        ) : null}
      </div>
    );
  };

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: "hidden", background: "#0e0c10" }}>
      <MotionBlur time={t} fps={fps} shutter={inExit ? 180 : 0} samples={inExit ? 12 : 1} render={renderScene} />
    </div>
  );
}
