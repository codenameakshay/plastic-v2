// Motion design reel — Scene 09 (FIN): "G" tumbles out while the vermilion ball hops across the
// incoming stacked heavy display title and italic serif year, landing as the final period dot
// (callback to Scene 01), followed by the hairline rule and mono credits.
// Works at 1920x1080, 1080x1920 and 1080x1080 for any word length. Edit CONFIG only.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, width, height, fps = 60 }) {
  const CONFIG = {
    duration: 3.0,
    line1: "MOTION",
    line2: "REEL",
    accent: "'26",
    introLetter: "G",
    creditLeft: "DESIGN — ANIMATION — DIRECTION",
    creditCenter: "15 SEC / 900 FRAMES / 60 FPS",
    creditRight: "AVAILABLE FOR NEW PROJECTS",
    background: "#efe9dd",
    inkColor: "#0e0d10",
    accentColor: "#fe4a1d",
    showRule: true,
  };

  const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
  const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(x)));
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const easeInCubic = (x) => Math.pow(clamp(x), 3);

  // Exact per-glyph advance widths (in em) measured from Archivo Black 400 and Playfair Display 500 italic
  const abW = {
    A: 0.778, B: 0.778, C: 0.778, D: 0.778, E: 0.722, F: 0.667, G: 0.833, H: 0.833,
    I: 0.389, J: 0.667, K: 0.833, L: 0.667, M: 0.944, N: 0.833, O: 0.833, P: 0.722,
    Q: 0.833, R: 0.778, S: 0.722, T: 0.722, U: 0.833, V: 0.778, W: 1.0, X: 0.778,
    Y: 0.778, Z: 0.722, "0": 0.667, "1": 0.667, "2": 0.667, "3": 0.667, "4": 0.667,
    "5": 0.667, "6": 0.667, "7": 0.667, "8": 0.667, "9": 0.667, "'": 0.278, " ": 0.333,
    ".": 0.333, "-": 0.333, "!": 0.333, "?": 0.611, "&": 0.889, "/": 0.278, ":": 0.333,
  };
  const pfW = {
    A: 0.637, B: 0.648, C: 0.678, D: 0.74, E: 0.615, F: 0.573, G: 0.716, H: 0.773,
    I: 0.357, J: 0.652, K: 0.697, L: 0.592, M: 0.884, N: 0.788, O: 0.745, P: 0.607,
    Q: 0.798, R: 0.68, S: 0.565, T: 0.666, U: 0.686, V: 0.642, W: 0.929, X: 0.713,
    Y: 0.691, Z: 0.654, "0": 0.584, "1": 0.352, "2": 0.514, "3": 0.496, "4": 0.522,
    "5": 0.463, "6": 0.54, "7": 0.492, "8": 0.554, "9": 0.527, "'": 0.201, " ": 0.26,
    ".": 0.25, "-": 0.32,
  };
  const measureEm = (str, table, fallback, trackEm) => {
    if (!str) return 0;
    let sum = 0;
    for (let i = 0; i < str.length; i++) {
      const ch = str[i];
      const base = table[ch] !== undefined ? table[ch] : table[ch.toUpperCase()] !== undefined ? table[ch.toUpperCase()] * 0.86 : fallback;
      sum += base;
    }
    return Math.max(0.4, sum + Math.max(0, str.length - 1) * trackEm);
  };

  const D = Math.max(0.1, CONFIG.duration);
  const u = clamp(time / D);
  const portrait = height > width * 1.1;
  const square = !portrait && width < height * 1.25;
  const minDim = Math.min(width, height);

  const displayFont = '"Archivo Black", "Inter", sans-serif';
  const serifFont = '"Playfair Display", "Georgia", serif';
  const monoFont = '"JetBrains Mono", "Plastic Editorial Mono", monospace';

  const padX = width * (portrait ? 0.055 : 0.032);
  const usableW = width - padX * 2;
  const l1 = CONFIG.line1.trim().toUpperCase();
  const l2 = CONFIG.line2.trim().toUpperCase();
  const acc = CONFIG.accent.trim();

  const trackEm = -0.04;
  const serifRatio = 0.91;
  const capRatio = 0.712; // Archivo Black cap-height / em
  const dotDiaEm = 0.22;

  const w1Em = measureEm(l1, abW, 0.78, trackEm) * 1.02;
  const l2Em = measureEm(l2, abW, 0.78, trackEm) * 1.02;
  const accEm = acc.length > 0 ? (measureEm(acc, pfW, 0.62, -0.02) + 0.14) * serifRatio : 0;
  const gapL2AccEm = acc.length > 0 ? 0.18 : 0;
  const gapDotEm = 0.08;
  const row2TotalEm = l2Em + gapL2AccEm + accEm + gapDotEm + dotDiaEm;

  // Vertical budget: keep rule at ~80.4% H and credits at ~82.6% H, well above bottom corner HUD (~95% H)
  const ruleY = height * (portrait ? 0.77 : 0.804);
  const creditY = ruleY + minDim * 0.022;
  const baseCreditSize = Math.max(5.5, minDim * 0.0148);
  const creditLengths = [CONFIG.creditLeft, CONFIG.creditCenter, CONFIG.creditRight]
    .map((s) => s.trim().length)
    .filter((n) => n > 0);
  const creditSpan = portrait
    ? Math.max(1, ...creditLengths)
    : creditLengths.reduce((a, b) => a + b, 0) + Math.max(0, creditLengths.length - 1) * 3;
  const creditSize = Math.min(baseCreditSize, Math.max(5.5, usableW / Math.max(1, creditSpan * 0.72)));
  const titleTopBound = height * (portrait ? 0.22 : 0.125);
  const titleBotBound = ruleY - height * (portrait ? 0.07 : 0.062);
  const maxCapH = Math.min(
    (titleBotBound - titleTopBound) / 2.12,
    height * (portrait ? 0.135 : square ? 0.205 : 0.275)
  );
  const maxFsByH = maxCapH / capRatio;

  const fontSize = Math.min(
    maxFsByH,
    (usableW * 0.99) / Math.max(0.5, w1Em),
    (usableW * 0.99) / Math.max(0.5, row2TotalEm)
  );
  const serifSize = fontSize * serifRatio;
  const capH = fontSize * capRatio;
  const capGap = Math.max(minDim * 0.024, capH * 0.11); // Lines nearly touch, matching reference 32px gap
  const titleVisH = capH * 2 + capGap;
  const row1CapTop = titleTopBound + Math.max(0, (titleBotBound - titleTopBound - titleVisH) * 0.5);
  const row2CapTop = row1CapTop + capH + capGap;
  const dotR = fontSize * dotDiaEm * 0.5;

  // Exact horizontal placement for Row 2: l2 flush left, accent right-aligned before dot with guaranteed gap
  const dotCenterX = width - padX - dotR;
  const dotCenterY = row2CapTop + capH - dotR * 0.92;
  const l2Px = l2Em * fontSize;
  const accPx = accEm * fontSize;
  const minAccLeft = padX + l2Px + gapL2AccEm * fontSize;
  const idealAccRight = dotCenterX - dotR - gapDotEm * fontSize;
  const accRightX = Math.max(minAccLeft + accPx, idealAccRight);

  const discR = minDim * 0.092;
  const hopEndU = 0.26;

  const renderAnimated = (tSec) => {
    const tu = clamp(tSec / D);
    const gOut = clamp(tu / 0.11);
    const pLine1 = easeOutExpo((tu - 0.03) / 0.14);
    const pLine2 = easeOutExpo((tu - 0.08) / 0.15);
    const pAccent = easeOutExpo((tu - 0.14) / 0.16);
    const pRule = easeOutExpo((tu - 0.27) / 0.14);
    const pCredits = easeOutCubic((tu - 0.32) / 0.14);

    const hopPoints = [
      [width * 0.5, height * 0.5],
      [width * 0.55, row1CapTop + capH * 0.15],
      [width * 0.74, row1CapTop + capH * 0.1],
      [Math.min(width - padX - dotR * 3, accRightX - accPx * 0.25), row2CapTop + capH * 0.12],
      [dotCenterX, dotCenterY],
    ];
    let dotX = dotCenterX, dotY = dotCenterY, dotSX = 1, dotSY = 1;
    let curR = dotR;

    if (tu < hopEndU) {
      const segs = hopPoints.length - 1;
      const hf = (tu / hopEndU) * segs;
      const hi = Math.min(segs - 1, Math.floor(hf));
      const lp = hf - hi;
      const a = hopPoints[hi], b = hopPoints[hi + 1];
      const arcH = capH * (hi === 0 ? 0.55 : hi === segs - 1 ? 0.42 : 0.34);
      dotX = a[0] + (b[0] - a[0]) * lp;
      dotY = a[1] + (b[1] - a[1]) * lp - arcH * 4 * lp * (1 - lp);
      const vy = Math.abs(1 - 2 * lp);
      dotSX = 1 - vy * 0.18;
      dotSY = 1 + vy * 0.24;
      curR = discR + (dotR - discR) * easeOutCubic(tu / 0.12);
    } else if (tu < hopEndU + 0.05) {
      const sq = Math.sin(((tu - hopEndU) / 0.05) * Math.PI);
      dotSX = 1 + sq * 0.34;
      dotSY = 1 - sq * 0.28;
      dotY = dotCenterY + sq * dotR * 0.24;
    }

    // Clip boxes aligned directly to cap metrics so lines nearly touch without clipping ascenders/descenders
    const clipPad = capH * 0.09;
    const textTopShift = -fontSize * 0.18 + clipPad;

    return (
      <div style={{ position: "absolute", inset: 0, overflow: "hidden" }}>
        <div
          style={{
            position: "absolute",
            left: padX,
            width: usableW,
            top: row1CapTop - clipPad,
            height: capH + clipPad * 2,
            overflow: "hidden",
          }}
        >
          <div
            style={{
              position: "absolute",
              left: 0,
              top: textTopShift,
              fontFamily: displayFont,
              fontWeight: 900,
              fontSize,
              lineHeight: 1,
              letterSpacing: `${trackEm}em`,
              color: CONFIG.inkColor,
              opacity: pLine1 > 0.005 ? 1 : 0,
              transform: `translateY(${(1 - pLine1) * (capH + clipPad * 3.5)}px)`,
              whiteSpace: "nowrap",
            }}
          >
            {l1}
          </div>
        </div>

        <div
          style={{
            position: "absolute",
            left: padX,
            width: usableW,
            top: row2CapTop - clipPad,
            height: capH + clipPad * 2.4,
            overflow: "hidden",
          }}
        >
          <div
            style={{
              position: "absolute",
              left: 0,
              top: textTopShift,
              fontFamily: displayFont,
              fontWeight: 900,
              fontSize,
              lineHeight: 1,
              letterSpacing: `${trackEm}em`,
              color: CONFIG.inkColor,
              opacity: pLine2 > 0.005 ? 1 : 0,
              transform: `translateY(${(1 - pLine2) * (capH + clipPad * 3.5)}px)`,
              whiteSpace: "nowrap",
            }}
          >
            {l2}
          </div>
          {acc.length > 0 && (
            <div
              style={{
                position: "absolute",
                right: Math.max(dotR * 2 + gapDotEm * fontSize, width - padX - accRightX),
                top: capH * 0.01 - serifSize * 0.21 + clipPad,
                paddingRight: serifSize * 0.07,
                fontFamily: serifFont,
                fontStyle: "italic",
                fontWeight: 500,
                fontSize: serifSize,
                lineHeight: 1,
                letterSpacing: "-0.02em",
                color: CONFIG.accentColor,
                opacity: clamp((tu - 0.13) / 0.08),
                transform: `translateY(${(1 - pAccent) * capH * 0.55}px) scale(${0.88 + 0.12 * pAccent})`,
                whiteSpace: "nowrap",
              }}
            >
              {acc}
            </div>
          )}
        </div>

        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
          {CONFIG.introLetter && gOut < 0.98 && (
            <g transform={`translate(${(width * 0.5 - discR * 1.85).toFixed(1)} ${(height * 0.5 + easeInCubic(gOut) * height * 0.62).toFixed(1)}) rotate(${(gOut * -55).toFixed(1)})`} opacity={1 - gOut}>
              <text x={0} y={discR * 0.96} fill={CONFIG.inkColor} style={{ textAnchor: "middle", fontFamily: displayFont, fontWeight: 900, fontSize: discR * 2.65 }}>
                {CONFIG.introLetter}
              </text>
            </g>
          )}
          <g transform={`translate(${dotX.toFixed(1)} ${dotY.toFixed(1)}) scale(${dotSX.toFixed(3)} ${dotSY.toFixed(3)})`}>
            <circle cx={0} cy={0} r={curR} fill={CONFIG.accentColor} />
          </g>
          {CONFIG.showRule && pRule > 0.005 && (
            <line x1={padX} y1={ruleY} x2={padX + usableW * pRule} y2={ruleY} stroke={CONFIG.inkColor} opacity={0.78} style={{ strokeWidth: Math.max(1.5, minDim * 0.002) }} />
          )}
        </svg>

        {pCredits > 0.01 && (
          <div
            style={{
              position: "absolute",
              left: padX,
              right: padX,
              top: creditY,
              display: "flex",
              flexDirection: portrait ? "column" : "row",
              justifyContent: "space-between",
              alignItems: portrait ? "flex-start" : "center",
              gap: portrait ? minDim * 0.012 : 0,
              opacity: pCredits,
              transform: `translateY(${(1 - pCredits) * 10}px)`,
              fontFamily: monoFont,
              fontSize: creditSize,
              fontWeight: 500,
              letterSpacing: "0.08em",
              whiteSpace: "nowrap",
              color: CONFIG.inkColor,
            }}
          >
            <span>{CONFIG.creditLeft}</span>
            <span>{CONFIG.creditCenter}</span>
            <span>{CONFIG.creditRight}</span>
          </div>
        )}
      </div>
    );
  };

  // Adaptive motion blur: 16 samples during fast G tumble / ball hops / title rise, 1 sample (shutter 0) when settled
  const samples = u < 0.27 ? 16 : u < 0.32 ? 8 : 1;

  return (
    <div style={{ position: "relative", width, height, overflow: "hidden", background: CONFIG.background }}>
      <MotionBlur time={time} fps={fps} shutter={samples > 1 ? 180 : 0} samples={Math.max(2, samples)} render={renderAnimated} />
    </div>
  );
}
