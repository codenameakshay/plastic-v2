// size: 1920x1080 (16:9) or 1080x1920 (9:16 — safe band 8%..86% width, 12%..78% height)
// Noise-to-calm — Glitch headline overlay (transparent background).
// Four giant bold uppercase words torn by horizontal slices, restrained RGB channel split, block noise, and scanlines.
// At most 3 full-frame flashes per second (default: 1 brief bar flash in burst 0).
// Edit CONFIG only. Times are seconds from the start of THIS clip (use fractions of scene duration D).

export default function Graphic({ time, frame, width, height, fps = 30 }) {
  const CONFIG = {
    lines: ["YOUR EDIT", "IS A MESS"], // example headline (2 lines, typically 4 giant words)
    accent: "#E05A33",
    ink: "#FAFAF7",
    rgbLeft: "#FF2A4F",
    rgbRight: "#18F0E8",
    // Brand font stack: pass "MyBrandFont" or "MyBrandFont, Inter, sans-serif" (Google Font or pre-installed local font)
    fontFamily: "Archivo, Inter, sans-serif",
    fontWeight: 800,
    bursts: [
      { start: 0.0, end: 0.62, intensity: 1.0, showBarFlash: true },
      { start: 1.56, end: 1.78, intensity: 0.85, showBarFlash: false },
      { start: 3.10, end: 3.72, intensity: 0.92, showBarFlash: false },
    ],
    flashStart: 0.16,
    flashEnd: 0.24,
    flashColorA: "#C81D25",
    flashOpacity: 0.62,
    duration: 7.20,
    seed: 13,
  };

  const C = CONFIG;
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const A = { position: "absolute" };
  const hash = (n) => {
    const x = Math.sin((n + C.seed * 17.3) * 127.1 + 311.7) * 43758.5453123;
    return x - Math.floor(x);
  };
  const hexToRgb = (hex) => {
    const h = String(hex || "#E05A33").replace("#", "");
    const f = h.length === 3 ? h.split("").map((c) => c + c).join("") : h.slice(0, 6);
    const n = parseInt(f, 16) || 0;
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  // Standard lerp/GLSL order: t = 0 returns a, t = 1 returns b
  const mixHex = (a, b, t) => {
    const [r1, g1, b1] = hexToRgb(a);
    const [r2, g2, b2] = hexToRgb(b);
    const u = clamp(t, 0, 1);
    const ch = (x, y) => Math.round(x * (1 - u) + y * u).toString(16).padStart(2, "0");
    return `#${ch(r1, r2)}${ch(g1, g2)}${ch(b1, b2)}`;
  };
  // Accept single family name OR full CSS font stack without double-quoting
  const fontStack = String(C.fontFamily || "Archivo, Inter, sans-serif").includes(",")
    ? C.fontFamily
    : `"${C.fontFamily}", "Inter", sans-serif`;

  const active = C.bursts.find((b) => time >= b.start && time < b.end);
  if (!active) {
    return <div style={{ width, height, position: "relative" }} />;
  }

  const f = typeof frame === "number" ? frame : Math.round(time * fps);
  const gStep = Math.floor(f / 2);
  const localT = time - active.start;
  const burstDur = Math.max(0.05, active.end - active.start);
  const burstU = clamp(localT / burstDur, 0, 1);
  const edgeBoost = 0.50 + 0.50 * Math.sin(burstU * Math.PI);
  const power = active.intensity * (0.72 + 0.28 * hash(gStep * 3.1));

  const unit = Math.min(width, height);
  const isPortrait = height > width;

  // 9:16 fits cleanly inside the 8%..86% phone safe band (width = 78% centered at x = 47%)
  const safeLeft = isPortrait ? Math.round(width * 0.08) : 0;
  const safeW = isPortrait ? Math.round(width * 0.78) : width;
  const longestLineLen = Math.max(1, ...C.lines.map((s) => String(s).length));
  const rawBaseSize = isPortrait ? safeW * 0.24 : unit * 0.23;
  const estCharW = 0.61;
  const maxAllowedW = isPortrait ? safeW * 0.98 : width * 0.90;
  const fitSize = maxAllowedW / (longestLineLen * estCharW);
  const fontSize = Math.round(Math.min(rawBaseSize, fitSize));
  const lineHeight = 1.02;
  const letterSpacing = "-0.025em";

  const blockH = Math.round(fontSize * lineHeight * C.lines.length + fontSize * 0.22);
  const blockTop = Math.round((height - blockH) * (isPortrait ? 0.45 : 0.50));

  const spike = hash(gStep * 7.7) > 0.65 ? 1.45 : 0.65;
  const rgbShift = (isPortrait ? 8 : 9) * power * spike;
  const jitterY = (hash(gStep * 11.3) - 0.5) * 9 * power;

  const inBarFlash = active.showBarFlash && time >= C.flashStart && time < C.flashEnd;
  const inRedWash = active.showBarFlash && !inBarFlash && localT > 0.02 && localT < 0.58;

  const renderTextBlock = (color, shiftX, shiftY, opacity = 1, clipPath = null) => (
    <div
      style={{
        ...A,
        left: safeLeft,
        top: blockTop,
        width: safeW,
        height: blockH,
        display: "flex",
        flexDirection: "column",
        alignItems: "center",
        justifyContent: "center",
        transform: `translate(${shiftX.toFixed(1)}px, ${(shiftY + jitterY).toFixed(1)}px)`,
        opacity,
        clipPath: clipPath || undefined,
      }}
    >
      {C.lines.map((line, i) => (
        <div
          key={`line-${i}`}
          style={{
            fontFamily: fontStack,
            fontWeight: C.fontWeight,
            fontSize,
            lineHeight,
            letterSpacing,
            color,
            textTransform: "uppercase",
            textAlign: "center",
            whiteSpace: "nowrap",
          }}
        >
          {line}
        </div>
      ))}
    </div>
  );

  const sliceCount = 12;
  const slices = [];
  for (let i = 0; i < sliceCount; i++) {
    const r = hash(gStep * 19.7 + i * 5.3);
    const y0 = (i / sliceCount) * 100;
    const y1 = ((i + 1) / sliceCount) * 100;
    const shouldTear = r > 0.50;
    const dx = shouldTear ? (hash(gStep * 31.1 + i * 9.1) - 0.5) * safeW * 0.062 * power * edgeBoost : 0;
    const tint = r > 0.92 ? C.rgbRight : r > 0.85 ? C.rgbLeft : C.ink;
    slices.push({ i, y0, y1, dx, tint, shouldTear });
  }

  const noiseBlocks = [];
  for (let i = 0; i < 12; i++) {
    const seedI = gStep * 41.3 + i * 13.7;
    const bw = safeW * (0.04 + hash(seedI + 1) * 0.22);
    const bh = unit * (0.008 + hash(seedI + 2) * 0.032);
    const bx = safeLeft + hash(seedI + 3) * (safeW - bw);
    const by = blockTop - height * 0.08 + hash(seedI + 4) * (blockH + height * 0.16);
    const tonePick = hash(seedI + 5);
    const bg = tonePick > 0.84 ? C.accent : tonePick > 0.72 ? C.rgbRight : tonePick > 0.58 ? "#FFFFFF" : "#0B0B0D";
    const op = tonePick > 0.58 ? 0.20 + hash(seedI + 6) * 0.36 : 0.42 + hash(seedI + 6) * 0.34;
    noiseBlocks.push({ i, bx, by, bw, bh, bg, op });
  }

  const bars = ["#D4D4D4", "#D8C822", "#1EC8C8", "#1FC63A", "#C828C8", "#C82222", "#2038C8"];
  const washTop = mixHex("#7A0A0A", C.accent, 0.42);
  const washBottom = mixHex("#140507", C.flashColorA, 0.48);

  return (
    <div style={{ width, height, position: "relative", overflow: "hidden" }}>
      {inRedWash && (
        <div
          style={{
            ...A,
            inset: 0,
            background: `linear-gradient(180deg, ${washTop}B4 0%, ${washBottom}94 100%)`,
            opacity: 0.62 * (0.75 + 0.25 * hash(gStep * 2.9)),
          }}
        />
      )}
      {inBarFlash && (
        <div style={{ ...A, inset: 0, display: "flex", opacity: C.flashOpacity }}>
          {bars.map((col, idx) => (
            <div key={`bar-${idx}`} style={{ flex: 1, height: "100%", background: col }} />
          ))}
        </div>
      )}
      <div
        style={{
          ...A,
          inset: 0,
          backgroundImage:
            "repeating-linear-gradient(0deg, rgba(0,0,0,0.40) 0px, rgba(0,0,0,0.40) 2px, rgba(255,255,255,0.02) 2px, rgba(255,255,255,0.02) 5px)",
          opacity: 0.68 * power,
        }}
      />
      {noiseBlocks.map((b) => (
        <div
          key={`nb-${b.i}`}
          style={{ ...A, left: Math.round(b.bx), top: Math.round(b.by), width: Math.round(b.bw), height: Math.round(b.bh), background: b.bg, opacity: b.op * power }}
        />
      ))}
      {renderTextBlock(C.rgbLeft, -rgbShift, -1.0, 0.36)}
      {renderTextBlock(C.rgbRight, rgbShift, 1.0, 0.32)}
      {slices.map((s) =>
        renderTextBlock(
          s.tint,
          s.dx,
          0,
          s.shouldTear ? 0.96 : 1,
          `polygon(0% ${s.y0.toFixed(1)}%, 100% ${s.y0.toFixed(1)}%, 100% ${s.y1.toFixed(1)}%, 0% ${s.y1.toFixed(1)}%)`
        )
      )}
    </div>
  );
}
