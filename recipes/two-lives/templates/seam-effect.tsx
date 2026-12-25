import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, frame, fps, width, height, assets }) {
  // === CONFIG (edit only this block to reuse for another topic) ===
  const CONFIG = {
    mode: "rule-break", // "slide-open" | "lead-lag" | "swap" | "phone-bridge" | "rule-break" | "merge"
    orientation: "auto", // "auto" | "horizontal" | "vertical"
    slideBars: "auto", // "auto" disables solid black bars on 9:16 ("none"), keeps "matte" on 16:9
    bgColor: "#000000",
    accentA: "#D8A673",
    accentB: "#6F97B8",
    fontFamily: "Inter",
    darkSide: "right", // "right" | "left" | "top" | "bottom" (for mode="rule-break" / "lead-lag")
    duration: 2.8,
    moveStart: 0.0,
    moveDuration: 0.65,
    holdUntil: 1.95, // for mode="rule-break" / "phone-bridge": when dark half wakes or phone exits
    reopenDuration: 0.55,
    lagFrames: 4, // for mode="lead-lag": visual beat echo duration in frames
    vignetteStrength: 0.34,
    // phone-bridge: width as a fraction of min(width, height). 0 = auto (0.54 on 9:16, 0.30 on 16:9)
    phoneWidthRatio: 0,
    phoneLabel: "", // optional tiny caption inside phone fallback when no assets.screen is bound
    // Optional tap ripple inside phone-bridge screen (tapAt < 0 disables)
    tapAt: -1,
    tapX: 0.5, // 0..1 inside phone screen
    tapY: 0.82, // 0..1 inside phone screen
    tapColor: "", // empty = derived from accentA
    fitScaleA: 1.0,
    fitScaleB: 1.0,
    offsetXA: 0,
    offsetYA: 0,
    offsetXB: 0,
    offsetYB: 0,
    flipA: false,
    flipB: false,
  };
  // ================================================================

  const isVertical =
    CONFIG.orientation === "vertical" ||
    (CONFIG.orientation === "auto" && height > width);
  const safeFps = fps > 0 ? fps : 25;
  const tSafe = Math.max(0, Math.min(CONFIG.duration, time));

  const clamp01 = (v) => Math.max(0, Math.min(1, v));
  const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -10 * x));
  const easeInOutCubic = (x) =>
    x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
  const easeOutCubic = (x) => 1 - Math.pow(1 - x, 3);

  const hasAssetA = Boolean(assets && assets.sideA && assets.sideA.url);
  const hasAssetB = Boolean(assets && assets.sideB && assets.sideB.url);

  const halfImgStyle = (scale, ox, oy, flip) => ({
    position: "absolute",
    inset: 0,
    width: "100%",
    height: "100%",
    objectFit: "cover",
    transform: `translate(${ox * width}px, ${oy * height}px) scale(${flip ? -scale : scale}, ${scale})`,
    transformOrigin: "center center",
  });

  const renderFrame = (t) => {
    const pMove = clamp01((t - CONFIG.moveStart) / Math.max(0.04, CONFIG.moveDuration));

    // MODE 1: slide-open — matte panels open away from the center seam (auto soft veil on 9:16 so NO black bars appear!)
    if (CONFIG.mode === "slide-open") {
      const useBars =
        CONFIG.slideBars === "matte" ||
        (CONFIG.slideBars === "auto" && !isVertical);
      const e = easeOutExpo(pMove);
      if (e >= 0.999) {
        return <div style={{ width, height, background: "transparent" }} />;
      }
      if (!useBars) {
        const veilCol = `color-mix(in srgb, ${CONFIG.accentA} 40%, ${CONFIG.accentB} 40%)`;
        return (
          <div style={{ position: "relative", width, height, overflow: "hidden" }}>
            <div
              style={{
                position: "absolute",
                inset: 0,
                opacity: (1 - e) * 0.24,
                background: isVertical
                  ? `linear-gradient(180deg, transparent ${Math.max(0, 48 - e * 48)}%, ${veilCol} 50%, transparent ${Math.min(100, 52 + e * 48)}%)`
                  : `linear-gradient(90deg, transparent ${Math.max(0, 48 - e * 48)}%, ${veilCol} 50%, transparent ${Math.min(100, 52 + e * 48)}%)`,
              }}
            />
          </div>
        );
      }
      const cover = (1 - e) * 50;
      return (
        <div style={{ position: "relative", width, height, overflow: "hidden" }}>
          {isVertical ? (
            <>
              <div style={{ position: "absolute", left: 0, right: 0, top: 0, height: `${cover}%`, background: CONFIG.bgColor }} />
              <div style={{ position: "absolute", left: 0, right: 0, bottom: 0, height: `${cover}%`, background: CONFIG.bgColor }} />
            </>
          ) : (
            <>
              <div style={{ position: "absolute", top: 0, bottom: 0, left: 0, width: `${cover}%`, background: CONFIG.bgColor }} />
              <div style={{ position: "absolute", top: 0, bottom: 0, right: 0, width: `${cover}%`, background: CONFIG.bgColor }} />
            </>
          )}
        </div>
      );
    }

    // MODE 2: lead-lag — trailing half flashes from shadow to catch up after lagFrames
    if (CONFIG.mode === "lead-lag") {
      const lagSec = Math.max(1, CONFIG.lagFrames) / safeFps;
      const lagP = clamp01(t / lagSec);
      const wake = easeOutCubic(clamp01((t - lagSec) / Math.max(0.08, lagSec * 1.4)));
      const shade = lagP < 1 ? 0.92 : 0.92 * (1 - wake);
      if (shade <= 0.005) {
        return <div style={{ width, height, background: "transparent" }} />;
      }
      const side = CONFIG.darkSide;
      const box = isVertical
        ? side === "top"
          ? { left: 0, right: 0, top: 0, height: height * 0.5 }
          : { left: 0, right: 0, bottom: 0, height: height * 0.5 }
        : side === "left"
          ? { top: 0, bottom: 0, left: 0, width: width * 0.5 }
          : { top: 0, bottom: 0, right: 0, width: width * 0.5 };
      return (
        <div style={{ position: "relative", width, height, overflow: "hidden" }}>
          <div style={{ position: "absolute", ...box, background: CONFIG.bgColor, opacity: shade }} />
        </div>
      );
    }

    // MODE 3: swap — left/right (or top/bottom) glide smoothly across the seam and swap places
    if (CONFIG.mode === "swap") {
      const e = easeInOutCubic(pMove);
      if (hasAssetA && hasAssetB) {
        const zoom = 1 + 0.045 * Math.sin(e * Math.PI);
        return (
          <div style={{ position: "relative", width, height, overflow: "hidden", background: CONFIG.bgColor }}>
            <div
              style={{
                position: "absolute",
                ...(isVertical
                  ? { left: 0, right: 0, top: 0, height: height * 0.5, transform: `translateY(${e * height * 0.5}px)` }
                  : { top: 0, bottom: 0, left: 0, width: width * 0.5, transform: `translateX(${e * width * 0.5}px)` }),
                overflow: "hidden",
              }}
            >
              <img src={assets.sideA.url} style={halfImgStyle(CONFIG.fitScaleA * zoom, CONFIG.offsetXA, CONFIG.offsetYA, CONFIG.flipA)} />
            </div>
            <div
              style={{
                position: "absolute",
                ...(isVertical
                  ? { left: 0, right: 0, top: height * 0.5, height: height * 0.5, transform: `translateY(${-e * height * 0.5}px)` }
                  : { top: 0, bottom: 0, left: width * 0.5, width: width * 0.5, transform: `translateX(${-e * width * 0.5}px)` }),
                overflow: "hidden",
              }}
            >
              <img src={assets.sideB.url} style={halfImgStyle(CONFIG.fitScaleB * zoom, CONFIG.offsetXB, CONFIG.offsetYB, CONFIG.flipB)} />
            </div>
          </div>
        );
      }
      const pulse = Math.sin(e * Math.PI);
      const wash = `color-mix(in srgb, ${CONFIG.accentA} 24%, ${CONFIG.accentB} 24%)`;
      return (
        <div style={{ position: "relative", width, height, overflow: "hidden" }}>
          <div
            style={{
              position: "absolute",
              inset: 0,
              opacity: pulse * 0.5,
              background: isVertical
                ? `linear-gradient(180deg, transparent 35%, ${wash} 50%, transparent 65%)`
                : `linear-gradient(90deg, transparent 35%, ${wash} 50%, transparent 65%)`,
            }}
          />
        </div>
      );
    }

    // MODE 3B: phone-bridge — real portrait phone capture (1206x2622) straddling the seam, half in each world
    if (CONFIG.mode === "phone-bridge") {
      const unit = Math.min(width, height);
      const enterE = easeOutExpo(clamp01((t - CONFIG.moveStart) / Math.max(0.1, CONFIG.moveDuration)));
      const exitP = clamp01((t - CONFIG.holdUntil) / Math.max(0.1, CONFIG.reopenDuration));
      const exitE = easeInOutCubic(exitP);
      const vis = enterE * (1 - exitE);

      // Actually use CONFIG.phoneWidthRatio (0 = smart auto default; clamped to safe height on 9:16!)
      const ratio = CONFIG.phoneWidthRatio > 0 ? CONFIG.phoneWidthRatio : isVertical ? 0.54 : 0.3;
      const maxH = isVertical ? height * 0.63 : height * 0.78;
      const rawW = unit * ratio;
      const pH = Math.min(maxH, Math.round(rawW * (2622 / 1206)));
      const pW = Math.round(pH * (1206 / 2622));

      const bezel = Math.max(6, Math.round(pW * 0.032));
      const rad = Math.round(pW * 0.14);
      const innerRad = Math.max(8, rad - bezel);
      const floatY = (1 - enterE) * unit * 0.06 + exitE * -unit * 0.04 + Math.sin(t * 1.8) * unit * 0.004;
      const scale = 0.94 + 0.06 * enterE - 0.03 * exitE;
      const hasScreen = Boolean(assets && assets.screen && assets.screen.url);
      const glowA = `color-mix(in srgb, ${CONFIG.accentA} 45%, transparent)`;
      const glowB = `color-mix(in srgb, ${CONFIG.accentB} 45%, transparent)`;

      // Optional tap ripple inside screen
      const tapActive = CONFIG.tapAt >= 0 && t >= CONFIG.tapAt && t <= CONFIG.tapAt + 0.55;
      const tapP = tapActive ? clamp01((t - CONFIG.tapAt) / 0.55) : 0;
      const tapE = easeOutCubic(tapP);
      const tapCol = CONFIG.tapColor || `color-mix(in srgb, ${CONFIG.accentA} 65%, #ffffff)`;
      const pressScale = tapActive && tapP < 0.22 ? 1 - 0.015 * Math.sin((tapP / 0.22) * Math.PI) : 1;

      return (
        <div
          style={{
            position: "relative",
            width,
            height,
            overflow: "hidden",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            opacity: vis,
            // Respect 9:16 safe area (12%..78% H -> center 45%, 8%..86% W -> center 47%)
            paddingBottom: isVertical ? height * 0.1 : 0,
            paddingRight: isVertical ? width * 0.06 : 0,
            boxSizing: "border-box",
          }}
        >
          <div style={{ position: "absolute", inset: 0, background: "rgba(0,0,0,0.28)" }} />
          <div
            style={{
              position: "absolute",
              width: pW * 1.75,
              height: pH * 1.25,
              borderRadius: "50%",
              background: isVertical
                ? `linear-gradient(180deg, ${glowA} 0%, transparent 50%, ${glowB} 100%)`
                : `linear-gradient(90deg, ${glowA} 0%, transparent 50%, ${glowB} 100%)`,
              filter: `blur(${Math.round(pW * 0.18)}px)`,
              opacity: 0.72,
            }}
          />
          <div
            style={{
              position: "relative",
              width: pW,
              height: pH,
              borderRadius: rad,
              padding: bezel,
              boxSizing: "border-box",
              background: "linear-gradient(145deg, #2e3036 0%, #16171a 52%, #2a2c32 100%)",
              boxShadow: `0 ${Math.round(pW * 0.1)}px ${Math.round(pW * 0.24)}px rgba(0,0,0,0.62), inset 0 0 0 1px rgba(255,255,255,0.16)`,
              transform: `translateY(${floatY}px) scale(${scale * pressScale})`,
            }}
          >
            <div
              style={{
                position: "relative",
                width: "100%",
                height: "100%",
                borderRadius: innerRad,
                overflow: "hidden",
                background: "#111317",
              }}
            >
              {hasScreen ? (
                <img
                  src={assets.screen.url}
                  style={{ width: "100%", height: "100%", objectFit: "cover", display: "block" }}
                />
              ) : (
                <div
                  style={{
                    width: "100%",
                    height: "100%",
                    background: `linear-gradient(${isVertical ? "180deg" : "90deg"}, color-mix(in srgb, ${CONFIG.accentA} 26%, #181a1f) 0%, #14161b 50%, color-mix(in srgb, ${CONFIG.accentB} 26%, #181a1f) 100%)`,
                    display: "flex",
                    flexDirection: "column",
                    alignItems: "center",
                    justifyContent: "center",
                    gap: Math.round(pW * 0.06),
                    padding: Math.round(pW * 0.1),
                    boxSizing: "border-box",
                  }}
                >
                  <div style={{ width: "78%", height: Math.round(pW * 0.14), borderRadius: 999, background: "rgba(255,255,255,0.14)" }} />
                  <div style={{ width: "56%", height: Math.round(pW * 0.05), borderRadius: 999, background: "rgba(255,255,255,0.28)" }} />
                  {CONFIG.phoneLabel && (
                    <div
                      style={{
                        color: "rgba(255,255,255,0.86)",
                        fontFamily: `"${CONFIG.fontFamily}", "Inter", sans-serif`,
                        fontSize: Math.round(pW * 0.068),
                        fontWeight: 500,
                        letterSpacing: "0.08em",
                        textAlign: "center",
                      }}
                    >
                      {CONFIG.phoneLabel}
                    </div>
                  )}
                </div>
              )}

              {/* Optional tap ripple inside screen */}
              {tapActive && (
                <div
                  style={{
                    position: "absolute",
                    left: `${CONFIG.tapX * 100}%`,
                    top: `${CONFIG.tapY * 100}%`,
                    width: Math.round(pW * (0.14 + 0.34 * tapE)),
                    height: Math.round(pW * (0.14 + 0.34 * tapE)),
                    borderRadius: "50%",
                    transform: "translate(-50%, -50%)",
                    border: `${Math.max(2, Math.round(pW * 0.012))}px solid ${tapCol}`,
                    background: `color-mix(in srgb, ${tapCol} 22%, transparent)`,
                    opacity: (1 - tapE) * 0.95,
                    pointerEvents: "none",
                  }}
                />
              )}

              <div
                style={{
                  position: "absolute",
                  inset: 0,
                  background: "linear-gradient(125deg, rgba(255,255,255,0.14) 0%, rgba(255,255,255,0.03) 34%, transparent 52%)",
                  pointerEvents: "none",
                }}
              />
            </div>
          </div>
        </div>
      );
    }

    // MODE 4: rule-break — one half goes dark while the other waits, then gently reopens
    if (CONFIG.mode === "rule-break") {
      const darkIn = easeOutCubic(clamp01((t - CONFIG.moveStart) / Math.max(0.08, CONFIG.moveDuration)));
      const reopenP = clamp01((t - CONFIG.holdUntil) / Math.max(0.08, CONFIG.reopenDuration));
      const darkOut = easeInOutCubic(reopenP);
      const darkness = darkIn * (1 - darkOut);
      const side = CONFIG.darkSide;

      const darkBox = isVertical
        ? side === "top"
          ? { left: 0, right: 0, top: 0, height: height * 0.5 }
          : { left: 0, right: 0, bottom: 0, height: height * 0.5 }
        : side === "left"
          ? { top: 0, bottom: 0, left: 0, width: width * 0.5 }
          : { top: 0, bottom: 0, right: 0, width: width * 0.5 };

      const waitBox = isVertical
        ? side === "top"
          ? { left: 0, right: 0, bottom: 0, height: height * 0.5 }
          : { left: 0, right: 0, top: 0, height: height * 0.5 }
        : side === "left"
          ? { top: 0, bottom: 0, right: 0, width: width * 0.5 }
          : { top: 0, bottom: 0, left: 0, width: width * 0.5 };

      const breath = 0.88 + 0.12 * Math.sin(t * 2.4);
      const vigCol = `rgba(0,0,0,${(CONFIG.vignetteStrength * darkness * breath).toFixed(3)})`;

      return (
        <div style={{ position: "relative", width, height, overflow: "hidden" }}>
          <div style={{ position: "absolute", ...darkBox, background: CONFIG.bgColor, opacity: darkness }} />
          <div style={{ position: "absolute", ...waitBox, background: `radial-gradient(ellipse at center, transparent 42%, ${vigCol} 100%)`, opacity: darkness }} />
        </div>
      );
    }

    // MODE 5: merge — soft unified light-veil that erases the center seam into one frame
    const e = easeInOutCubic(pMove);
    const veilPeak = Math.sin(e * Math.PI);
    const mergedTint = `color-mix(in srgb, ${CONFIG.accentA} 62%, ${CONFIG.accentB} 38%)`;
    return (
      <div style={{ position: "relative", width, height, overflow: "hidden" }}>
        <div
          style={{
            position: "absolute",
            inset: 0,
            opacity: veilPeak * 0.28,
            background: isVertical
              ? `linear-gradient(180deg, transparent 22%, ${mergedTint} 50%, transparent 78%)`
              : `linear-gradient(90deg, transparent 22%, ${mergedTint} 50%, transparent 78%)`,
          }}
        />
      </div>
    );
  };

  const activeBlur =
    (CONFIG.mode === "slide-open" && tSafe >= CONFIG.moveStart && tSafe <= CONFIG.moveStart + CONFIG.moveDuration) ||
    (CONFIG.mode === "swap" && tSafe >= CONFIG.moveStart && tSafe <= CONFIG.moveStart + CONFIG.moveDuration) ||
    (CONFIG.mode === "phone-bridge" &&
      ((tSafe >= CONFIG.moveStart && tSafe <= CONFIG.moveStart + CONFIG.moveDuration) ||
        (tSafe >= CONFIG.holdUntil && tSafe <= CONFIG.holdUntil + CONFIG.reopenDuration)));
  if (!activeBlur) {
    return renderFrame(tSafe);
  }
  return (
    <div style={{ position: "relative", width, height }}>
      <MotionBlur
        time={tSafe}
        fps={safeFps}
        shutter={CONFIG.mode === "phone-bridge" ? 150 : 180}
        samples={CONFIG.mode === "swap" ? 24 : CONFIG.mode === "phone-bridge" ? 12 : 16}
        render={renderFrame}
      />
    </div>
  );
}
