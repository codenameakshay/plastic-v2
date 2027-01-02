import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, frame, fps, width, height }) {
  // === CONFIG (edit only this block to reuse for another topic) ===
  // Default to two first names. Use place names ONLY when the footage shows those places.
  // style: "auto" picks "over-footage" at 9:16 (immediate live hook, large type) and "on-black" at 16:9.
  const CONFIG = {
    placeA: "NORA",
    placeB: "SAM",
    accentA: "#D8A673",
    accentB: "#6F97B8",
    ink: "#F4F2EE",
    bgColor: "#000000",
    fontFamily: "Josefin Sans",
    orientation: "auto", // "auto" | "horizontal" | "vertical"
    style: "auto", // "auto" | "over-footage" | "on-black"
    scrimOpacity: 0.34, // soft legibility wash in "over-footage" mode
    showEdgeDots: true,
    duration: 2.2,
    revealStart: 0.16,
    revealEnd: 0.96,
    holdEnd: 1.72,
    fadeOutEnd: 2.2,
  };
  // ================================================================

  const isVertical =
    CONFIG.orientation === "vertical" ||
    (CONFIG.orientation === "auto" && height > width);
  const useOverFootage =
    CONFIG.style === "over-footage" ||
    (CONFIG.style === "auto" && isVertical);

  const unit = Math.min(width, height);
  const safeFps = fps > 0 ? fps : 25;
  const tMax = CONFIG.duration;
  const fontStack = `"${CONFIG.fontFamily}", "Inter", sans-serif`;

  const clamp01 = (v) => Math.max(0, Math.min(1, v));
  const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -10 * x));
  const easeInOutCubic = (x) =>
    x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;

  const renderFrame = (t) => {
    const rev = clamp01((t - CONFIG.revealStart) / Math.max(0.05, CONFIG.revealEnd - CONFIG.revealStart));
    const revE = easeOutExpo(rev);

    const out = clamp01((t - CONFIG.holdEnd) / Math.max(0.05, CONFIG.fadeOutEnd - CONFIG.holdEnd));
    const outE = easeInOutCubic(out);

    const bgOpacity = useOverFootage ? 0 : 1 - outE;
    const textOpacity = useOverFootage
      ? easeOutExpo(clamp01((t - Math.min(CONFIG.revealStart, 0.08)) / 0.32)) *
        (1 - clamp01((t - CONFIG.holdEnd) / Math.max(0.08, CONFIG.fadeOutEnd - CONFIG.holdEnd)))
      : revE * (1 - clamp01((t - CONFIG.holdEnd) / Math.max(0.05, (CONFIG.fadeOutEnd - CONFIG.holdEnd) * 0.65)));

    // Keep text inside safe margins for any label length (3 to 16+ chars)
    const longest = Math.max(CONFIG.placeA.length, CONFIG.placeB.length, 4);
    const lengthScale = useOverFootage
      ? longest > 7
        ? Math.max(0.56, 7 / longest)
        : 1
      : longest > 9
        ? Math.max(0.68, 9 / longest)
        : 1;

    const fontSize = Math.round(
      unit * (useOverFootage ? (isVertical ? 0.084 : 0.068) : isVertical ? 0.032 : 0.025) * lengthScale
    );
    const fontWeight = useOverFootage ? 500 : 400;
    const trackingEm = useOverFootage
      ? (0.14 - 0.04 * revE) * (longest > 10 ? 0.7 : 1)
      : (0.48 - 0.14 * revE) * (longest > 10 ? 0.72 : 1);
    const slideDist = unit * (useOverFootage ? 0.022 : 0.028) * (1 - revE);

    const dotSize = Math.max(4, Math.round(unit * (useOverFootage ? 0.0085 : 0.0055)));
    const dotOpacity = textOpacity * 0.9;

    const washA = `color-mix(in srgb, ${CONFIG.accentA} 6%, transparent)`;
    const washB = `color-mix(in srgb, ${CONFIG.accentB} 6%, transparent)`;
    const textShadow = useOverFootage ? "0 3px 20px rgba(0,0,0,0.68), 0 1px 4px rgba(0,0,0,0.55)" : "none";

    // Safe horizontal center on 9:16 (between 8% and 86% -> center 47%)
    const safeLeft = isVertical ? width * 0.08 : 0;
    const safeRight = isVertical ? width * 0.14 : 0;

    return (
      <div
        style={{
          position: "relative",
          width,
          height,
          overflow: "hidden",
          background: "transparent",
          fontFamily: fontStack,
        }}
      >
        {/* Solid background ONLY in "on-black" mode (never black bars in "over-footage") */}
        {!useOverFootage && (
          <>
            <div
              style={{
                position: "absolute",
                inset: 0,
                background: CONFIG.bgColor,
                opacity: bgOpacity,
              }}
            />
            <div
              style={{
                position: "absolute",
                inset: 0,
                opacity: revE * (1 - outE) * 0.65,
                background: isVertical
                  ? `linear-gradient(180deg, ${washA} 0%, transparent 44%, transparent 56%, ${washB} 100%)`
                  : `linear-gradient(90deg, ${washA} 0%, transparent 44%, transparent 56%, ${washB} 100%)`,
              }}
            />
          </>
        )}

        {/* Soft contrast scrim ONLY behind each label zone in "over-footage" mode */}
        {useOverFootage && CONFIG.scrimOpacity > 0 && (
          <div
            style={{
              position: "absolute",
              inset: 0,
              opacity: textOpacity * CONFIG.scrimOpacity,
              background: isVertical
                ? `radial-gradient(ellipse 85% 24% at 47% 28%, #000 0%, transparent 100%), radial-gradient(ellipse 85% 24% at 47% 66%, #000 0%, transparent 100%)`
                : `radial-gradient(ellipse 38% 36% at 25% 50%, #000 0%, transparent 100%), radial-gradient(ellipse 38% 36% at 75% 50%, #000 0%, transparent 100%)`,
            }}
          />
        )}

        {isVertical ? (
          <div style={{ position: "absolute", inset: 0 }}>
            {/* Top label inside 9:16 safe zone (12%..78% H, 8%..86% W) */}
            <div
              style={{
                position: "absolute",
                left: safeLeft,
                right: safeRight,
                top: height * (useOverFootage ? 0.28 : 0.25) - fontSize * 0.6,
                display: "flex",
                flexDirection: "column",
                alignItems: "center",
                justifyContent: "center",
                gap: Math.round(unit * 0.014),
                opacity: textOpacity,
                transform: `translateY(${slideDist}px)`,
              }}
            >
              {CONFIG.showEdgeDots && (
                <div
                  style={{
                    width: dotSize,
                    height: dotSize,
                    borderRadius: "50%",
                    background: CONFIG.accentA,
                    opacity: dotOpacity,
                    boxShadow: useOverFootage ? "0 1px 6px rgba(0,0,0,0.45)" : "none",
                  }}
                />
              )}
              <div
                style={{
                  color: CONFIG.ink,
                  fontSize,
                  fontWeight,
                  letterSpacing: `${trackingEm.toFixed(3)}em`,
                  textIndent: `${trackingEm.toFixed(3)}em`,
                  textTransform: "uppercase",
                  whiteSpace: "nowrap",
                  maxWidth: "100%",
                  textAlign: "center",
                  textShadow,
                }}
              >
                {CONFIG.placeA}
              </div>
            </div>

            {/* Bottom label inside 9:16 safe zone (<= 78% H!) */}
            <div
              style={{
                position: "absolute",
                left: safeLeft,
                right: safeRight,
                top: height * (useOverFootage ? 0.66 : 0.72) - fontSize * 0.6,
                display: "flex",
                flexDirection: "column",
                alignItems: "center",
                justifyContent: "center",
                gap: Math.round(unit * 0.014),
                opacity: textOpacity,
                transform: `translateY(${-slideDist}px)`,
              }}
            >
              <div
                style={{
                  color: CONFIG.ink,
                  fontSize,
                  fontWeight,
                  letterSpacing: `${trackingEm.toFixed(3)}em`,
                  textIndent: `${trackingEm.toFixed(3)}em`,
                  textTransform: "uppercase",
                  whiteSpace: "nowrap",
                  maxWidth: "100%",
                  textAlign: "center",
                  textShadow,
                }}
              >
                {CONFIG.placeB}
              </div>
              {CONFIG.showEdgeDots && (
                <div
                  style={{
                    width: dotSize,
                    height: dotSize,
                    borderRadius: "50%",
                    background: CONFIG.accentB,
                    opacity: dotOpacity,
                    boxShadow: useOverFootage ? "0 1px 6px rgba(0,0,0,0.45)" : "none",
                  }}
                />
              )}
            </div>
          </div>
        ) : (
          <div style={{ position: "absolute", inset: 0 }}>
            {/* Left label */}
            <div
              style={{
                position: "absolute",
                left: 0,
                width: width * 0.5,
                top: 0,
                bottom: 0,
                display: "flex",
                flexDirection: "column",
                alignItems: "center",
                justifyContent: "center",
                gap: Math.round(unit * 0.016),
                opacity: textOpacity,
                transform: `translateX(${slideDist}px)`,
              }}
            >
              {CONFIG.showEdgeDots && (
                <div
                  style={{
                    width: dotSize,
                    height: dotSize,
                    borderRadius: "50%",
                    background: CONFIG.accentA,
                    opacity: dotOpacity,
                  }}
                />
              )}
              <div
                style={{
                  color: CONFIG.ink,
                  fontSize,
                  fontWeight,
                  letterSpacing: `${trackingEm.toFixed(3)}em`,
                  textIndent: `${trackingEm.toFixed(3)}em`,
                  textTransform: "uppercase",
                  whiteSpace: "nowrap",
                  maxWidth: width * 0.42,
                  textAlign: "center",
                  textShadow,
                }}
              >
                {CONFIG.placeA}
              </div>
            </div>

            {/* Right label */}
            <div
              style={{
                position: "absolute",
                left: width * 0.5,
                width: width * 0.5,
                top: 0,
                bottom: 0,
                display: "flex",
                flexDirection: "column",
                alignItems: "center",
                justifyContent: "center",
                gap: Math.round(unit * 0.016),
                opacity: textOpacity,
                transform: `translateX(${-slideDist}px)`,
              }}
            >
              {CONFIG.showEdgeDots && (
                <div
                  style={{
                    width: dotSize,
                    height: dotSize,
                    borderRadius: "50%",
                    background: CONFIG.accentB,
                    opacity: dotOpacity,
                  }}
                />
              )}
              <div
                style={{
                  color: CONFIG.ink,
                  fontSize,
                  fontWeight,
                  letterSpacing: `${trackingEm.toFixed(3)}em`,
                  textIndent: `${trackingEm.toFixed(3)}em`,
                  textTransform: "uppercase",
                  whiteSpace: "nowrap",
                  maxWidth: width * 0.42,
                  textAlign: "center",
                  textShadow,
                }}
              >
                {CONFIG.placeB}
              </div>
            </div>
          </div>
        )}
      </div>
    );
  };

  const tSafe = Math.max(0, Math.min(tMax, time));
  const isMoving = tSafe >= CONFIG.revealStart && tSafe <= CONFIG.revealEnd;
  if (!isMoving) {
    return renderFrame(tSafe);
  }
  return (
    <div style={{ position: "relative", width, height }}>
      <MotionBlur time={tSafe} fps={safeFps} shutter={120} samples={8} render={renderFrame} />
    </div>
  );
}
