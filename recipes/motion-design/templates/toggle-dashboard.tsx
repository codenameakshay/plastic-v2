// Motion design reel — Scene 07 (INTERFACE): cursor clicks large centered toggle with press squash,
// expanding ripple ring and radial ticks, then toggle shrinks into a 2x2 bento dashboard with
// rolling counter, bar chart and bezier ease curve.
// Works at 1920x1080 and 1080x1920. Edit CONFIG only.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, width, height, fps = 60 }) {
  const CONFIG = {
    duration: 1.55,
    background: "#efe9dd",
    darkColor: "#0e0d10",
    accentColor: "#fe4a1d",
    blueColor: "#1b35f5",
    pinkColor: "#feaec9",
    yellowColor: "#ffc928",
    toggleLabel: "MOTION BLUR",
    metricLabel: "RENDER",
    chartLabel: "OUTPUT / WEEK",
    chartDelta: "+207%",
    targetValue: 100,
    unit: "%",
    barCount: 10,
    seed: 1,
  };

  const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
  const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(x)));
  const easeInOutCubic = (x) => {
    const t = clamp(x);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const easeOutBack = (x) => {
    const t = clamp(x) - 1;
    const c = 1.65;
    return 1 + (c + 1) * t * t * t + c * t * t;
  };
  const hash = (n) => {
    let h = (n ^ (CONFIG.seed * 374761393)) >>> 0;
    h = Math.imul(h ^ (h >>> 13), 1274126177) >>> 0;
    return ((h ^ (h >>> 16)) >>> 0) / 4294967295;
  };
  const lerpHex = (aHex, bHex, t) => {
    const k = clamp(t);
    const pa = parseInt(aHex.slice(1), 16);
    const pb = parseInt(bHex.slice(1), 16);
    const r = Math.round(((pa >> 16) & 255) + (((pb >> 16) & 255) - ((pa >> 16) & 255)) * k);
    const g = Math.round(((pa >> 8) & 255) + (((pb >> 8) & 255) - ((pa >> 8) & 255)) * k);
    const b = Math.round((pa & 255) + ((pb & 255) - (pa & 255)) * k);
    return `rgb(${r},${g},${b})`;
  };

  const D = Math.max(0.1, CONFIG.duration);
  const u = clamp(time / D);
  const portrait = height > width * 1.1;
  const minDim = Math.min(width, height);
  const displayFont = '"Archivo Black", "Inter", sans-serif';
  const monoFont = '"JetBrains Mono", "Plastic Editorial Mono", monospace';

  const padX = width * (portrait ? 0.05 : 0.03);
  const padTop = height * (portrait ? 0.1 : 0.095);
  const padBot = height * (portrait ? 0.08 : 0.095);
  const gap = minDim * 0.022;
  const innerW = width - padX * 2;
  const innerH = height - padTop - padBot;
  const radius = minDim * 0.03;

  let c1, c2, c3, c4;
  if (portrait) {
    const r1 = innerH * 0.22, r2 = innerH * 0.26, r3 = innerH * 0.26, r4 = innerH - r1 - r2 - r3 - gap * 3;
    c1 = { x: padX, y: padTop, w: innerW, h: r1 };
    c2 = { x: padX, y: c1.y + c1.h + gap, w: innerW, h: r2 };
    c3 = { x: padX, y: c2.y + c2.h + gap, w: innerW, h: r3 };
    c4 = { x: padX, y: c3.y + c3.h + gap, w: innerW, h: r4 };
  } else {
    const topH = innerH * 0.475, botH = innerH - topH - gap;
    const topW1 = innerW * 0.315, topW2 = innerW - topW1 - gap;
    const botW1 = innerW * 0.638, botW2 = innerW - botW1 - gap;
    c1 = { x: padX, y: padTop, w: topW1, h: topH };
    c2 = { x: padX + topW1 + gap, y: padTop, w: topW2, h: topH };
    c3 = { x: padX, y: padTop + topH + gap, w: botW1, h: botH };
    c4 = { x: padX + botW1 + gap, y: padTop + topH + gap, w: botW2, h: botH };
  }

  // Reference-matched large hero toggle (612 x 306 at 1080p = 0.567 x 0.283 minDim, 2:1 pill)
  const bigTogW = minDim * (portrait ? 0.62 : 0.567);
  const bigTogH = bigTogW * 0.5;
  const smallTogW = Math.min(c1.w * 0.64, c1.h * 0.85);
  const smallTogH = smallTogW * 0.5;

  const padCard = minDim * 0.026;
  const labelSize = Math.max(6, minDim * 0.0155);
  const barCount = Math.max(4, Math.min(14, Math.round(CONFIG.barCount)));
  const curveX0 = c4.x + padCard * 1.1, curveY0 = c4.y + c4.h - padCard * 1.05;
  const curveW = c4.w - padCard * 2.2, curveH = c4.h - padCard * 4.35;
  const bx1 = curveX0 + curveW * 0.18, by1 = curveY0 - curveH * 0.94;
  const bx2 = curveX0 + curveW * 0.33, by2 = curveY0 - curveH * 0.97;
  const bx3 = curveX0 + curveW, by3 = curveY0 - curveH;
  const evalBezier = (t) => {
    const m = 1 - t;
    return [
      m * m * m * curveX0 + 3 * m * m * t * bx1 + 3 * m * t * t * bx2 + t * t * t * bx3,
      m * m * m * curveY0 + 3 * m * m * t * by1 + 3 * m * t * t * by2 + t * t * t * by3,
    ];
  };
  const barAreaX = c3.x + padCard, barAreaW = c3.w - padCard * 2;
  const barBaseY = c3.y + c3.h - padCard * 1.05, barMaxH = c3.h - padCard * 3.2;
  const barStep = barAreaW / barCount, barW = barStep * 0.56;
  const counterSize = Math.min(c2.h * 0.86, c2.w / (String(CONFIG.targetValue).length * 0.70 + 1.05));
  const unitSize = CONFIG.unit.length > 1
    ? Math.min(counterSize * 0.44, Math.max(8, (c2.w * 0.21 - padCard) / (CONFIG.unit.length * 0.95)))
    : counterSize * 0.44;
  const fitLabel = (availW, text) => Math.min(labelSize, Math.max(6, availW / Math.max(1, text.length * 0.68)));
  const toggleLabelSize = fitLabel(c1.w - padCard * 2 - labelSize * 3.5, CONFIG.toggleLabel);
  const metricLabelSize = fitLabel(c2.w - padCard * 2 - labelSize * 4.5, CONFIG.metricLabel);
  const chartLabelSize = fitLabel(c3.w - padCard * 2 - Math.max(2, CONFIG.chartDelta.length + 2) * labelSize * 0.68, CONFIG.chartLabel);

  const renderScene = (tSec) => {
    const tu = clamp(tSec / D);
    const pPop = easeOutBack(tu / 0.13);
    const pCursorIn = easeOutExpo((tu - 0.03) / 0.16);
    const pPress = clamp((tu - 0.235) / 0.055);
    const pressDip = pPress > 0 && pPress < 1 ? Math.sin(pPress * Math.PI) : 0;
    const pOn = easeOutBack((tu - 0.26) / 0.12);
    const pRing = clamp((tu - 0.25) / 0.22);
    const pTicks = clamp((tu - 0.28) / 0.19);
    const pCursorOut = easeInOutCubic((tu - 0.44) / 0.11);
    const pBento = easeInOutCubic((tu - 0.48) / 0.19);
    const pCards = easeOutBack((tu - 0.52) / 0.16);
    const pData = easeOutExpo((tu - 0.56) / 0.34);

    // Press squash on the toggle right as the cursor clicks (squashes down to 0.92x, rebounds cleanly)
    const pressScaleX = 1 - pressDip * 0.075;
    const pressScaleY = 1 - pressDip * 0.095;
    const togW = (bigTogW + (smallTogW - bigTogW) * pBento) * Math.max(0.01, pPop) * pressScaleX;
    const togH = (bigTogH + (smallTogH - bigTogH) * pBento) * Math.max(0.01, pPop) * pressScaleY;
    const togCX = width * 0.5 + (c1.x + c1.w * 0.5 - width * 0.5) * pBento;
    const togCY = height * 0.5 + (c1.y + c1.h * 0.55 - height * 0.5) * pBento;
    const knobR = togH * 0.43;
    const knobTravel = togW - togH;
    const knobX = togCX - knobTravel * 0.5 + knobTravel * clamp(pOn, 0, 1.05);
    const trackFill = lerpHex(CONFIG.darkColor, CONFIG.accentColor, clamp((tu - 0.25) / 0.07));

    // Expanding click ripple ring centered on the pressed left knob (matching reference 9.38..9.65s)
    const ringOriginX = width * 0.5 - (bigTogW - bigTogH) * 0.5;
    const ringOriginY = height * 0.5;
    const ringR = bigTogH * (0.12 + 0.72 * easeOutExpo(pRing));
    const ringAlpha = pRing > 0 && pRing < 1 ? clamp(1 - pRing) * 0.62 : 0;

    // 10 radial dark ticks bursting around right end of toggle
    const clickTicks = [];
    if (pTicks > 0 && pTicks < 1) {
      for (let i = 0; i < 10; i++) {
        const ang = -Math.PI * 0.58 + (Math.PI * 1.16 * i) / 9;
        const r0 = knobR * (1.22 + 0.85 * easeOutExpo(pTicks));
        const len = knobR * 0.42 * (1 - pTicks);
        const ox = togCX + knobTravel * 0.5;
        clickTicks.push({
          key: `ct-${i}`,
          x1: ox + Math.cos(ang) * r0, y1: togCY + Math.sin(ang) * r0,
          x2: ox + Math.cos(ang) * (r0 + len), y2: togCY + Math.sin(ang) * (r0 + len),
          alpha: clamp(1 - pTicks),
        });
      }
    }

    // Reference-sized vector arrow cursor (~2x larger than round 1) landing directly on the left knob
    const curTargetX = width * 0.5 - (bigTogW - bigTogH) * 0.42;
    const curTargetY = height * 0.5 + bigTogH * 0.14;
    const curX = width * 0.68 + (curTargetX - width * 0.68) * pCursorIn + width * 0.04 * pCursorOut;
    const curY = height * 0.90 + (curTargetY - height * 0.90) * pCursorIn + height * 0.55 * pCursorOut;
    const curScale = (1 - pressDip * 0.18) * (minDim / 1080) * 1.92;
    const curAlpha = clamp((tu - 0.02) / 0.05) * (1 - pCursorOut);

    const rawVal = CONFIG.targetValue * pData;
    const displayVal = Math.round(rawVal);
    const rolling = pData > 0.02 && pData < 0.96;
    const rollOffset = rolling ? ((rawVal % 1) - 0.5) * 26 : 0;

    const bars = [];
    for (let i = 0; i < barCount; i++) {
      const f = i / Math.max(1, barCount - 1);
      const targetH = i === barCount - 1 ? 0.92 : clamp(0.28 + f * 0.56 + (hash(i * 19 + 7) - 0.5) * 0.22, 0.22, 0.88);
      bars.push({ i, h: targetH * easeOutExpo((tu - (0.55 + i * 0.022)) / 0.22), isLast: i === barCount - 1 });
    }
    const curvePts = Array.from({ length: 33 }, (_, s) => {
      const pt = evalBezier((s / 32) * pData);
      return `${s === 0 ? "M" : "L"}${pt[0].toFixed(1)},${pt[1].toFixed(1)}`;
    });
    const dotPos = evalBezier(pData);
    const trendPts = bars.map((b, idx) => `${idx === 0 ? "M" : "L"}${(barAreaX + idx * barStep + barStep * 0.5).toFixed(1)},${(barBaseY - b.h * barMaxH - barMaxH * 0.08).toFixed(1)}`).join(" ");

    return (
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0 }}>
        {pCards > 0.01 && (
          <g>
            <g transform={`translate(${(c1.x + c1.w * 0.5).toFixed(1)} ${(c1.y + c1.h * 0.5).toFixed(1)}) scale(${clamp(pCards, 0.01, 1.05).toFixed(3)}) translate(${(-c1.x - c1.w * 0.5).toFixed(1)} ${(-c1.y - c1.h * 0.5).toFixed(1)})`} opacity={clamp(pCards * 1.4)}>
              <rect x={c1.x} y={c1.y} width={c1.w} height={c1.h} rx={radius} fill={CONFIG.darkColor} />
              <text x={c1.x + padCard} y={c1.y + padCard + labelSize * 0.8} fill={CONFIG.background} style={{ fontFamily: monoFont, fontSize: toggleLabelSize, fontWeight: 500, letterSpacing: "0.06em" }}>{CONFIG.toggleLabel}</text>
              <text x={c1.x + c1.w - padCard} y={c1.y + padCard + labelSize * 0.8} fill={CONFIG.accentColor} style={{ textAnchor: "end", fontFamily: monoFont, fontSize: labelSize, fontWeight: 700, letterSpacing: "0.06em" }}>ON</text>
            </g>

            <g transform={`translate(${(c2.x + c2.w * 0.5).toFixed(1)} ${(c2.y + c2.h * 0.5).toFixed(1)}) scale(${clamp(easeOutBack((tu - 0.54) / 0.16), 0.01, 1.05).toFixed(3)}) translate(${(-c2.x - c2.w * 0.5).toFixed(1)} ${(-c2.y - c2.h * 0.5).toFixed(1)})`} opacity={clamp((tu - 0.53) / 0.06)}>
              <rect x={c2.x} y={c2.y} width={c2.w} height={c2.h} rx={radius} fill={CONFIG.accentColor} />
              <text x={c2.x + padCard} y={c2.y + padCard + labelSize * 0.8} fill={CONFIG.darkColor} style={{ fontFamily: monoFont, fontSize: metricLabelSize, fontWeight: 600, letterSpacing: "0.06em" }}>{CONFIG.metricLabel}</text>
              <text x={c2.x + c2.w - padCard} y={c2.y + padCard + labelSize * 0.8} fill={CONFIG.darkColor} style={{ textAnchor: "end", fontFamily: monoFont, fontSize: labelSize, fontWeight: 600, letterSpacing: "0.06em" }}>{pData > 0.94 ? "DONE" : "LIVE"}</text>
              <clipPath id={`counter-clip-r-${Math.round(tu * 100000)}`}><rect x={c2.x + padCard * 0.5} y={c2.y + padCard * 1.4} width={c2.w - padCard} height={c2.h - padCard * 2.5} /></clipPath>
              <g style={{ clipPath: `url(#counter-clip-r-${Math.round(tu * 100000)})` }}>
                <text x={c2.x + c2.w * 0.44} y={c2.y + c2.h * 0.78 + rollOffset} fill={CONFIG.background} style={{ textAnchor: "middle", fontFamily: displayFont, fontWeight: 900, fontSize: counterSize, letterSpacing: "-0.04em", fontVariantNumeric: "tabular-nums" }}>{String(displayVal)}</text>
                {rolling && <text x={c2.x + c2.w * 0.44} y={c2.y + c2.h * 0.78 + rollOffset - counterSize * 0.95} fill={CONFIG.background} opacity={0.45} style={{ textAnchor: "middle", fontFamily: displayFont, fontWeight: 900, fontSize: counterSize, letterSpacing: "-0.04em" }}>{String(Math.min(CONFIG.targetValue, displayVal + 1))}</text>}
              </g>
              <text x={c2.x + c2.w * 0.79} y={c2.y + c2.h * 0.78} fill={CONFIG.darkColor} style={{ fontFamily: displayFont, fontWeight: 900, fontSize: unitSize }}>{CONFIG.unit}</text>
              <rect x={c2.x + padCard} y={c2.y + c2.h - padCard * 0.95} width={(c2.w - padCard * 2) * pData} height={Math.max(4, minDim * 0.0055)} rx={3} fill={CONFIG.darkColor} />
            </g>

            <g transform={`translate(${(c3.x + c3.w * 0.5).toFixed(1)} ${(c3.y + c3.h * 0.5).toFixed(1)}) scale(${clamp(easeOutBack((tu - 0.56) / 0.16), 0.01, 1.05).toFixed(3)}) translate(${(-c3.x - c3.w * 0.5).toFixed(1)} ${(-c3.y - c3.h * 0.5).toFixed(1)})`} opacity={clamp((tu - 0.55) / 0.06)}>
              <rect x={c3.x} y={c3.y} width={c3.w} height={c3.h} rx={radius} fill={CONFIG.blueColor} />
              <text x={c3.x + padCard} y={c3.y + padCard + labelSize * 0.8} fill={CONFIG.background} style={{ fontFamily: monoFont, fontSize: chartLabelSize, fontWeight: 500, letterSpacing: "0.06em" }}>{CONFIG.chartLabel}</text>
              <text x={c3.x + c3.w - padCard} y={c3.y + padCard + labelSize * 0.8} fill={CONFIG.background} style={{ textAnchor: "end", fontFamily: monoFont, fontSize: labelSize, fontWeight: 700, letterSpacing: "0.06em" }}>{CONFIG.chartDelta}</text>
              <line x1={barAreaX} y1={barBaseY} x2={barAreaX + barAreaW} y2={barBaseY} stroke={CONFIG.background} opacity={0.35} style={{ strokeWidth: 1.5 }} />
              {bars.map((b) => {
                const bh = Math.max(4, b.h * barMaxH);
                return <rect key={`bar-${b.i}`} x={barAreaX + b.i * barStep + (barStep - barW) * 0.5} y={barBaseY - bh} width={barW} height={bh} rx={Math.min(10, barW * 0.18)} fill={b.isLast ? CONFIG.yellowColor : CONFIG.background} />;
              })}
              {pData > 0.08 && <path d={trendPts} fill="none" stroke={CONFIG.pinkColor} style={{ strokeWidth: Math.max(3, minDim * 0.004), strokeLinecap: "round", strokeLinejoin: "round" }} />}
            </g>

            <g transform={`translate(${(c4.x + c4.w * 0.5).toFixed(1)} ${(c4.y + c4.h * 0.5).toFixed(1)}) scale(${clamp(easeOutBack((tu - 0.58) / 0.16), 0.01, 1.05).toFixed(3)}) translate(${(-c4.x - c4.w * 0.5).toFixed(1)} ${(-c4.y - c4.h * 0.5).toFixed(1)})`} opacity={clamp((tu - 0.57) / 0.06)}>
              <rect x={c4.x} y={c4.y} width={c4.w} height={c4.h} rx={radius} fill={CONFIG.pinkColor} />
              <text x={c4.x + padCard} y={c4.y + padCard + labelSize * 0.8} fill={CONFIG.darkColor} style={{ fontFamily: monoFont, fontSize: labelSize, fontWeight: 600, letterSpacing: "0.06em" }}>EASE</text>
              <text x={c4.x + c4.w - padCard} y={c4.y + padCard + labelSize * 0.8} fill={CONFIG.darkColor} style={{ textAnchor: "end", fontFamily: monoFont, fontSize: labelSize * 0.9, fontWeight: 500 }}>0.18, 0.94, 0.33, 0.97</text>
              {[0, 0.25, 0.5, 0.75, 1].map((gf, gi) => (
                <g key={`eg-${gi}`} stroke={CONFIG.darkColor} opacity={0.14} style={{ strokeWidth: 1 }}>
                  <line x1={curveX0} y1={curveY0 - curveH * gf} x2={curveX0 + curveW} y2={curveY0 - curveH * gf} />
                  <line x1={curveX0 + curveW * gf} y1={curveY0} x2={curveX0 + curveW * gf} y2={curveY0 - curveH} />
                </g>
              ))}
              <line x1={curveX0} y1={curveY0} x2={bx1} y2={by1} stroke={CONFIG.darkColor} opacity={0.55} style={{ strokeWidth: 1.6 }} />
              <line x1={bx3} y1={by3} x2={bx2} y2={by2} stroke={CONFIG.darkColor} opacity={0.55} style={{ strokeWidth: 1.6 }} />
              <circle cx={bx1} cy={by1} r={6} fill={CONFIG.pinkColor} stroke={CONFIG.darkColor} style={{ strokeWidth: 2.2 }} />
              <circle cx={bx2} cy={by2} r={6} fill={CONFIG.pinkColor} stroke={CONFIG.darkColor} style={{ strokeWidth: 2.2 }} />
              <path d={curvePts.join(" ")} fill="none" stroke={CONFIG.darkColor} style={{ strokeWidth: Math.max(4, minDim * 0.005), strokeLinecap: "round" }} />
              <rect x={curveX0 - 5} y={curveY0 - 5} width={10} height={10} fill={CONFIG.darkColor} />
              <rect x={bx3 - 5} y={by3 - 5} width={10} height={10} fill={CONFIG.darkColor} />
              <circle cx={dotPos[0]} cy={dotPos[1]} r={minDim * 0.013} fill={CONFIG.accentColor} opacity={0.32} />
              <circle cx={dotPos[0]} cy={dotPos[1]} r={minDim * 0.0085} fill={CONFIG.accentColor} />
            </g>
          </g>
        )}

        {clickTicks.map((tk) => (
          <line key={tk.key} x1={tk.x1} y1={tk.y1} x2={tk.x2} y2={tk.y2} stroke={CONFIG.darkColor} opacity={tk.alpha} style={{ strokeWidth: Math.max(2.6, minDim * 0.0032), strokeLinecap: "round" }} />
        ))}

        <g>
          <rect x={togCX - togW * 0.5} y={togCY - togH * 0.5} width={togW} height={togH} rx={togH * 0.5} fill={trackFill} />
          <circle cx={knobX} cy={togCY} r={knobR} fill={CONFIG.background} />
        </g>

        {ringAlpha > 0.01 && (
          <circle
            cx={ringOriginX}
            cy={ringOriginY}
            r={ringR}
            fill="none"
            stroke={CONFIG.darkColor}
            opacity={ringAlpha}
            style={{ strokeWidth: Math.max(1.5, minDim * (0.0042 - 0.0024 * pRing)) }}
          />
        )}

        {curAlpha > 0.01 && (
          <g transform={`translate(${curX.toFixed(1)} ${curY.toFixed(1)}) scale(${curScale.toFixed(3)})`} opacity={curAlpha}>
            <path d="M 0 0 L 0 42 L 11 33 L 19 49 L 27 45 L 19 29 L 33 28 Z" fill={CONFIG.darkColor} stroke={CONFIG.background} style={{ strokeWidth: 3.5, strokeLinejoin: "round" }} />
          </g>
        )}
      </svg>
    );
  };

  // Adaptive motion blur: 16 samples on pop/cursor glide, knob slide and bento fly-in; 1 sample during holds
  let samples = 1;
  let shutter = 0;
  if ((u < 0.16) || (u > 0.25 && u < 0.37) || (u > 0.45 && u < 0.68)) {
    samples = 16;
    shutter = 180;
  }

  return (
    <div style={{ position: "relative", width, height, overflow: "hidden", background: CONFIG.background }}>
      <MotionBlur time={time} fps={fps} shutter={shutter} samples={Math.max(2, samples)} render={renderScene} />
    </div>
  );
}
