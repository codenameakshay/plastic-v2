export default function Graphic({ width, height }) {
  const CONFIG = {
    accent: "#F15E07",
    bg: "#000000",
    brandName: "plastic",
    // One-colour SVG path inside viewBox="0 0 100 100" centered at (50, 50)
    markPath:
      "M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z",
    wordmarkFont: "Playfair Display, Montserrat, Inter, sans-serif",
    wordmarkWeight: 600,
    letterSpacing: "-0.025em",
    // 'mark-left' | 'mark-right' | 'mark-only'
    layout: "mark-right",
  };

  const isPortrait = height > width;
  const unit = Math.min(width, height);
  const name = (CONFIG.brandName || "").trim();
  const hasName = name.length > 0 && CONFIG.layout !== "mark-only";
  const stackVertical = isPortrait && name.length > 8;

  // Auto-size lockup so 3-letter, 7-letter, or 14-letter brand names (lower, mixed, or ALL CAPS) stay crisp inside safe margins
  const safeW = width * (isPortrait ? 0.86 : 0.78);
  const baseFontSize = Math.round(unit * (isPortrait ? 0.20 : 0.34));
  const charFactor = 0.50;
  const markRatio = 0.78;
  const gapRatio = 0.14;

  const measureWordUnits = (str) => {
    let total = 0;
    for (let i = 0; i < str.length; i++) {
      const ch = str[i];
      if (ch === " ") total += 0.28;
      else if ("iljtfr1|!.,;:'".includes(ch)) total += 0.34;
      else if (ch === "m" || ch === "w") total += 0.88;
      else if (ch >= "a" && ch <= "z") total += 0.56;
      else if (ch === "I") total += 0.42;
      else if ("MWQG".includes(ch)) total += 0.92;
      else if (ch >= "A" && ch <= "Z") total += 0.76;
      else total += 0.62;
    }
    return total;
  };

  const wordUnits = Math.max(name.length * charFactor, measureWordUnits(name));
  const estInlineUnits = hasName
    ? Math.max(1.5, wordUnits) + (CONFIG.markPath ? markRatio + gapRatio : 0)
    : markRatio;

  const fontSize = hasName
    ? stackVertical
      ? Math.min(baseFontSize, Math.round(safeW / Math.max(2, wordUnits)))
      : Math.min(baseFontSize, Math.round(safeW / estInlineUnits))
    : baseFontSize;

  const markSize = hasName
    ? Math.round(fontSize * (stackVertical ? 0.92 : markRatio))
    : Math.round(unit * 0.22);

  const gap = Math.round(fontSize * (stackVertical ? 0.24 : gapRatio));

  const markEl = CONFIG.markPath ? (
    <svg
      width={markSize}
      height={markSize}
      viewBox="0 0 100 100"
      style={{ display: "block", flexShrink: 0, transform: stackVertical ? "none" : `translateY(${Math.round(fontSize * 0.11)}px)` }}
    >
      <path d={CONFIG.markPath} fill={CONFIG.accent} style={{ fillRule: "evenodd" }} />
    </svg>
  ) : null;

  const wordEl = hasName ? (
    <span
      style={{
        fontFamily: CONFIG.wordmarkFont,
        fontWeight: CONFIG.wordmarkWeight,
        fontSize,
        lineHeight: 1.0,
        letterSpacing: CONFIG.letterSpacing,
        color: CONFIG.accent,
        whiteSpace: "nowrap",
      }}
    >
      {name}
    </span>
  ) : null;

  return (
    <div
      style={{
        position: "relative",
        width,
        height,
        background: CONFIG.bg,
        display: "flex",
        flexDirection: stackVertical ? "column" : "row",
        alignItems: "center",
        justifyContent: "center",
        gap,
      }}
    >
      {CONFIG.layout === "mark-left" || stackVertical ? (
        <>
          {markEl}
          {wordEl}
        </>
      ) : (
        <>
          {wordEl}
          {markEl}
        </>
      )}
    </div>
  );
}
