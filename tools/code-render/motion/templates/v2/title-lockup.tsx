import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, width, height, fps = 60 }) {
  const { duration, params } = __MOTION_DATA__;
  const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
  const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(x)));
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const easeInCubic = (x) => Math.pow(clamp(x), 3);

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

  const D = Math.max(0.001, duration);
  const u = clamp(time / D);
  const portrait = height > width * 1.1;
  const square = !portrait && width < height * 1.25;
  const minDim = Math.min(width, height);

  const displayFont = '"Archivo Black", "Inter", sans-serif';
  const serifFont = '"Playfair Display", "Georgia", serif';
  const monoFont = '"JetBrains Mono", "Plastic Editorial Mono", monospace';

  const padX = width * (portrait ? 0.055 : 0.032);
  const usableW = width - padX * 2;
  const l1 = params.line1.trim().toUpperCase();
  const l2 = params.line2.trim().toUpperCase();
  const acc = params.accent.trim();

  const trackEm = -0.04;
  const serifRatio = 0.91;
  const capRatio = 0.712;
  const dotDiaEm = 0.22;

  const w1Em = measureEm(l1, abW, 0.78, trackEm) * 1.02;
  const l2Em = measureEm(l2, abW, 0.78, trackEm) * 1.02;
  const accEm = acc.length > 0 ? (measureEm(acc, pfW, 0.62, -0.02) + 0.14) * serifRatio : 0;
  const gapL2AccEm = acc.length > 0 ? 0.18 : 0;
  const gapDotEm = 0.08;
  const row2TotalEm = l2Em + gapL2AccEm + accEm + gapDotEm + dotDiaEm;

  const ruleY = height * (portrait ? 0.77 : 0.804);
  const creditY = ruleY + minDim * 0.022;
  const baseCreditSize = Math.max(5.5, minDim * 0.0148);
  const creditLengths = [params.creditLeft, params.creditCenter, params.creditRight]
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
  const capGap = Math.max(minDim * 0.024, capH * 0.11);
  const titleVisH = capH * 2 + capGap;
  const row1CapTop = titleTopBound + Math.max(0, (titleBotBound - titleTopBound - titleVisH) * 0.5);
  const row2CapTop = row1CapTop + capH + capGap;
  const dotR = fontSize * dotDiaEm * 0.5;

  const dotCenterX = width - padX - dotR;
  const dotCenterY = row2CapTop + capH - dotR * 0.92;
  const l2Px = l2Em * fontSize;
  const accPx = accEm * fontSize;
  const minAccLeft = padX + l2Px + gapL2AccEm * fontSize;
  const idealAccRight = dotCenterX - dotR - gapDotEm * fontSize;
  const accRightX = Math.max(minAccLeft + accPx, idealAccRight);

  const hopEndU = 0.28;
  const exitAlpha = params.transparent ? 1 - easeInCubic((u - 0.92) / 0.08) : 1;

  const renderAnimated = (tSec) => {
    const tu = clamp(tSec / D);
    const pLine1 = easeOutExpo((tu - 0.03) / 0.15);
    const pLine2 = easeOutExpo((tu - 0.08) / 0.16);
    const pAccent = easeOutExpo((tu - 0.14) / 0.17);
    const pRule = easeOutExpo((tu - 0.27) / 0.15);
    const pCredits = easeOutCubic((tu - 0.32) / 0.14);

    const hopPoints = [
      [width * 0.5, height * 0.5],
      [width * 0.54, row1CapTop + capH * 0.15],
      [width * 0.72, row1CapTop + capH * 0.1],
      [Math.min(width - padX - dotR * 3, accRightX - accPx * 0.25), row2CapTop + capH * 0.12],
      [dotCenterX, dotCenterY],
    ];
    let dotX = dotCenterX;
    let dotY = dotCenterY;
    let dotSX = 1;
    let dotSY = 1;

    if (tu < hopEndU) {
      const segs = hopPoints.length - 1;
      const hf = (tu / hopEndU) * segs;
      const hi = Math.min(segs - 1, Math.floor(hf));
      const lp = hf - hi;
      const a = hopPoints[hi];
      const b = hopPoints[hi + 1];
      const arcH = capH * (hi === 0 ? 0.55 : hi === segs - 1 ? 0.42 : 0.34);
      dotX = a[0] + (b[0] - a[0]) * lp;
      dotY = a[1] + (b[1] - a[1]) * lp - arcH * 4 * lp * (1 - lp);
      const vy = Math.abs(1 - 2 * lp);
      dotSX = 1 - vy * 0.18;
      dotSY = 1 + vy * 0.24;
    } else if (tu < hopEndU + 0.05) {
      const sp = (tu - hopEndU) / 0.05;
      const sq = Math.sin(sp * Math.PI);
      dotSX = 1 + sq * 0.32;
      dotSY = 1 - sq * 0.26;
      dotY = dotCenterY + sq * dotR * 0.24;
    }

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
              color: params.inkColor,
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
              color: params.inkColor,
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
                color: params.accentColor,
                opacity: clamp((tu - 0.13) / 0.08),
                transform: `translateY(${(1 - pAccent) * capH * 0.55}px) scale(${0.88 + 0.12 * pAccent})`,
                whiteSpace: "nowrap",
              }}
            >
              {acc}
            </div>
          )}
        </div>

        <svg
          width={width}
          height={height}
          viewBox={`0 0 ${width} ${height}`}
          style={{ position: "absolute", inset: 0, pointerEvents: "none" }}
        >
          <g transform={`translate(${dotX.toFixed(1)} ${dotY.toFixed(1)}) scale(${dotSX.toFixed(3)} ${dotSY.toFixed(3)})`}>
            <circle cx={0} cy={0} r={dotR} fill={params.accentColor} />
          </g>
          {params.showRule && pRule > 0.005 && (
            <line
              x1={padX}
              y1={ruleY}
              x2={padX + usableW * pRule}
              y2={ruleY}
              stroke={params.inkColor}
              opacity={0.78}
              style={{ strokeWidth: Math.max(1.5, minDim * 0.002) }}
            />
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
              color: params.inkColor,
            }}
          >
            <span>{params.creditLeft}</span>
            <span>{params.creditCenter}</span>
            <span>{params.creditRight}</span>
          </div>
        )}
      </div>
    );
  };

  const samples = u < 0.28 ? 16 : u < 0.33 ? 8 : 1;

  return (
    <div
      style={{
        position: "relative",
        width,
        height,
        overflow: "hidden",
        background: params.transparent ? "transparent" : params.background,
        opacity: exitAlpha,
      }}
    >
      <MotionBlur
        time={time}
        fps={fps}
        shutter={samples > 1 ? 180 : 0}
        samples={Math.max(2, samples)}
        render={renderAnimated}
      />
    </div>
  );
}
