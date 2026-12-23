// size: 1920x1080 or 1080x1920
// Lyric Stage: Tall vertical hanging ceiling banners dropping BEHIND a performer in a grand hall,
// plus golden hallway breather ('hall-breather') and cascading printed slips ('falling-slips').
// Edit CONFIG only.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, frame, fps = 30, width, height, assets = {} }) {
  const CONFIG = {
    mode: "banners", // 'banners' | 'hall-breather' | 'falling-slips'
    accent: "#E5C384", // warm champagne chandelier light
    bannerBg: "#F2EFE8",
    bannerInk: "#131416",
    font: "Anton",
    slipFont: "Oswald",
    word: "GRAND", // stacked vertically down each banner (3..14 chars auto-fit)
    bannerCount: 3, // 1..3 banners
    dropTimes: [0.63, 1.13, 1.68], // beat seconds from clip start
    slipWord: "GOLD", // stamped onto falling tickets in 'falling-slips' mode
    slipCount: 20,
    edgeSafe: "cover", // 'cover' | 'full-figure'
    showFloorShadow: true,
    floorShadowY: 0.94,
    performerScale: 1.02,
    performerX: 0.0,
    performerY: 0.0,
    performerAlignY: 0.14,
    duration: 3.133,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const isPortrait = height > width;
  const unit = Math.min(width, height);
  const t = Math.max(0, time);
  const dur = Math.max(0.1, C.duration);
  const grainSeed = (frame % 24) + 1;

  // Check if any banner is actively falling (for MotionBlur)
  const isBannerFalling = C.mode === "banners" && C.dropTimes.some((dt) => t >= dt && t <= dt + 0.34);
  const needsBlur = isBannerFalling || C.mode === "falling-slips";
  const blurSamples = C.mode === "falling-slips" ? 10 : isBannerFalling ? 14 : 1;

  // Compute banner geometry so 3 banners frame the performer cleanly on both 16:9 and 9:16
  const letters = (C.word || "").toUpperCase().replace(/\s+/g, "").split("");
  const bCount = Math.max(1, Math.min(3, C.bannerCount));
  const bannerW = Math.round(isPortrait ? width * 0.25 : width * 0.145);
  const bannerGap = Math.round(bannerW * 0.14);
  const totalBannerW = bCount * bannerW + (bCount - 1) * bannerGap;
  const startLeft = (width - totalBannerW) / 2;
  const bannerH = Math.round(height * (isPortrait ? 0.78 : 0.90));
  const letterFontSize = Math.max(
    26,
    Math.min(Math.round(bannerW * 0.76), Math.floor((bannerH * 0.84) / Math.max(2, letters.length))),
  );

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
    const containScale = isPortrait ? (height * 0.76) / ah : coverScale;
    const imgW = aw * containScale * (C.performerScale || 0.92);
    const imgH = ah * containScale * (C.performerScale || 0.92);
    const imgX = (width - imgW) / 2 + (C.performerX || 0) * width;
    const imgY = (height - imgH) + (C.performerY || 0) * height;
    return { imgX, imgY, imgW, imgH };
  };

  // Deterministic falling slips data
  const slips = [];
  if (C.mode === "falling-slips") {
    for (let i = 0; i < C.slipCount; i++) {
      const s1 = ((i * 73 + 17) % 100) / 100;
      const s2 = ((i * 41 + 29) % 100) / 100;
      const s3 = ((i * 59 + 7) % 100) / 100;
      slips.push({
        xFrac: 0.06 + s1 * 0.88,
        delay: s2 * 0.55,
        speed: 0.95 + s3 * 0.75,
        rot0: (s1 - 0.5) * 90,
        rotSpeed: (s2 - 0.5) * 260,
        swayAmp: (0.02 + s3 * 0.04) * width,
        scale: 0.78 + s3 * 0.48,
        inFront: i % 3 !== 0,
      });
    }
  }

  const renderSlip = (slip, idx, st) => {
    const dt = st - slip.delay;
    if (dt < -0.05) return null;
    const progress = (dt * slip.speed) / Math.max(0.6, dur * 0.85);
    const y = -height * 0.18 + progress * (height * 1.38);
    if (y < -height * 0.22 || y > height * 1.18) return null;
    const x = slip.xFrac * width + Math.sin(dt * 4.5 + idx) * slip.swayAmp;
    const rot = slip.rot0 + dt * slip.rotSpeed;
    const slipW = Math.round(unit * 0.145 * slip.scale);
    const slipH = Math.round(slipW * 0.54);
    const slipFont = Math.max(12, Math.min(Math.round(slipH * 0.44), Math.floor((slipW * 0.78) / Math.max(2, C.slipWord.length * 0.56))));

    return (
      <div
        key={`slip-${idx}`}
        style={{
          ...A,
          left: x - slipW / 2,
          top: y - slipH / 2,
          width: slipW,
          height: slipH,
          background: "linear-gradient(135deg, #ffffff 0%, #f3ede0 70%, #dfd5c0 100%)",
          border: `1.5px solid color-mix(in srgb, ${C.accent} 45%, #8a7858)`,
          borderRadius: 3,
          boxShadow: "0 10px 22px rgba(0,0,0,0.34)",
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          transform: `rotate(${rot}deg)`,
          zIndex: slip.inFront ? 30 : 12,
        }}
      >
        <span
          style={{
            fontFamily: `"${C.slipFont || "Oswald"}", Inter, sans-serif`,
            fontWeight: 700,
            fontSize: slipFont,
            letterSpacing: "0.08em",
            color: "#1b1917",
          }}
        >
          {C.slipWord}
        </span>
      </div>
    );
  };

  const renderScene = (st) => {
    const su = Math.min(1, Math.max(0, st) / dur);
    const camScale = C.mode === "hall-breather"
      ? 1.0 + 0.10 * su
      : C.mode === "falling-slips"
        ? 1.04 + 0.055 * su
        : 1.0 + 0.05 * su;

    const perfRect = assets.performer ? computePerformerRect(assets.performer) : null;
    const shadowX = width * (0.5 + (C.performerX || 0));
    const shadowY = height * (C.floorShadowY || 0.94);

    return (
      <div
        style={{
          ...A,
          inset: 0,
          width,
          height,
          transform: `scale(${camScale})`,
          transformOrigin: "50% 48%",
        }}
      >
        {/* LAYER 1: Architectural hall or golden corridor set */}
        {assets.set ? (
          <img
            src={assets.set.url}
            style={{
              ...A,
              inset: 0,
              width: "100%",
              height: "100%",
              objectFit: "cover",
              filter: C.mode === "banners"
                ? "brightness(0.84) contrast(1.10) saturate(0.95)"
                : "brightness(0.86) contrast(1.10) saturate(1.06)",
            }}
          />
        ) : (
          <div
            style={{
              ...A,
              inset: 0,
              background: `radial-gradient(ellipse at 50% 24%, color-mix(in srgb, ${C.accent} 44%, #33271a), #120e09 78%)`,
            }}
          />
        )}

        {/* Warm chandelier ceiling glow + light depth shaping */}
        <div
          style={{
            ...A,
            inset: 0,
            background: `radial-gradient(ellipse at 50% 10%, color-mix(in srgb, ${C.accent} 32%, transparent) 0%, transparent 54%),
                         linear-gradient(180deg, rgba(18,13,8,0.22) 0%, rgba(12,9,6,0.04) 48%, rgba(8,6,4,0.38) 100%)`,
          }}
        />

        {/* LAYER 2: Tall hanging vertical banners (BEHIND performer) */}
        {C.mode === "banners" ? (
          <div style={{ ...A, inset: 0, zIndex: 10 }}>
            {Array.from({ length: bCount }).map((_, bi) => {
              const dropAt = C.dropTimes[bi] ?? (0.5 + bi * 0.45);
              if (st < dropAt) return null;
              const dt = st - dropAt;
              const dropP = Math.min(1, dt / 0.30);
              const easeDrop = 1 - Math.pow(1 - dropP, 4);
              const settleT = Math.max(0, dt - 0.26);
              const swayDeg = Math.sin(settleT * 9.5 + bi * 1.4) * Math.exp(-settleT * 2.4) * 1.6;
              const yOff = -bannerH * (1 - easeDrop);
              const bLeft = startLeft + bi * (bannerW + bannerGap);

              return (
                <div
                  key={`ban-${bi}`}
                  style={{
                    ...A,
                    left: bLeft,
                    top: yOff,
                    width: bannerW,
                    height: bannerH,
                    transformOrigin: "50% 0%",
                    transform: `rotate(${swayDeg}deg)`,
                    background: `linear-gradient(90deg, color-mix(in srgb, ${C.bannerBg} 86%, #b8ae9c) 0%, ${C.bannerBg} 28%, #ffffff 56%, color-mix(in srgb, ${C.bannerBg} 90%, #c6bca8) 100%)`,
                    boxShadow: "0 20px 40px rgba(0,0,0,0.42), inset 0 -10px 24px rgba(0,0,0,0.08)",
                    display: "flex",
                    flexDirection: "column",
                    alignItems: "center",
                    justifyContent: "space-evenly",
                    padding: `${Math.round(bannerH * 0.04)}px 0`,
                    boxSizing: "border-box",
                  }}
                >
                  <div
                    style={{
                      ...A,
                      top: 0,
                      left: 0,
                      right: 0,
                      height: Math.max(6, Math.round(unit * 0.008)),
                      background: "#262320",
                    }}
                  />
                  {letters.map((ch, li) => (
                    <span
                      key={`bl-${bi}-${li}`}
                      style={{
                        fontFamily: `"${C.font}", "Oswald", Inter, sans-serif`,
                        fontWeight: 400,
                        fontSize: letterFontSize,
                        lineHeight: 0.88,
                        color: C.bannerInk,
                        transform: "scaleX(0.94)",
                      }}
                    >
                      {ch}
                    </span>
                  ))}
                  <div
                    style={{
                      ...A,
                      bottom: 0,
                      left: 0,
                      right: 0,
                      height: Math.max(4, Math.round(unit * 0.006)),
                      background: "rgba(20,18,16,0.14)",
                    }}
                  />
                </div>
              );
            })}
          </div>
        ) : null}

        {/* Back slips behind performer */}
        {C.mode === "falling-slips" ? slips.filter((s) => !s.inFront).map((s, i) => renderSlip(s, i, st)) : null}

        {/* Contact shadow on floor when full-figure or floor is visible */}
        {assets.performer && C.showFloorShadow && C.mode === "banners" ? (
          <div
            style={{
              ...A,
              left: shadowX - unit * 0.22,
              top: shadowY - unit * 0.04,
              width: unit * 0.44,
              height: unit * 0.08,
              borderRadius: "50%",
              background: "radial-gradient(ellipse at 50% 50%, rgba(10,8,5,0.62) 0%, rgba(10,8,5,0.26) 50%, transparent 76%)",
              zIndex: 18,
              pointerEvents: "none",
            }}
          />
        ) : null}

        {/* LAYER 3: Integrated cut-out performer (eroded+softened matte, warm hall light INSIDE matte ONLY, ZERO outer glow, ZERO hue/sepia skin shift) */}
        {assets.performer && perfRect ? (
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ ...A, inset: 0, width: "100%", height: "100%", zIndex: 20, pointerEvents: "none" }}
          >
            <defs>
              <filter id="hallPersonInt" colorInterpolationFilters="sRGB" x="0%" y="0%" width="100%" height="100%">
                {/* Shrink matte 1.5px + soften 0.9px */}
                <feMorphology in="SourceAlpha" operator="erode" radius="1.5" result="eroded" />
                <feGaussianBlur in="eroded" stdDeviation="0.9" result="softAlpha" />
                {/* Natural skin + matched warm marble/gold shadow floor — ZERO hue-rotate, ZERO sepia! */}
                <feComponentTransfer in="SourceGraphic" result="graded">
                  <feFuncR type="linear" slope="1.06" intercept="0.026" />
                  <feFuncG type="linear" slope="1.04" intercept="0.020" />
                  <feFuncB type="linear" slope="1.00" intercept="0.013" />
                </feComponentTransfer>
                <feComposite in="graded" in2="softAlpha" operator="in" result="cleanPerson" />
                {/* Warm overhead chandelier light-wrap strictly INSIDE matte */}
                <feComponentTransfer in="softAlpha" result="invAlpha">
                  <feFuncA type="table" tableValues="1 0" />
                </feComponentTransfer>
                <feGaussianBlur in="invAlpha" stdDeviation="16" result="invBlur" />
                <feOffset in="invBlur" dx="0" dy="10" result="topRimMask" />
                <feFlood floodColor={C.accent} floodOpacity={C.mode === "banners" ? "0.28" : "0.36"} result="rimFlood" />
                <feComposite in="rimFlood" in2="topRimMask" operator="in" result="rimRaw" />
                <feComposite in="rimRaw" in2="softAlpha" operator="in" result="rimIn" />
                <feBlend in="cleanPerson" in2="rimIn" mode="screen" result="litPerson" />
                <feComposite in="litPerson" in2="softAlpha" operator="in" />
              </filter>

              <filter id="hallMatteMask" colorInterpolationFilters="sRGB" x="0%" y="0%" width="100%" height="100%">
                <feMorphology in="SourceAlpha" operator="erode" radius="1.5" result="eroded" />
                <feGaussianBlur in="eroded" stdDeviation="0.9" result="softAlpha" />
                <feFlood floodColor="#FFFFFF" floodOpacity="1" result="w" />
                <feComposite in="w" in2="softAlpha" operator="in" />
              </filter>
              <mask id="hallPersonMask" maskUnits="userSpaceOnUse" x="0" y="0" width={width} height={height}>
                <image
                  href={assets.performer.url}
                  x={perfRect.imgX}
                  y={perfRect.imgY}
                  width={perfRect.imgW}
                  height={perfRect.imgH}
                  preserveAspectRatio="xMidYMid slice"
                  filter="url(#hallMatteMask)"
                />
              </mask>
              <linearGradient id="hallKeyGrad" x1="50%" y1="0%" x2="50%" y2="85%">
                <stop offset="0%" stopColor={C.accent} stopOpacity="0.34" />
                <stop offset="55%" stopColor={C.accent} stopOpacity="0.12" />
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
              filter="url(#hallPersonInt)"
            />

            {/* Soft champagne ceiling light gradient strictly INSIDE matte */}
            <rect
              x="0"
              y="0"
              width={width}
              height={height}
              fill="url(#hallKeyGrad)"
              mask="url(#hallPersonMask)"
              style={{ mixBlendMode: "soft-light" }}
            />
          </svg>
        ) : null}

        {/* LAYER 4: Subtle warm chandelier bloom/haze passing IN FRONT of the performer */}
        <div
          style={{
            ...A,
            inset: 0,
            zIndex: 25,
            pointerEvents: "none",
            background: `radial-gradient(ellipse 56% 42% at 50% 14%, color-mix(in srgb, ${C.accent} 22%, transparent) 0%, transparent 66%)`,
            mixBlendMode: "screen",
          }}
        />

        {/* Front slips tumbling across lens */}
        {C.mode === "falling-slips" ? slips.filter((s) => s.inFront).map((s, i) => renderSlip(s, i + 100, st)) : null}

        {/* Gentle vignette */}
        <div
          style={{
            ...A,
            inset: 0,
            zIndex: 40,
            pointerEvents: "none",
            background: "radial-gradient(ellipse at 50% 48%, transparent 62%, rgba(8,6,3,0.36) 100%)",
          }}
        />

        {/* Shared subtle film grain matching person & set (skipped during active MotionBlur) */}
        {!needsBlur ? (
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ ...A, inset: 0, zIndex: 42, pointerEvents: "none", opacity: 0.045, mixBlendMode: "overlay" }}
          >
            <filter id="hallGrain" x="0%" y="0%" width="100%" height="100%">
              <feTurbulence type="fractalNoise" baseFrequency="0.78" numOctaves="2" seed={grainSeed} />
              <feColorMatrix type="saturate" values="0" />
            </filter>
            <rect x="0" y="0" width={width} height={height} filter="url(#hallGrain)" />
          </svg>
        ) : null}
      </div>
    );
  };

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: "hidden", background: "#120e09" }}>
      <MotionBlur time={t} fps={fps} shutter={needsBlur ? 180 : 0} samples={blurSamples} render={renderScene} />
    </div>
  );
}
