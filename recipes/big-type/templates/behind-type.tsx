import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, frame, fps, width, height, assets }) {
  const CONFIG = {
    accent: "#F15E07",
    // Set transparent: true when placed on a timeline with captionComposition={{ mode: "behind-subject" }}
    // (50x faster GPU compositing with `plastic mattes`). Optional assets.bg / assets.person render if bound.
    transparent: true,
    fontFamily: "Montserrat, Inter, sans-serif",
    fontWeight: 900,
    duration: 12.966666667,
    // Giant uppercase display cues hard-swapping on exact spoken phrases (verbatim, no dropped words).
    // Each line auto-fits edge-to-edge in both 16:9 and 9:16; vertical framing sits across head/neck
    // rather than wide torso so at most 1-2 letters sit behind the person and every word reads cleanly.
    cues: [
      { start: 0.266666667, end: 1.1, lines: ["EVERY", "REAL CRAFT"] },
      { start: 1.1, end: 1.633333333, lines: ["COMES", "DOWN TO"] },
      { start: 1.633333333, end: 2.233333333, lines: ["TWO", "THINGS"] },
      { start: 2.233333333, end: 3.433333333, lines: ["STEP OFF", "THE SIDELINES"] },
      { start: 3.433333333, end: 4.533333333, lines: ["AND TRUST", "YOUR HANDS"] },
      { start: 4.533333333, end: 5.1, lines: ["WELDERS"] },
      { start: 5.1, end: 5.666666667, lines: ["CLIMBERS"] },
      { start: 5.666666667, end: 6.2, lines: ["SAILORS"] },
      { start: 6.2, end: 6.566666667, lines: ["RUNNERS"] },
      { start: 6.566666667, end: 7.166666667, lines: ["AND", "SURGEONS"] },
      { start: 7.166666667, end: 7.6, lines: ["NEVER", "WAIT"] },
      { start: 7.6, end: 8.133333333, lines: ["UNTIL", "THE WORK"] },
      { start: 8.133333333, end: 8.7, lines: ["FEELS", "EASY"] },
      { start: 8.7, end: 9.7, lines: ["WHEN THE CLOCK", "IS RUNNING"] },
      { start: 9.7, end: 10.766666667, lines: ["AND THE MARGIN", "IS ZERO"] },
      { start: 10.766666667, end: 11.566666667, lines: ["WHAT", "HAPPENS?"] },
      { start: 11.566666667, end: 12.0, lines: ["THEY"] },
      { start: 12.0, end: 12.966666667, lines: ["BUILD"], hero: true },
    ],
  };

  const rate = fps || 30;
  const f = typeof frame === "number" ? frame : Math.round(time * rate);
  const tNow = f / rate;
  const isPortrait = height > width;

  const clamp01 = (v) => Math.max(0, Math.min(1, v));
  const easeOutCubic = (u) => 1 - Math.pow(1 - clamp01(u), 3);

  // Calibrated uppercase advance width for Montserrat 900 at letterSpacing -0.035em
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

  // Portrait helper: keep 2 to 3 big lines inside phone safe margins (never 4-5 cramped lines)
  const adaptLines = (rawLines) => {
    if (!isPortrait) return rawLines;
    if (rawLines.length >= 3) return rawLines.slice(0, 3);
    const out = [];
    for (let i = 0; i < rawLines.length; i++) {
      const line = rawLines[i].trim();
      const words = line.split(/\s+/);
      if (words.length >= 2 && line.length >= 11 && out.length + (rawLines.length - i) < 3) {
        const mid = Math.ceil(words.length / 2);
        out.push(words.slice(0, mid).join(" "));
        out.push(words.slice(mid).join(" "));
      } else {
        out.push(line);
      }
    }
    return out;
  };

  const activeCue = (() => {
    for (let i = CONFIG.cues.length - 1; i >= 0; i--) {
      const c = CONFIG.cues[i];
      if (tNow >= c.start - 0.0001 && tNow < c.end - 0.0001) return c;
    }
    return null;
  })();

  const renderCueText = (sampleT) => {
    if (!activeCue) return null;
    const lines = adaptLines(activeCue.lines);
    const padX = isPortrait ? width * 0.045 : activeCue.hero ? width * 0.012 : width * 0.014;
    const availW = width - padX * 2;
    const availH = isPortrait ? height * 0.56 : activeCue.hero ? height * 0.90 : height * 0.80;
    const lineHeight = activeCue.hero ? 0.85 : lines.length >= 3 ? 0.84 : 0.86;
    const maxCap = isPortrait ? height * 0.25 : activeCue.hero ? height * 0.56 : lines.length === 1 ? height * 0.54 : height * 0.44;

    // Compute per-line font size so short companion lines ("CRAFT", "TRUST", "TWO") scale up
    // to span edge-to-edge on BOTH sides of the person instead of hiding behind the torso.
    const rawSizes = lines.map((ln) => Math.min(availW / measureUnits(ln), maxCap));
    const minLineSize = Math.min(...rawSizes);
    // Keep typographic harmony: cap largest line at 1.48x the smallest line
    let sizes = rawSizes.map((s) => Math.min(s, minLineSize * 1.48));
    // Scale whole block down uniformly if total height exceeds availH
    const totalH = sizes.reduce((acc, s) => acc + s * lineHeight, 0) + sizes[0] * 0.10;
    if (totalH > availH) {
      const k = availH / totalH;
      sizes = sizes.map((s) => Math.max(36, s * k));
    }

    // Crisp 2-frame snap punch on cue onset, settling hard onto 1.0
    const age = Math.max(0, sampleT - activeCue.start);
    const snapU = easeOutCubic(age / 0.067);
    const punchScale = activeCue.hero ? 1.0 : 1.0 + (1 - snapU) * 0.042;

    return (
      <div
        style={{
          position: "absolute",
          inset: 0,
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: isPortrait ? "flex-start" : "center",
          paddingTop: isPortrait ? height * 0.12 : 0,
          paddingBottom: isPortrait ? 0 : activeCue.hero ? 0 : height * 0.08,
          paddingLeft: padX,
          paddingRight: padX,
          boxSizing: "border-box",
          transform: `scale(${punchScale})`,
          transformOrigin: "50% 50%",
        }}
      >
        {lines.map((line, idx) => (
          <div
            key={`${activeCue.start}-${idx}`}
            style={{
              fontFamily: CONFIG.fontFamily,
              fontWeight: CONFIG.fontWeight,
              fontSize: sizes[idx],
              lineHeight,
              letterSpacing: "-0.035em",
              color: CONFIG.accent,
              textTransform: "uppercase",
              whiteSpace: "nowrap",
              textAlign: "center",
            }}
          >
            {line}
          </div>
        ))}
      </div>
    );
  };

  const cueAge = activeCue ? Math.max(0, tNow - activeCue.start) : 1;
  const inSnap = activeCue && !activeCue.hero && cueAge < 0.07;

  // Optional self-contained asset mode if a user explicitly passes assets.bg / assets.person
  const bgAsset = assets && assets.bg;
  const personAsset = assets && assets.person;
  const bwFilter = "grayscale(1) contrast(1.38) brightness(0.96)";

  return (
    <div
      style={{
        position: "relative",
        width,
        height,
        overflow: "hidden",
        background: CONFIG.transparent && !bgAsset ? "transparent" : "#050505",
      }}
    >
      {bgAsset && (
        <img
          src={bgAsset.url}
          style={{ position: "absolute", inset: 0, width: "100%", height: "100%", objectFit: "cover", filter: bwFilter }}
        />
      )}

      <div style={{ position: "absolute", inset: 0 }}>
        {inSnap ? (
          <MotionBlur time={time} fps={rate} samples={8} shutter={140} render={renderCueText} />
        ) : (
          renderCueText(tNow)
        )}
      </div>

      {personAsset && (
        <img
          src={personAsset.url}
          style={{ position: "absolute", inset: 0, width: "100%", height: "100%", objectFit: "cover", filter: bwFilter }}
        />
      )}
    </div>
  );
}
