export default function Graphic({ time, frame, fps, width, height, assets }) {
  // === CONFIG (edit only this block to reuse for another topic) ===
  // All three closing elements (mark, brandName, closingText) are optional.
  // Keep endings <= 2.0 s for short-form reels.
  const CONFIG = {
    accentA: "#D8A673",
    accentB: "#6F97B8",
    bgColor: "#000000",
    ink: "#F4F2EE",
    fontFamily: "Josefin Sans",
    // Brand mark: supply markPath + markViewBox (works with ANY viewBox/aspect), or bind assets.mark
    markPath: "",
    markViewBox: "0 0 24 24",
    markColor: "", // empty = ink
    markSizeRatio: 0.082, // fraction of min(width, height)
    brandName: "", // optional product or project name
    closingText: "", // optional single short line under the name
    duration: 2.8,
    seamFadeDuration: 0.45,
    fadeOutStart: 1.55,
    fadeOutEnd: 2.8,
    vignetteStrength: 0.42,
    warmGlowOpacity: 0.14,
  };
  // ================================================================

  const unit = Math.min(width, height);
  const isVertical = height > width;
  const tSafe = Math.max(0, Math.min(CONFIG.duration, time));
  const clamp01 = (v) => Math.max(0, Math.min(1, v));
  const easeOutCubic = (x) => 1 - Math.pow(1 - x, 3);
  const easeInOutCubic = (x) =>
    x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;

  const unifiedWarm = `color-mix(in srgb, ${CONFIG.accentA} 76%, ${CONFIG.accentB} 24%)`;
  const seamFade = 1 - easeOutCubic(clamp01(tSafe / Math.max(0.08, CONFIG.seamFadeDuration)));
  // A close shorter than fadeOutEnd still has to reach bgColor on its last frame
  const fadeOutEnd = Math.min(CONFIG.fadeOutEnd, CONFIG.duration);
  const fadeOutStart = Math.min(CONFIG.fadeOutStart, Math.max(0, fadeOutEnd - 0.45));
  const fadeOut = easeInOutCubic(
    clamp01((tSafe - fadeOutStart) / Math.max(0.1, fadeOutEnd - fadeOutStart))
  );

  const hasAssetMark = Boolean(assets && assets.mark && assets.mark.url);
  const hasPathMark = Boolean(CONFIG.markPath && CONFIG.markPath.trim().length > 0);
  const hasMark = hasAssetMark || hasPathMark;
  const hasBrand = Boolean(CONFIG.brandName && CONFIG.brandName.trim().length > 0);
  const hasText = Boolean(CONFIG.closingText && CONFIG.closingText.trim().length > 0);
  const hasEndStack = hasMark || hasBrand || hasText;

  // Parse markViewBox cleanly so ANY viewBox & ANY aspect ratio draws unclipped
  const parseVb = (vb) => {
    const parts = String(vb || "0 0 24 24").trim().split(/[\s,]+/).map(Number);
    if (parts.length === 4 && parts.every((n) => Number.isFinite(n)) && parts[2] > 0 && parts[3] > 0) {
      return { w: parts[2], h: parts[3], raw: parts.join(" ") };
    }
    return { w: 24, h: 24, raw: "0 0 24 24" };
  };
  const vb = parseVb(CONFIG.markViewBox);
  const markMax = Math.round(unit * CONFIG.markSizeRatio);
  const markW = vb.w >= vb.h ? markMax : Math.max(12, Math.round(markMax * (vb.w / vb.h)));
  const markH = vb.h > vb.w ? markMax : Math.max(12, Math.round(markMax * (vb.h / vb.w)));

  const brandLen = hasBrand ? CONFIG.brandName.trim().length : 1;
  const brandScale = brandLen > 10 ? Math.max(0.62, 10 / brandLen) : 1;
  const brandFontSize = Math.round(unit * (isVertical ? 0.068 : 0.056) * brandScale);

  const textLen = hasText ? CONFIG.closingText.trim().length : 1;
  const textScale = textLen > 18 ? Math.max(0.68, 18 / textLen) : 1;
  const textFontSize = Math.round(unit * (isVertical ? 0.032 : 0.028) * textScale);

  const stackIn = easeOutCubic(clamp01((tSafe - 0.18) / 0.38));
  const stackOut = clamp01((tSafe - Math.max(fadeOutStart + 0.15, CONFIG.duration - 0.25)) / 0.25);
  const stackOpacity = hasEndStack ? stackIn * (1 - stackOut) : 0;
  const stackY = (1 - stackIn) * unit * 0.018;

  // Safe area on 9:16: horizontal 8%..86% (center 47%), vertical 12%..78% (center 45%)
  const safeLeft = isVertical ? width * 0.08 : width * 0.1;
  const safeRight = isVertical ? width * 0.14 : width * 0.1;
  const safeTop = isVertical ? height * 0.12 : 0;
  const safeBottom = isVertical ? height * 0.22 : 0;

  return (
    <div
      style={{
        position: "relative",
        width,
        height,
        overflow: "hidden",
        background: "transparent",
        fontFamily: `"${CONFIG.fontFamily}", "Inter", sans-serif`,
      }}
    >
      {/* Subtle unified evening bloom replacing the split */}
      <div
        style={{
          position: "absolute",
          inset: 0,
          opacity: (1 - fadeOut) * CONFIG.warmGlowOpacity,
          background: `radial-gradient(ellipse at 50% 48%, ${unifiedWarm} 0%, transparent 66%)`,
        }}
      />

      {/* Gentle residual seam warmth dissolving out in the first half-second */}
      {seamFade > 0.01 && (
        <div
          style={{
            position: "absolute",
            inset: 0,
            opacity: seamFade * 0.22,
            background: isVertical
              ? `linear-gradient(180deg, transparent 42%, ${unifiedWarm} 50%, transparent 58%)`
              : `linear-gradient(90deg, transparent 42%, ${unifiedWarm} 50%, transparent 58%)`,
          }}
        />
      )}

      {/* Soft cinematic edge vignette */}
      <div
        style={{
          position: "absolute",
          inset: 0,
          opacity: 1 - fadeOut * 0.4,
          background: `radial-gradient(ellipse at center, transparent 46%, rgba(0,0,0,${CONFIG.vignetteStrength}) 100%)`,
        }}
      />

      {/* Fade to solid background */}
      <div
        style={{
          position: "absolute",
          inset: 0,
          background: CONFIG.bgColor,
          opacity: fadeOut,
        }}
      />

      {/* Optional closing stack (mark + brandName + one short line) inside phone safe zone */}
      {hasEndStack && (
        <div
          style={{
            position: "absolute",
            left: safeLeft,
            right: safeRight,
            top: safeTop,
            bottom: safeBottom,
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            justifyContent: "center",
            gap: Math.round(unit * 0.022),
            opacity: stackOpacity,
            transform: `translateY(${stackY}px)`,
          }}
        >
          {hasAssetMark && (
            <img
              src={assets.mark.url}
              style={{
                maxWidth: markMax,
                maxHeight: markMax,
                objectFit: "contain",
                display: "block",
              }}
            />
          )}
          {!hasAssetMark && hasPathMark && (
            <svg width={markW} height={markH} viewBox={vb.raw} fill="none">
              <path
                d={CONFIG.markPath}
                fill={CONFIG.markColor || CONFIG.ink}
              />
            </svg>
          )}
          {hasBrand && (
            <div
              style={{
                color: CONFIG.ink,
                fontSize: brandFontSize,
                fontWeight: 500,
                letterSpacing: "0.04em",
                textAlign: "center",
                lineHeight: 1.05,
                maxWidth: "100%",
                textShadow: "0 2px 14px rgba(0,0,0,0.4)",
              }}
            >
              {CONFIG.brandName}
            </div>
          )}
          {hasText && (
            <div
              style={{
                color: `color-mix(in srgb, ${CONFIG.ink} 82%, transparent)`,
                fontSize: textFontSize,
                fontWeight: 400,
                letterSpacing: "0.14em",
                textIndent: "0.14em",
                textTransform: "uppercase",
                textAlign: "center",
                lineHeight: 1.25,
                maxWidth: "100%",
                textShadow: "0 2px 12px rgba(0,0,0,0.4)",
              }}
            >
              {CONFIG.closingText}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
