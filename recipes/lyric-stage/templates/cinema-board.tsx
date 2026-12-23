// size: 1920x1080 or 1080x1920
// Lyric Stage: Illuminated brushed-steel cinema letter board in a warm retro diner.
// Words clack onto backlit horizontal rails on exact beats, seated BEHIND the cut-out performer.
// Framing modes: 'wide' | 'closeup' | 'medium'. Edit CONFIG only.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, frame, fps = 30, width, height, assets = {} }) {
  const CONFIG = {
    framing: "wide", // 'wide' | 'closeup' | 'medium'
    accent: "#E8A65D", // warm diner key / pendant glow
    boardGlow: "#EEF4FC", // cool backlit marquee acrylic
    inkColor: "#14161A", // letter tile ink
    font: "Oswald",
    // Each line can reveal token-by-token on exact beat seconds from clip start:
    cues: [
      { line: 0, text: "SHOW", at: 0.33 },
      { line: 0, text: "SHOW ME", at: 0.58 },
      { line: 1, text: "THAT", at: 0.70 },
      { line: 1, text: "THAT SPARK", at: 0.86 },
    ],
    // Optional icon badge appended after the last word (e.g. '★' or '♥' or '')
    badge: "",
    badgeAt: 1.85,
    // When true and a 2-word line sits behind a close-up performer, split words cleanly left/right of center
    splitAroundPerformer: false,
    // When true, pin two stacked lines into the open left third of the board beside a close-up performer
    leftOfPerformer: false,
    edgeSafe: "full-figure", // 'cover' (no source edge ever enters frame) | 'full-figure' (head-to-toe clip)
    showFloorShadow: true,
    floorShadowY: 0.90, // fraction of height where feet touch the floor
    performerScale: 0.88,
    performerX: 0.0, // horizontal offset fraction of width
    performerY: 0.04, // vertical offset fraction of height (clamped in 'cover' mode)
    performerAlignY: 0.18, // 0 = top-aligned (never clips top), 0.5 = center, 1 = bottom
    duration: 2.333,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const isPortrait = height > width;
  const unit = Math.min(width, height);
  const t = Math.max(0, time);
  const dur = Math.max(0.1, C.duration);
  const u = Math.min(1, t / dur);

  // Subtle handheld push-in & organic camera micro-float (never static)
  const camScale = C.framing === "closeup"
    ? 1.02 + 0.04 * u
    : C.framing === "medium"
      ? 1.01 + 0.045 * u
      : 1.0 + 0.038 * u;
  const camX = Math.sin(t * 2.1) * unit * 0.0028;
  const camY = Math.cos(t * 1.7) * unit * 0.0022;

  // Determine current text per line and latest clack timestamp for mechanical snap
  const lineTexts = ["", ""];
  const lineLastAt = [-10, -10];
  const linePrevLen = [0, 0];
  for (let i = 0; i < C.cues.length; i++) {
    const cue = C.cues[i];
    if (t >= cue.at) {
      const li = cue.line === 1 ? 1 : 0;
      if (cue.text !== lineTexts[li]) {
        linePrevLen[li] = lineTexts[li].length;
        lineTexts[li] = cue.text;
        lineLastAt[li] = cue.at;
      }
    }
  }
  const showBadge = C.badge && t >= C.badgeAt;
  const twoLines = C.cues.some((c) => c.line === 1);

  // Board geometry adapts cleanly to 16:9 and 9:16 and framing mode (raised high enough for clear legibility)
  let boardW, boardH, boardTop;
  if (isPortrait) {
    boardW = width * 0.90;
    boardH = C.framing === "closeup" ? height * 0.20 : height * 0.21;
    boardTop = C.framing === "closeup" ? height * 0.08 : height * 0.11;
  } else {
    if (C.framing === "closeup") {
      boardW = width * 0.88;
      boardH = height * 0.28;
      boardTop = height * 0.02;
    } else if (C.framing === "medium") {
      boardW = width * 0.68;
      boardH = height * 0.28;
      boardTop = height * 0.05;
    } else {
      boardW = width * 0.52;
      boardH = height * 0.28;
      boardTop = height * 0.06;
    }
  }
  const boardLeft = (width - boardW) / 2;

  // Compute max character count across all cues to auto-size tiles without ever clipping
  let maxChars = 1;
  for (let i = 0; i < C.cues.length; i++) {
    const extra = C.badge && i === C.cues.length - 1 ? 2 : 0;
    maxChars = Math.max(maxChars, C.cues[i].text.length + extra);
  }
  const useSplit = Boolean(C.splitAroundPerformer && assets.performer && !isPortrait);
  const useLeftStack = Boolean(C.leftOfPerformer && assets.performer && !isPortrait);
  const innerPadX = boardW * (useSplit || useLeftStack ? 0.045 : 0.08);
  const availW = useLeftStack
    ? boardW * 0.34
    : boardW - innerPadX * 2 - (useSplit ? boardW * 0.34 : 0);
  const maxFontH = (twoLines || useLeftStack) ? boardH * 0.31 : boardH * 0.44;
  const estCharW = 0.78;
  const fitFont = Math.min(maxFontH, availW / Math.max(3, maxChars * estCharW));
  const fontSize = Math.max(18, Math.round(fitFont));

  const renderTileGroup = (chars, lineIdx, startIdx, appendBadge) => {
    const since = t - lineLastAt[lineIdx];
    const items = appendBadge ? [...chars, " ", C.badge] : chars;
    return items.map((ch, localIdx) => {
      const idx = startIdx + localIdx;
      if (ch === " ") {
        return <span key={`sp-${lineIdx}-${idx}`} style={{ width: fontSize * 0.30, display: "inline-block", flexShrink: 0 }} />;
      }
      const isNew = idx >= linePrevLen[lineIdx];
      const isBadgeChar = appendBadge && localIdx === items.length - 1;
      const tileSince = isBadgeChar ? t - C.badgeAt : since;
      const popP = isNew || isBadgeChar ? Math.min(1, Math.max(0, tileSince / 0.11)) : 1;
      const clackScaleY = popP < 1 ? 0.55 + 0.52 * (1 - Math.pow(1 - popP, 3)) : 1;
      const clackY = popP < 1 ? -fontSize * 0.14 * (1 - popP) : 0;
      const seed = ((idx + 3) * 37 + lineIdx * 19) % 11;
      const tilt = (seed - 5) * 0.32;
      const tileOpacity = popP < 0.01 ? 0 : Math.min(1, popP * 3.5);

      return (
        <span
          key={`ch-${lineIdx}-${idx}`}
          style={{
            display: "inline-flex",
            alignItems: "center",
            justifyContent: "center",
            minWidth: fontSize * 0.48,
            padding: `${Math.round(fontSize * 0.04)}px ${Math.round(fontSize * 0.05)}px`,
            background: "rgba(255,255,255,0.24)",
            border: "1px solid rgba(20,22,26,0.12)",
            borderRadius: 2,
            boxShadow: "0 2px 3px rgba(0,0,0,0.16)",
            fontFamily: `"${C.font}", Inter, sans-serif`,
            fontWeight: 700,
            fontSize,
            lineHeight: 0.96,
            letterSpacing: "0.01em",
            color: isBadgeChar ? `color-mix(in srgb, ${C.inkColor} 88%, ${C.accent})` : C.inkColor,
            opacity: tileOpacity,
            transform: `translateY(${clackY}px) scaleY(${clackScaleY}) rotate(${tilt}deg)`,
          }}
        >
          {ch}
        </span>
      );
    });
  };

  const renderTileRow = (text, lineIdx, topFrac) => {
    if (!text) return null;
    const appendBadge = showBadge && ((twoLines && lineIdx === 1) || (!twoLines && lineIdx === 0));
    const words = text.split(" ").filter(Boolean);

    // When splitAroundPerformer is active and there are 2+ words, place left half on left of head & right half on right!
    if (useSplit && words.length >= 2) {
      const mid = Math.ceil(words.length / 2);
      const leftStr = words.slice(0, mid).join(" ");
      const rightStr = words.slice(mid).join(" ");
      return (
        <div
          key={`row-${lineIdx}`}
          style={{
            ...A,
            left: innerPadX,
            right: innerPadX,
            top: `${topFrac * 100}%`,
            transform: "translateY(-50%)",
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
          }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: Math.max(2, Math.round(fontSize * 0.055)) }}>
            {renderTileGroup(leftStr.split(""), lineIdx, 0, false)}
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: Math.max(2, Math.round(fontSize * 0.055)) }}>
            {renderTileGroup(rightStr.split(""), lineIdx, leftStr.length + 1, appendBadge)}
          </div>
        </div>
      );
    }

    // If leftOfPerformer or splitAroundPerformer is active with 1 word, pin it left so head never blocks it!
    const justify = (useSplit || useLeftStack) ? "flex-start" : "center";

    return (
      <div
        key={`row-${lineIdx}`}
        style={{
          ...A,
          left: innerPadX,
          right: innerPadX,
          top: `${topFrac * 100}%`,
          transform: "translateY(-50%)",
          display: "flex",
          justifyContent: justify,
          alignItems: "center",
          gap: Math.max(2, Math.round(fontSize * 0.055)),
        }}
      >
        {renderTileGroup(text.split(""), lineIdx, 0, appendBadge)}
      </div>
    );
  };

  // Compute edge-safe performer image rect inside SVG viewBox [0..width, 0..height]
  // In 'cover' mode, ALL 4 edges of the source footage stay strictly at or outside our frame (zero mid-air cuts!).
  const computePerformerRect = (asset) => {
    const aw = Math.max(1, asset.width || 1920);
    const ah = Math.max(1, asset.height || 1080);
    const coverScale = Math.max(width / aw, height / ah);
    if (C.edgeSafe === "cover") {
      const reqScale = Math.max(1.0, C.performerScale, 1 + 2 * Math.abs(C.performerX || 0));
      const imgW = aw * coverScale * reqScale;
      const imgH = ah * coverScale * reqScale;
      let imgX = (width - imgW) / 2 + (C.performerX || 0) * width;
      let imgY = (height - imgH) * (C.performerAlignY ?? 0.0) + (C.performerY || 0) * height;
      // Strict edge clamp: source footage edge can NEVER appear inside frame
      imgX = Math.min(0, Math.max(width - imgW, imgX));
      imgY = Math.min(0, Math.max(height - imgH, imgY));
      return { imgX, imgY, imgW, imgH };
    }
    // 'full-figure': subject has open margin inside source video; place cleanly onto the set floor
    const containScale = isPortrait ? (height * 0.72) / ah : coverScale;
    const imgW = aw * containScale * C.performerScale;
    const imgH = ah * containScale * C.performerScale;
    const imgX = (width - imgW) / 2 + (C.performerX || 0) * width;
    const imgY = (height - imgH) + (C.performerY || 0) * height;
    return { imgX, imgY, imgW, imgH };
  };

  const fastEnter = t < 0.12;
  const grainSeed = (frame % 24) + 1;

  const renderScene = (st) => {
    const enterEase = 1 - Math.pow(1 - Math.min(1, Math.max(0, st) / 0.12), 3);
    const punch = 1 + 0.04 * (1 - enterEase);
    const perfRect = assets.performer ? computePerformerRect(assets.performer) : null;
    const shadowX = width * (0.5 + (C.performerX || 0));
    const shadowY = height * (C.floorShadowY || 0.90);

    return (
      <div
        style={{
          ...A,
          inset: 0,
          width,
          height,
          transform: `translate(${camX}px, ${camY}px) scale(${camScale * punch})`,
          transformOrigin: "50% 48%",
        }}
      >
        {/* LAYER 1: Retro diner set photo — well-lit so red booths & tables read at a glance */}
        {assets.set ? (
          <img
            src={assets.set.url}
            style={{
              ...A,
              inset: 0,
              width: "100%",
              height: "100%",
              objectFit: "cover",
              filter: "brightness(0.84) contrast(1.08) saturate(1.12)",
            }}
          />
        ) : (
          <div
            style={{
              ...A,
              inset: 0,
              background: `radial-gradient(ellipse at 50% 34%, color-mix(in srgb, ${C.accent} 34%, #352117), #160e0a 80%)`,
            }}
          />
        )}

        {/* Warm diner ambient pendant pools + gentle depth shaping (never crushing to black) */}
        <div
          style={{
            ...A,
            inset: 0,
            background: `radial-gradient(circle at 18% 24%, color-mix(in srgb, ${C.accent} 34%, transparent) 0%, transparent 36%),
                         radial-gradient(circle at 82% 24%, color-mix(in srgb, ${C.accent} 34%, transparent) 0%, transparent 36%),
                         linear-gradient(180deg, rgba(16,10,7,0.28) 0%, rgba(18,12,8,0.06) 46%, rgba(12,8,6,0.42) 100%)`,
          }}
        />

        {/* Solid retro diner checkered tile floor in wide mode so full-figure dancer stands on the floor, never floating on a booth table */}
        {C.framing === "wide" ? (
          <div
            style={{
              ...A,
              left: 0,
              right: 0,
              bottom: 0,
              height: height * (isPortrait ? 0.13 : 0.16),
              zIndex: 16,
              overflow: "hidden",
              borderTop: "4px solid #2b211c",
              boxShadow: "0 -10px 24px rgba(10,6,4,0.68)",
              background: "#141212",
            }}
          >
            <div
              style={{
                ...A,
                left: "-12%",
                right: "-12%",
                top: 0,
                bottom: 0,
                background:
                  "repeating-conic-gradient(#d8d0c2 0% 25%, #191718 0% 50%) 50% / 76px 38px",
                opacity: 0.92,
              }}
            />
            <div
              style={{
                ...A,
                inset: 0,
                background:
                  "linear-gradient(180deg, rgba(16,10,7,0.58) 0%, rgba(16,10,7,0.18) 38%, rgba(10,7,5,0.44) 100%)",
              }}
            />
          </div>
        ) : null}

        {/* LAYER 2: Brushed-steel backlit cinema letter board (BEHIND performer) */}
        <div
          style={{
            ...A,
            left: boardLeft,
            top: boardTop,
            width: boardW,
            height: boardH,
            borderRadius: Math.round(unit * 0.008),
            background: "linear-gradient(180deg, #9aa2ad 0%, #c8cfd8 14%, #828a96 52%, #b0b7c2 88%, #6c737d 100%)",
            padding: Math.round(unit * 0.015),
            boxSizing: "border-box",
            boxShadow: `0 0 ${Math.round(unit * 0.08)}px color-mix(in srgb, ${C.boardGlow} 34%, transparent), 0 16px 38px rgba(0,0,0,0.52)`,
            zIndex: 10,
          }}
        >
          {[0.16, 0.38, 0.62, 0.84].map((rf, ri) => (
            <div
              key={`rivL-${ri}`}
              style={{
                ...A,
                left: Math.round(unit * 0.005),
                top: `${rf * 100}%`,
                width: Math.max(4, Math.round(unit * 0.005)),
                height: Math.max(4, Math.round(unit * 0.005)),
                borderRadius: "50%",
                background: "#3b4048",
                boxShadow: "inset 0 1px 1px rgba(255,255,255,0.5)",
              }}
            />
          ))}
          {[0.16, 0.38, 0.62, 0.84].map((rf, ri) => (
            <div
              key={`rivR-${ri}`}
              style={{
                ...A,
                right: Math.round(unit * 0.005),
                top: `${rf * 100}%`,
                width: Math.max(4, Math.round(unit * 0.005)),
                height: Math.max(4, Math.round(unit * 0.005)),
                borderRadius: "50%",
                background: "#3b4048",
                boxShadow: "inset 0 1px 1px rgba(255,255,255,0.5)",
              }}
            />
          ))}

          {/* Backlit milk-acrylic lightbox surface */}
          <div
            style={{
              position: "relative",
              width: "100%",
              height: "100%",
              overflow: "hidden",
              borderRadius: Math.round(unit * 0.004),
              background: `radial-gradient(ellipse at 50% 45%, #ffffff 0%, ${C.boardGlow} 58%, #bfc9d8 100%)`,
              boxShadow: "inset 0 4px 16px rgba(0,0,0,0.32), inset 0 -4px 12px rgba(0,0,0,0.20)",
            }}
          >
            {[0.20, 0.40, 0.60, 0.80].map((ry, ri) => (
              <div
                key={`rail-${ri}`}
                style={{
                  ...A,
                  left: 0,
                  right: 0,
                  top: `${ry * 100}%`,
                  height: 2,
                  background: "linear-gradient(90deg, rgba(60,68,78,0.18), rgba(60,68,78,0.42), rgba(60,68,78,0.18))",
                }}
              />
            ))}
            {twoLines ? (
              <>
                {renderTileRow(lineTexts[0], 0, 0.32)}
                {renderTileRow(lineTexts[1], 1, 0.68)}
              </>
            ) : (
              renderTileRow(lineTexts[0], 0, 0.50)
            )}
          </div>
        </div>

        {/* Contact shadow on floor when full-figure feet are visible */}
        {assets.performer && C.showFloorShadow ? (
          <div
            style={{
              ...A,
              left: shadowX - unit * 0.20,
              top: shadowY - unit * 0.035,
              width: unit * 0.40,
              height: unit * 0.075,
              borderRadius: "50%",
              background: "radial-gradient(ellipse at 50% 50%, rgba(6,4,3,0.72) 0%, rgba(6,4,3,0.34) 48%, transparent 76%)",
              zIndex: 18,
              pointerEvents: "none",
            }}
          />
        ) : null}

        {/* LAYER 3: Integrated cut-out performer (eroded+softened matte, black-level matched, set light INSIDE matte ONLY, ZERO outer glow, ZERO hue shift) */}
        {assets.performer && perfRect ? (
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ ...A, inset: 0, width: "100%", height: "100%", zIndex: 20, pointerEvents: "none" }}
          >
            <defs>
              <filter id="dinerPersonInt" colorInterpolationFilters="sRGB" x="0%" y="0%" width="100%" height="100%">
                {/* Shrink matte 1.5px and soften 0.9px to remove cutout fringe */}
                <feMorphology in="SourceAlpha" operator="erode" radius="1.5" result="eroded" />
                <feGaussianBlur in="eroded" stdDeviation="0.9" result="softAlpha" />
                {/* Natural exposure + matched diner warm shadow floor — NEVER hue-rotate skin! */}
                <feComponentTransfer in="SourceGraphic" result="graded">
                  <feFuncR type="linear" slope="1.02" intercept="0.028" />
                  <feFuncG type="linear" slope="0.98" intercept="0.018" />
                  <feFuncB type="linear" slope="0.93" intercept="0.012" />
                </feComponentTransfer>
                <feComposite in="graded" in2="softAlpha" operator="in" result="cleanPerson" />
                {/* Soft cool-white marquee backlight wrap strictly INSIDE top/edges of matte */}
                <feComponentTransfer in="softAlpha" result="invAlpha">
                  <feFuncA type="table" tableValues="1 0" />
                </feComponentTransfer>
                <feGaussianBlur in="invAlpha" stdDeviation="14" result="invBlur" />
                <feOffset in="invBlur" dx="0" dy="8" result="topRimMask" />
                <feFlood floodColor={C.boardGlow} floodOpacity="0.30" result="rimFlood" />
                <feComposite in="rimFlood" in2="topRimMask" operator="in" result="rimRaw" />
                <feComposite in="rimRaw" in2="softAlpha" operator="in" result="rimIn" />
                <feBlend in="cleanPerson" in2="rimIn" mode="screen" result="litPerson" />
                <feComposite in="litPerson" in2="softAlpha" operator="in" />
              </filter>

              <filter id="dinerMatteMask" colorInterpolationFilters="sRGB" x="0%" y="0%" width="100%" height="100%">
                <feMorphology in="SourceAlpha" operator="erode" radius="1.5" result="eroded" />
                <feGaussianBlur in="eroded" stdDeviation="0.9" result="softAlpha" />
                <feFlood floodColor="#FFFFFF" floodOpacity="1" result="w" />
                <feComposite in="w" in2="softAlpha" operator="in" />
              </filter>
              <mask id="dinerPersonMask" maskUnits="userSpaceOnUse" x="0" y="0" width={width} height={height}>
                <image
                  href={assets.performer.url}
                  x={perfRect.imgX}
                  y={perfRect.imgY}
                  width={perfRect.imgW}
                  height={perfRect.imgH}
                  preserveAspectRatio="xMidYMid slice"
                  filter="url(#dinerMatteMask)"
                />
              </mask>
              <linearGradient id="dinerKeyGrad" x1="0%" y1="0%" x2="85%" y2="85%">
                <stop offset="0%" stopColor={C.accent} stopOpacity="0.34" />
                <stop offset="55%" stopColor={C.accent} stopOpacity="0.10" />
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
              filter="url(#dinerPersonInt)"
            />

            {/* Warm diner key-light gradient strictly inside the matte */}
            <rect
              x="0"
              y="0"
              width={width}
              height={height}
              fill="url(#dinerKeyGrad)"
              mask="url(#dinerPersonMask)"
              style={{ mixBlendMode: "soft-light" }}
            />
          </svg>
        ) : null}

        {/* LAYER 4: Subtle diner pendant air haze & marquee glow passing IN FRONT of the person */}
        <div
          style={{
            ...A,
            inset: 0,
            zIndex: 25,
            pointerEvents: "none",
            background: `radial-gradient(ellipse 52% 34% at 50% 24%, color-mix(in srgb, ${C.boardGlow} 16%, transparent) 0%, transparent 65%),
                         radial-gradient(circle at 18% 26%, color-mix(in srgb, ${C.accent} 16%, transparent) 0%, transparent 42%),
                         radial-gradient(circle at 82% 26%, color-mix(in srgb, ${C.accent} 16%, transparent) 0%, transparent 42%)`,
            mixBlendMode: "screen",
          }}
        />

        {/* Gentle cinematic vignette */}
        <div
          style={{
            ...A,
            inset: 0,
            zIndex: 30,
            pointerEvents: "none",
            background: "radial-gradient(ellipse at 50% 46%, transparent 62%, rgba(8,5,3,0.34) 100%)",
          }}
        />

        {/* Shared subtle film grain matching person & set (skipped during MotionBlur) */}
        {!fastEnter ? (
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ ...A, inset: 0, zIndex: 34, pointerEvents: "none", opacity: 0.048, mixBlendMode: "overlay" }}
          >
            <filter id="dinerGrain" x="0%" y="0%" width="100%" height="100%">
              <feTurbulence type="fractalNoise" baseFrequency="0.78" numOctaves="2" seed={grainSeed} />
              <feColorMatrix type="saturate" values="0" />
            </filter>
            <rect x="0" y="0" width={width} height={height} filter="url(#dinerGrain)" />
          </svg>
        ) : null}
      </div>
    );
  };

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: "hidden", background: "#140d09" }}>
      <MotionBlur time={t} fps={fps} shutter={fastEnter ? 180 : 0} samples={fastEnter ? 12 : 1} render={renderScene} />
    </div>
  );
}
