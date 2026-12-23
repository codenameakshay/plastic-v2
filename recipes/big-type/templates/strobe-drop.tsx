import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, frame, fps, width, height, assets }) {
  const CONFIG = {
    accent: "#F15E07",
    bg: "#000000",
    heroWord: "BUILD",
    fontFamily: "Montserrat, Inter, sans-serif",
    fontWeight: 900,
    duration: 2.133333333, // 64 frames at 30 fps (12.967s -> 15.100s)
    wordEndFrame: 36, // 1.200s: giant hero word stays locked through strobe bridge
    breathStartFrame: 58, // 1.933s: last 6 frames (0.20s) pure black breath before burst
    bwContrast: 1.48,
    bwBrightness: 0.78,
    // Exact frame schedule across 64 frames matching high-impact strobe-drop rhythm:
    // 'B'=black, 'A'=clipA, 'AI'=clipA inverted flash, 'C'=clipB, 'CI'=clipB inverted flash
    pattern: [
      // f0..35: heroWord pinned on top while background strobes
      "B", "B", "B", "A", "A", "A", "A", "A", "A", "A", "AI", "AI",
      "B", "B", "B", "B", "B", "B", "C", "C", "C", "C", "C", "C",
      "C", "C", "C", "B", "B", "B", "B", "B", "B", "A", "A", "A",
      // f36..57: heroWord cuts out; rapid 1-frame black strobes + violent shaking impact
      "B", "CI", "C", "B", "C", "C", "B", "B", "B", "B", "B", "B",
      "C", "C", "C", "B", "C", "C", "C", "C", "C", "C",
      // f58..63: 0.20s pure black breath
      "B", "B", "B", "B", "B", "B",
    ],
  };

  const rate = fps || 30;
  const f = typeof frame === "number" ? frame : Math.round(time * rate);
  const isPortrait = height > width;
  const clampedF = Math.max(0, Math.min(CONFIG.pattern.length - 1, f));
  const code = CONFIG.pattern[clampedF] || "B";
  const showWord = f < CONFIG.wordEndFrame;
  const isBreath = f >= CONFIG.breathStartFrame || code === "B";

  // Same exact font-fit formula as behind-type.tsx so the hero word matches pixel-for-pixel across the cut
  const measureUnits = (str) => {
    let total = 0;
    const upper = str.toUpperCase();
    for (let i = 0; i < upper.length; i++) {
      const ch = upper[i];
      if (ch === " ") total += 0.29;
      else if (ch === "I" || ch === "!" || ch === "'") total += 0.34;
      else if (ch === "J" || ch === "L" || ch === "F" || ch === "T") total += 0.64;
      else if (ch === "M" || ch === "W") total += 1.01;
      else if (ch === "O" || ch === "Q" || ch === "G" || ch === "D" || ch === "C") total += 0.83;
      else if (ch === "?") total += 0.67;
      else total += 0.76;
    }
    return Math.max(1.2, total - Math.max(0, upper.length - 1) * 0.035);
  };

  const padX = isPortrait ? width * 0.045 : width * 0.012;
  const availW = width - padX * 2;
  const availH = isPortrait ? height * 0.56 : height * 0.90;
  const maxCap = isPortrait ? height * 0.25 : height * 0.56;
  const fontSize = Math.max(40, Math.min(availW / measureUnits(CONFIG.heroWord), availH / 0.99, maxCap));

  const assetKey = code.startsWith("A") ? "clipA" : "clipB";
  const inverted = code.endsWith("I");
  const vid = assets && assets[assetKey];
  const shaking = !isBreath && f >= CONFIG.wordEndFrame;

  const renderFootage = (sampleT) => {
    if (isBreath) return null;
    const sf = sampleT * rate;
    // Aggressive kinetic zoom + shake during impact frames
    const progress = Math.max(0, Math.min(1, sampleT / CONFIG.duration));
    const baseScale = shaking ? 1.12 + 0.08 * Math.sin(sf * 1.9) : 1.04 + progress * 0.1;
    const jx = shaking ? Math.sin(sf * 31.7) * width * 0.018 : Math.sin(sf * 9.3) * width * 0.005;
    const jy = shaking ? Math.cos(sf * 43.1) * height * 0.022 : Math.cos(sf * 7.1) * height * 0.005;
    const rot = shaking ? Math.sin(sf * 23.3) * 1.8 : 0;

    const filt = inverted
      ? `grayscale(1) invert(1) contrast(${CONFIG.bwContrast + 0.25}) brightness(1.05)`
      : `grayscale(1) contrast(${CONFIG.bwContrast}) brightness(${CONFIG.bwBrightness})`;

    return (
      <div
        style={{
          position: "absolute",
          inset: 0,
          transform: `translate(${jx}px, ${jy}px) scale(${baseScale}) rotate(${rot}deg)`,
          transformOrigin: "50% 50%",
        }}
      >
        {vid ? (
          <img
            src={vid.url}
            style={{
              width: "100%",
              height: "100%",
              objectFit: "cover",
              filter: filt,
            }}
          />
        ) : (
          <div
            style={{
              width: "100%",
              height: "100%",
              background: inverted
                ? "radial-gradient(circle at 50% 50%, #f5f5f5 0%, #c8c8c8 55%, #777777 100%)"
                : "radial-gradient(circle at 50% 50%, #666666 0%, #1c1c1c 65%, #000000 100%)",
            }}
          />
        )}
      </div>
    );
  };

  return (
    <div style={{ position: "relative", width, height, overflow: "hidden", background: CONFIG.bg }}>
      {shaking ? (
        <MotionBlur time={time} fps={rate} samples={12} shutter={180} render={renderFootage} />
      ) : (
        renderFootage(time)
      )}

      {showWord && (
        <div
          style={{
            position: "absolute",
            inset: 0,
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            justifyContent: isPortrait ? "flex-start" : "center",
            paddingTop: isPortrait ? height * 0.12 : 0,
            paddingLeft: padX,
            paddingRight: padX,
            boxSizing: "border-box",
          }}
        >
          <div
            style={{
              fontFamily: CONFIG.fontFamily,
              fontWeight: CONFIG.fontWeight,
              fontSize,
              lineHeight: 0.85,
              letterSpacing: "-0.035em",
              color: CONFIG.accent,
              textTransform: "uppercase",
              whiteSpace: "nowrap",
              textAlign: "center",
            }}
          >
            {CONFIG.heroWord}
          </div>
        </div>
      )}
    </div>
  );
}
