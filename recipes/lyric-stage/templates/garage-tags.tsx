// size: 1920x1080 or 1080x1920
// Lyric Stage: Concrete underground garage street-tag lettering with heavy charcoal outline,
// whip-pan word streaks (MotionBlur), and one dramatic freeze-frame punch.
// Modes:
// - 'center-slam': bold 2-line outlined title slamming over headlight silhouette.
// - 'scatter-tags': angled street tags popping BEHIND the performer on exact beats.
// - 'whip-word': fast horizontal whip-pan streaking giant outlined word behind performer (MotionBlur).
// - 'strut-freeze': chunky outlined center word + crisp freeze-frame beat (uses optional assets.performerFreeze).
// Edit CONFIG only.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, frame, fps = 30, width, height, assets = {} }) {
  const CONFIG = {
    mode: "scatter-tags", // 'center-slam' | 'scatter-tags' | 'whip-word' | 'strut-freeze'
    accent: "#E11D2E", // underground garage red ceiling lamps
    headlightColor: "#FFD782",
    inkColor: "#FFFFFF",
    strokeColor: "#111216",
    font: "Archivo Black",
    // 'center-slam' lines
    slamLines: ["FULL", "SPEED"],
    slamAt: 0.05,
    // 'scatter-tags' callouts (behind performer)
    tags: [
      { lines: ["NO", "LIMITS"], at: 0.90, x: 0.20, y: 0.56, rot: -7, scale: 1.0 },
      { lines: ["CROWN"], at: 1.45, x: 0.80, y: 0.28, rot: 4, scale: 0.94 },
    ],
    // 'whip-word' streaking text
    whipWord: "ZOOM",
    // 'strut-freeze' hero word + freeze window
    strutWord: "STOMP",
    strutAt: 0.72,
    freezeStart: 1.32,
    freezeEnd: 1.82,
    edgeSafe: "cover", // 'cover' | 'full-figure'
    showFloorShadow: false,
    floorShadowY: 0.92,
    performerScale: 1.02,
    performerX: 0.0,
    performerY: 0.0,
    performerAlignY: 0.04,
    duration: 2.50,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const isPortrait = height > width;
  const unit = Math.min(width, height);
  const t = Math.max(0, time);
  const dur = Math.max(0.1, C.duration);
  const grainSeed = (frame % 24) + 1;

  const backOut = (p) => {
    const x = Math.max(0, Math.min(1, p));
    const c1 = 2.0;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(x - 1, 3) + c1 * Math.pow(x - 1, 2);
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
      let imgY = (height - imgH) * (C.performerAlignY ?? 0.04) + (C.performerY || 0) * height;
      imgX = Math.min(0, Math.max(width - imgW, imgX));
      imgY = Math.min(0, Math.max(height - imgH, imgY));
      return { imgX, imgY, imgW, imgH };
    }
    const containScale = isPortrait ? (height * 0.74) / ah : coverScale;
    const imgW = aw * containScale * (C.performerScale || 0.94);
    const imgH = ah * containScale * (C.performerScale || 0.94);
    const imgX = (width - imgW) / 2 + px * width;
    const imgY = C.performerAlignY === 0 ? 0 : (height - imgH) + (C.performerY || 0) * height;
    return { imgX, imgY, imgW, imgH };
  };

  // Heavy dark-outlined white street-tag SVG renderer
  const renderOutlinedWord = (linesArr, baseFont, maxBoxW, keyId) => {
    const cleanLines = (Array.isArray(linesArr) ? linesArr : [String(linesArr)]).map((s) => s.toUpperCase());
    let longest = 1;
    for (let i = 0; i < cleanLines.length; i++) {
      longest = Math.max(longest, cleanLines[i].length);
    }
    const rawW = longest * baseFont * 0.88 + baseFont * 0.45;
    const fontSize = rawW > maxBoxW ? Math.max(24, Math.floor(baseFont * (maxBoxW / rawW))) : baseFont;
    const lineH = Math.round(fontSize * 1.04);
    const strokeW = Math.max(8, Math.round(fontSize * 0.20));
    const svgW = Math.ceil(Math.max(longest * fontSize * 0.80 + strokeW * 3, fontSize * 2.4));
    const svgH = Math.ceil(cleanLines.length * lineH + strokeW * 3);

    return (
      <svg width={svgW} height={svgH} viewBox={`0 0 ${svgW} ${svgH}`} style={{ overflow: "visible", display: "block" }}>
        {cleanLines.map((ln, li) => {
          const yPos = strokeW * 1.5 + li * lineH + lineH * 0.5;
          return (
            <g key={`ow-${keyId}-${li}`}>
              <text
                x={svgW / 2 + Math.round(fontSize * 0.04)}
                y={yPos + Math.round(fontSize * 0.06)}
                fill="rgba(0,0,0,0.68)"
                stroke="rgba(0,0,0,0.68)"
                style={{
                  fontFamily: `"${C.font}", "Anton", Inter, sans-serif`,
                  fontWeight: 400,
                  fontSize,
                  textAnchor: "middle",
                  dominantBaseline: "central",
                  strokeWidth: strokeW * 1.12,
                  strokeLinejoin: "round",
                }}
              >
                {ln}
              </text>
              <text
                x={svgW / 2}
                y={yPos}
                fill={C.strokeColor}
                stroke={C.strokeColor}
                style={{
                  fontFamily: `"${C.font}", "Anton", Inter, sans-serif`,
                  fontWeight: 400,
                  fontSize,
                  textAnchor: "middle",
                  dominantBaseline: "central",
                  strokeWidth: strokeW,
                  strokeLinejoin: "round",
                }}
              >
                {ln}
              </text>
              <text
                x={svgW / 2}
                y={yPos}
                fill={C.inkColor}
                style={{
                  fontFamily: `"${C.font}", "Anton", Inter, sans-serif`,
                  fontWeight: 400,
                  fontSize,
                  textAnchor: "middle",
                  dominantBaseline: "central",
                }}
              >
                {ln}
              </text>
            </g>
          );
        })}
      </svg>
    );
  };

  const isWhip = C.mode === "whip-word";
  const freezeFlash = C.mode === "strut-freeze" && t >= C.freezeStart && t < C.freezeStart + 0.09
    ? Math.max(0, 1 - (t - C.freezeStart) / 0.09) * 0.24
    : 0;

  const renderScene = (st) => {
    const su = Math.min(1, Math.max(0, st) / dur);
    const freezeActive = C.mode === "strut-freeze" && st >= C.freezeStart && st <= C.freezeEnd;
    const freezeP = freezeActive ? (st - C.freezeStart) / Math.max(0.05, C.freezeEnd - C.freezeStart) : 0;

    let camX = 0;
    let camScale = 1.03 + 0.045 * su;
    if (isWhip) {
      const whipEase = st / dur;
      camX = (0.5 - whipEase) * width * 0.22;
      camScale = 1.16;
    } else if (freezeActive) {
      camScale = 1.10 + 0.03 * (1 - Math.pow(1 - freezeP, 3));
    }

    const perfAsset = freezeActive && assets.performerFreeze ? assets.performerFreeze : assets.performer;
    const perfRect = perfAsset ? computePerformerRect(perfAsset) : null;
    const shadowX = width * (0.5 + (isPortrait ? 0 : (C.performerX || 0)));
    const shadowY = height * (C.floorShadowY || 0.92);
    const offsetSlamLeft = Boolean(C.mode === "center-slam" && perfAsset && !isPortrait && (C.performerX || 0) > 0.06);

    return (
      <div
        style={{
          ...A,
          inset: 0,
          width,
          height,
          transform: `translateX(${camX}px) scale(${camScale})`,
          transformOrigin: "50% 48%",
        }}
      >
        {/* LAYER 1: Concrete underground parking garage — clearly lit so beams, columns & parking bays read at a glance */}
        {assets.set ? (
          <img
            src={assets.set.url}
            style={{
              ...A,
              inset: 0,
              width: "100%",
              height: "100%",
              objectFit: "cover",
              filter: freezeActive
                ? "brightness(0.78) contrast(1.22) saturate(0.75)"
                : "brightness(0.92) contrast(1.10) saturate(0.94)",
            }}
          />
        ) : (
          <div
            style={{
              ...A,
              inset: 0,
              background: "linear-gradient(180deg, #2d323b 0%, #1d2026 55%, #13151a 100%)",
            }}
          />
        )}

        {/* Overhead fluorescent concrete spill + red garage ceiling lamps (never crushing concrete to black) */}
        <div
          style={{
            ...A,
            inset: 0,
            background: `radial-gradient(ellipse 46% 24% at 50% 8%, rgba(226,236,248,0.22) 0%, transparent 65%),
                         radial-gradient(circle at 14% 20%, color-mix(in srgb, ${C.accent} 44%, transparent) 0%, transparent 32%),
                         radial-gradient(circle at 86% 20%, color-mix(in srgb, ${C.accent} 44%, transparent) 0%, transparent 32%),
                         linear-gradient(180deg, rgba(16,18,24,0.18) 0%, rgba(16,18,24,0.02) 48%, rgba(10,12,16,0.34) 100%)`,
          }}
        />

        {/* Twin car headlights glow behind silhouette in 'center-slam' */}
        {C.mode === "center-slam" ? (
          <div
            style={{
              ...A,
              inset: 0,
              zIndex: 6,
              background: `radial-gradient(ellipse 22% 30% at 33% 54%, #FFFFFF 0%, ${C.headlightColor} 20%, color-mix(in srgb, ${C.headlightColor} 40%, transparent) 46%, transparent 76%),
                           radial-gradient(ellipse 22% 30% at 67% 54%, #FFFFFF 0%, ${C.headlightColor} 20%, color-mix(in srgb, ${C.headlightColor} 40%, transparent) 46%, transparent 76%)`,
              opacity: 0.78,
            }}
          />
        ) : null}

        {/* LAYER 2 (BEHIND performer): 'center-slam', 'scatter-tags', OR 'whip-word' */}
        {C.mode === "center-slam" && st >= C.slamAt ? (
          <div
            style={{
              ...A,
              inset: 0,
              display: "flex",
              alignItems: isPortrait ? "flex-start" : "center",
              justifyContent: offsetSlamLeft ? "flex-start" : "center",
              paddingLeft: offsetSlamLeft ? width * 0.08 : 0,
              paddingTop: isPortrait ? height * 0.14 : 0,
              paddingBottom: isPortrait ? 0 : height * 0.10,
              zIndex: 12,
              transform: `scale(${backOut(Math.min(1, (st - C.slamAt) / 0.20))})`,
            }}
          >
            {renderOutlinedWord(C.slamLines, Math.round(unit * (isPortrait ? 0.165 : 0.185)), width * (offsetSlamLeft ? 0.52 : 0.78), "slam")}
          </div>
        ) : null}

        {C.mode === "scatter-tags" ? (
          <div style={{ ...A, inset: 0, zIndex: 12 }}>
            {(C.tags || []).map((tag, ti) => {
              if (st < tag.at) return null;
              const tp = Math.min(1, (st - tag.at) / 0.22);
              const tsc = backOut(tp) * (tag.scale ?? 1);
              const tagFont = Math.round(unit * (isPortrait ? 0.095 : 0.088));
              const tagMaxW = width * (isPortrait ? 0.72 : 0.36);
              const tagLines = (Array.isArray(tag.lines) ? tag.lines : [String(tag.lines || "")]).map((s) => s.toUpperCase());
              const tagLongest = Math.max(1, ...tagLines.map((s) => s.length));
              const tagRawW = tagLongest * tagFont * 0.88 + tagFont * 0.45;
              const tagFitFs = tagRawW > tagMaxW ? Math.max(24, Math.floor(tagFont * (tagMaxW / tagRawW))) : tagFont;
              const tagEstHalfW = (tagLongest * tagFitFs * 0.88 + tagFitFs * 0.45) * (tag.scale ?? 1) * 0.52;
              const tagEdgePad = width * 0.05;
              const tagMinX = Math.min(0.45, (tagEstHalfW + tagEdgePad) / width);
              const rawTagX = isPortrait ? (ti % 2 === 0 ? 0.44 : 0.56) : tag.x;
              const safeTagX = Math.max(tagMinX, Math.min(1 - tagMinX, rawTagX));
              return (
                <div
                  key={`tg-${ti}`}
                  style={{
                    ...A,
                    left: `${safeTagX * 100}%`,
                    top: `${tag.y * 100}%`,
                    transform: `translate(-50%, -50%) rotate(${tag.rot || 0}deg) scale(${tsc})`,
                  }}
                >
                  {renderOutlinedWord(tag.lines, tagFont, tagMaxW, `t${ti}`)}
                </div>
              );
            })}
          </div>
        ) : null}

        {isWhip ? (
          <div
            style={{
              ...A,
              left: width * (1.22 - 1.48 * su),
              top: isPortrait ? height * 0.30 : height * 0.28,
              transform: "translate(-50%, -50%) skewX(-8deg)",
              zIndex: 12,
            }}
          >
            {renderOutlinedWord([C.whipWord], Math.round(unit * (isPortrait ? 0.20 : 0.24)), width * 0.90, "whip")}
          </div>
        ) : null}

        {/* Contact shadow on concrete garage floor when full-figure feet are visible */}
        {perfAsset && C.showFloorShadow ? (
          <div
            style={{
              ...A,
              left: shadowX - unit * 0.20,
              top: shadowY - unit * 0.032,
              width: unit * 0.40,
              height: unit * 0.072,
              borderRadius: "50%",
              background: "radial-gradient(ellipse at 50% 50%, rgba(4,5,8,0.74) 0%, rgba(4,5,8,0.34) 48%, transparent 76%)",
              zIndex: 18,
              pointerEvents: "none",
            }}
          />
        ) : null}

        {/* LAYER 3: Integrated cut-out performer (eroded+softened matte, garage light INSIDE matte ONLY, ZERO outer glow, ZERO hue shift) */}
        {perfAsset && perfRect ? (
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ ...A, inset: 0, width: "100%", height: "100%", zIndex: 20, pointerEvents: "none" }}
          >
            <defs>
              <filter id="garagePersonInt" colorInterpolationFilters="sRGB" x="0%" y="0%" width="100%" height="100%">
                <feMorphology in="SourceAlpha" operator="erode" radius="1.5" result="eroded" />
                <feGaussianBlur in="eroded" stdDeviation="0.9" result="softAlpha" />
                <feComponentTransfer in="SourceGraphic" result="graded">
                  <feFuncR type="linear" slope={freezeActive ? "1.12" : "1.06"} intercept="0.022" />
                  <feFuncG type="linear" slope={freezeActive ? "1.10" : "1.05"} intercept="0.020" />
                  <feFuncB type="linear" slope={freezeActive ? "1.10" : "1.06"} intercept="0.024" />
                </feComponentTransfer>
                <feComposite in="graded" in2="softAlpha" operator="in" result="cleanPerson" />
                {/* Red overhead & headlight wrap strictly INSIDE matte */}
                <feComponentTransfer in="softAlpha" result="invAlpha">
                  <feFuncA type="table" tableValues="1 0" />
                </feComponentTransfer>
                <feGaussianBlur in="invAlpha" stdDeviation="14" result="invBlur" />
                <feOffset in="invBlur" dx="0" dy="8" result="rimMask" />
                <feFlood floodColor={C.mode === "center-slam" ? C.headlightColor : C.accent} floodOpacity="0.30" result="rimFlood" />
                <feComposite in="rimFlood" in2="rimMask" operator="in" result="rimRaw" />
                <feComposite in="rimRaw" in2="softAlpha" operator="in" result="rimIn" />
                <feBlend in="cleanPerson" in2="rimIn" mode="screen" result="litPerson" />
                <feComposite in="litPerson" in2="softAlpha" operator="in" />
              </filter>

              <filter id="garageMatteMask" colorInterpolationFilters="sRGB" x="0%" y="0%" width="100%" height="100%">
                <feMorphology in="SourceAlpha" operator="erode" radius="1.5" result="eroded" />
                <feGaussianBlur in="eroded" stdDeviation="0.9" result="softAlpha" />
                <feFlood floodColor="#FFFFFF" floodOpacity="1" result="w" />
                <feComposite in="w" in2="softAlpha" operator="in" />
              </filter>
              <mask id="garagePersonMask" maskUnits="userSpaceOnUse" x="0" y="0" width={width} height={height}>
                <image
                  href={perfAsset.url}
                  x={perfRect.imgX}
                  y={perfRect.imgY}
                  width={perfRect.imgW}
                  height={perfRect.imgH}
                  preserveAspectRatio="xMidYMid slice"
                  filter="url(#garageMatteMask)"
                />
              </mask>
              <linearGradient id="garageKeyGrad" x1="0%" y1="0%" x2="100%" y2="85%">
                <stop offset="0%" stopColor={C.accent} stopOpacity="0.28" />
                <stop offset="50%" stopColor="#DCE6F5" stopOpacity="0.10" />
                <stop offset="100%" stopColor={C.accent} stopOpacity="0.24" />
              </linearGradient>
            </defs>

            <image
              href={perfAsset.url}
              x={perfRect.imgX}
              y={perfRect.imgY}
              width={perfRect.imgW}
              height={perfRect.imgH}
              preserveAspectRatio="xMidYMid slice"
              filter="url(#garagePersonInt)"
            />

            <rect
              x="0"
              y="0"
              width={width}
              height={height}
              fill="url(#garageKeyGrad)"
              mask="url(#garagePersonMask)"
              style={{ mixBlendMode: "soft-light" }}
            />
          </svg>
        ) : null}

        {/* Subtle garage atmospheric red/headlight haze passing IN FRONT of the performer */}
        <div
          style={{
            ...A,
            inset: 0,
            zIndex: 24,
            pointerEvents: "none",
            background: `radial-gradient(circle at 14% 22%, color-mix(in srgb, ${C.accent} 16%, transparent) 0%, transparent 38%),
                         radial-gradient(circle at 86% 22%, color-mix(in srgb, ${C.accent} 16%, transparent) 0%, transparent 38%)`,
            mixBlendMode: "screen",
          }}
        />

        {/* LAYER 4 (IN FRONT of performer): 'strut-freeze' hero word */}
        {C.mode === "strut-freeze" && st >= C.strutAt ? (
          <div
            style={{
              ...A,
              inset: 0,
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              paddingTop: height * (isPortrait ? 0.14 : 0.08),
              zIndex: 28,
              transform: `scale(${backOut(Math.min(1, (st - C.strutAt) / 0.22)) * (freezeActive ? 1.06 : 1.0)}) rotate(${freezeActive ? -3.5 : -2}deg)`,
            }}
          >
            {renderOutlinedWord([C.strutWord], Math.round(unit * (isPortrait ? 0.175 : 0.185)), width * 0.74, "strut")}
          </div>
        ) : null}

        {/* Crisp micro-flash right on freeze lock frame */}
        {freezeFlash > 0.005 ? (
          <div style={{ ...A, inset: 0, background: "#FFFFFF", opacity: freezeFlash, zIndex: 36 }} />
        ) : null}

        {/* Gentle garage vignette */}
        <div
          style={{
            ...A,
            inset: 0,
            zIndex: 40,
            pointerEvents: "none",
            background: "radial-gradient(ellipse at 50% 48%, transparent 58%, rgba(6,7,10,0.42) 100%)",
          }}
        />

        {/* Shared subtle film grain (skipped during whip MotionBlur) */}
        {!isWhip ? (
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ ...A, inset: 0, zIndex: 42, pointerEvents: "none", opacity: 0.048, mixBlendMode: "overlay" }}
          >
            <filter id="garageGrain" x="0%" y="0%" width="100%" height="100%">
              <feTurbulence type="fractalNoise" baseFrequency="0.78" numOctaves="2" seed={grainSeed} />
              <feColorMatrix type="saturate" values="0" />
            </filter>
            <rect x="0" y="0" width={width} height={height} filter="url(#garageGrain)" />
          </svg>
        ) : null}
      </div>
    );
  };

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: "hidden", background: "#12141a" }}>
      <MotionBlur time={t} fps={fps} shutter={isWhip ? 180 : 0} samples={isWhip ? 14 : 1} render={renderScene} />
    </div>
  );
}
