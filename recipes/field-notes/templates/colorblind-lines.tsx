// size: 1920x1080 or 1080x1920
// Field notes: 2-4 comparison series draw across xLabels, gain redundant dash + shape encoding
// and direct labels, and pass a live monochrome scanner sweep (default: Old Faithful).
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }) {
const CONFIG = {
  paper: '#FBF8F5',
  irisBg: '#E5EAF7',
  ink: '#141D2E',
  monoInk: '#262A30',
  accent: '#284B9A',
  secondary: '#B85A28',
  tertiary: '#2A6F4E',
  quaternary: '#7B4F8A',
  warmGlow: '#D98A2B',
  brandName: 'Field Notes',
  figTag: 'FIG. 06  /  NEXT THREE WAITS',
  citation: '94% of short eruptions are followed by a long one',
  headline1: 'Short leads to long.',
  headline2: 'Still clear in gray.',
  chartTitle: 'Average wait (min)',
  chartMeta: 'After short (n = 96) vs long (n = 174)',
  xLabels: ['Wait 1', 'Wait 2', 'Wait 3'],
  yDomain: [48, 88],
  yTicks: [55, 70, 80],
  unitLabel: 'm',
  valueDecimals: 0,
  series: [
    { id: 'After short', values: [54.6,80.2,65.6], tone: 'secondary', dash: '18 10', shape: 'square', valDys: [42, -28, 42], endLabelDy: 0 },
    { id: 'After long', values: [80.0,65.7,73.9], tone: 'accent', dash: '5 9', shape: 'triangle', valDys: [-28, 46, -28], endLabelDy: 0 },
  ],
  emblem: {"viewBox":"0 0 40 40","strokes":[{"d":"M 19.5 32.5 C 19.5 25.5, 20.0 19.5, 21.6 13.0","w":2.35},{"d":"M 13.5 32.5 C 13.2 27.5, 13.0 23.0, 12.6 18.8","w":1.85},{"d":"M 25.5 32.5 C 26.2 28.0, 27.4 24.0, 29.0 20.5","w":1.7},{"d":"M 7.5 35.5 Q 19.5 33.0, 32.5 35.5","w":1.45}],"drop":"M 22.8 3.6 C 21.4 5.9, 20.8 7.1, 20.8 8.0 A 2.0 2.0 0 1 0 24.8 8.0 C 24.8 7.1, 24.2 5.9, 22.8 3.6 Z"},
  lineDrawStart: 0.16,
  lineDrawDur: 0.60,
  encodeAt: 0.72,
  swapHeadAt: 1.72,
  scanStart: 2.02,
  scanDur: 0.84,
  irisStart: 3.52,
  irisDur: 0.44,
  duration: 4.00,
};

const C = CONFIG;
const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const prog = (t, s, d) => clamp((t - s) / Math.max(0.0001, d));
  const easeOut3 = (u) => 1 - Math.pow(1 - clamp(u), 3);
  const easeOut4 = (u) => 1 - Math.pow(1 - clamp(u), 4);
  const easeInOut3 = (u) => {
    const x = clamp(u);
    return x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
  };
  const easeOutBack = (u) => {
    const x = clamp(u);
    const c1 = 1.45;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(x - 1, 3) + c1 * Math.pow(x - 1, 2);
  };
  const hexToRgb = (col) => {
    const s = String(col || '#141D2E').trim();
    if (s.startsWith('rgb')) {
      const m = s.match(/(\d+)\s*,\s*(\d+)\s*,\s*(\d+)/);
      if (m) return [parseInt(m[1], 10), parseInt(m[2], 10), parseInt(m[3], 10)];
    }
    const h = s.replace('#', '');
    const full = h.length === 3 ? h.split('').map((c) => c + c).join('') : h.padEnd(6, '0');
    return [parseInt(full.slice(0, 2), 16) || 0, parseInt(full.slice(2, 4), 16) || 0, parseInt(full.slice(4, 6), 16) || 0];
  };
  const mixHex = (a, b, t) => {
    const [r1, g1, b1] = hexToRgb(a);
    const [r2, g2, b2] = hexToRgb(b);
    const u = clamp(t);
    const r = Math.round(r1 + (r2 - r1) * u);
    const g = Math.round(g1 + (g2 - g1) * u);
    const bl = Math.round(b1 + (b2 - b1) * u);
    return `rgb(${r},${g},${bl})`;
  };
  const rgba = (hex, a) => {
    const [r, g, b] = hexToRgb(hex);
    return `rgba(${r},${g},${b},${clamp(a)})`;
  };
  // Proportional EB Garamond / Inter character-width estimator (in ems) so titles size boldly without clipping
  const estEmWidth = (text, italic = false) => {
    const s = String(text || '');
    let em = 0;
    for (let i = 0; i < s.length; i++) {
      const ch = s[i];
      if ('ilfjrtI1.,:;!|\' '.includes(ch)) em += 0.27;
      else if ('mwMWQG'.includes(ch)) em += 0.76;
      else if (ch >= 'A' && ch <= 'Z') em += 0.62;
      else if (ch >= '0' && ch <= '9') em += 0.50;
      else em += 0.45;
    }
    return Math.max(0.6, em * (italic ? 0.94 : 1.0));
  };
  const fitFontSize = (text, basePx, maxW, italic = false) => {
    const est = estEmWidth(text, italic) * basePx;
    return est > maxW ? Math.max(18, Math.round(basePx * (maxW / est))) : Math.round(basePx);
  };
  // Split a multi-word title onto 2 balanced lines whenever that lets it render noticeably larger
  const layoutTitleLines = (text, oneLineTargetPx, twoLineTargetPx, maxW, italic = false) => {
    const s = String(text || '').trim();
    const fs1 = fitFontSize(s, oneLineTargetPx, maxW, italic);
    const words = s.split(/\s+/).filter(Boolean);
    if (words.length < 2) return { lines: [s], fs: fs1 };
    let bestSplit = null;
    let bestMaxEm = Infinity;
    for (let i = 1; i < words.length; i++) {
      const a = words.slice(0, i).join(' ');
      const b = words.slice(i).join(' ');
      const m = Math.max(estEmWidth(a, italic), estEmWidth(b, italic));
      if (m < bestMaxEm) {
        bestMaxEm = m;
        bestSplit = [a, b];
      }
    }
    const fs2 = Math.min(
      fitFontSize(bestSplit[0], twoLineTargetPx, maxW, italic),
      fitFontSize(bestSplit[1], twoLineTargetPx, maxW, italic),
    );
    if (fs2 > fs1 * 1.12) return { lines: bestSplit, fs: fs2 };
    return { lines: [s], fs: fs1 };
  };
  const isPortrait = height > width;
  const U = Math.min(width, height);
  // Strict phone-legibility floor: every visible caption >= 1.65% of frame height (18px @ 1080p, 32px @ 1080x1920)
  const MIN_CAP = Math.ceil(height * 0.0165);
  const SERIF = `"EB Garamond", Georgia, serif`;
  const SANS = `"Inter", sans-serif`;
  const MONO = `"IBM Plex Mono", monospace`;
const renderEmblem = (size, accentHex) => {
    const emb = C.emblem;
    return (
      <svg width={size} height={size} viewBox={emb.viewBox || '0 0 40 40'} style={{ display: 'block', flexShrink: 0 }}>
        {emb.strokes.map((s, i) => (
          <path key={i} d={s.d} fill="none" stroke={accentHex}
            style={{ strokeWidth: s.w, strokeLinecap: 'round', strokeLinejoin: 'round' }} />
        ))}
        {emb.drop ? <path d={emb.drop} fill={accentHex} /> : null}
      </svg>
    );
  };

  const renderCornerChrome = (op = 1) => {
    const padX = isPortrait ? width * 0.060 : width * 0.044;
    const padY = isPortrait ? height * 0.026 : height * 0.042;
    const embSize = isPortrait ? Math.round(U * 0.048) : Math.round(Math.max(height * 0.038, U * 0.044));
    const brandFs = isPortrait
      ? fitFontSize(C.brandName, U * 0.040, width * 0.44, false)
      : Math.round(Math.max(MIN_CAP * 1.55, U * 0.042));
    const availW = width - 2 * padX;
    const figFsBase = isPortrait ? MIN_CAP : Math.max(MIN_CAP + 2, Math.round(height * 0.019));
    const brandEstW = embSize + Math.round(embSize * 0.24) + estEmWidth(C.brandName, false) * brandFs * 1.08;
    const figText = String(C.figTag || '');
    const figEstW = figText.length * 0.65 * figFsBase;
    const stackFig = isPortrait && C.figTag && (brandEstW + figEstW + 32 > availW);
    const figFs = isPortrait
      ? (stackFig
        ? Math.min(figFsBase, Math.max(22, Math.floor(availW / Math.max(1, figText.length * 0.65))))
        : figFsBase)
      : figFsBase;
    const citeFs = Math.max(MIN_CAP + 3, Math.round(height * 0.021));
    return (
      <div style={{ position: 'absolute', inset: 0, pointerEvents: 'none', opacity: op }}>
        <div style={{ position: 'absolute', left: padX, top: padY, display: 'flex', alignItems: 'center', gap: Math.round(embSize * 0.24) }}>
          {renderEmblem(embSize, C.accent)}
          <span style={{ fontFamily: SERIF, fontSize: brandFs, fontWeight: 500, color: C.accent, letterSpacing: '-0.01em', lineHeight: 1, whiteSpace: 'nowrap' }}>
            {C.brandName}
          </span>
        </div>
        {C.figTag ? (
          <div style={{
            position: 'absolute',
            ...(stackFig
              ? { left: padX, top: padY + embSize + 10 }
              : { right: padX, top: padY + Math.round((embSize - figFs) * 0.42) }),
            fontFamily: MONO, fontSize: figFs, fontWeight: 500, letterSpacing: isPortrait ? '0.04em' : '0.09em',
            color: C.accent, textTransform: 'uppercase', opacity: 0.92, whiteSpace: 'nowrap',
          }}>
            {C.figTag}
          </div>
        ) : null}
        {C.citation ? (
          <div style={{
            position: 'absolute', left: padX, ...(isPortrait ? { right: padX } : {}), bottom: padY * 0.85,
            fontFamily: SANS, fontSize: citeFs, fontWeight: 400, letterSpacing: '0.005em',
            color: mixHex(C.ink, C.paper, 0.34),
          }}>
            {C.citation}
          </div>
        ) : null}
      </div>
    );
  };

const drawU = easeOut3(prog(time, C.lineDrawStart, C.lineDrawDur));
const encodeU = easeOut3(prog(time, C.encodeAt, 0.38));
const labelU = easeOut3(prog(time, C.encodeAt + 0.12, 0.34));
const h1OutU = easeInOut3(prog(time, C.swapHeadAt, 0.24));
const h2InU = easeOut4(prog(time, C.swapHeadAt + 0.18, 0.34));
const scanU = easeInOut3(prog(time, C.scanStart, C.scanDur));
const irisU = easeInOut3(prog(time, C.irisStart, C.irisDur));

const headFs = Math.min(
  fitFontSize(C.headline1, isPortrait ? width * 0.110 : height * 0.100, width * 0.84, false),
  fitFontSize(C.headline2, isPortrait ? width * 0.110 : height * 0.100, width * 0.84, true),
);
const tickFs = Math.max(MIN_CAP + 8, Math.round(height * (isPortrait ? 0.023 : 0.031)));
const axLabelFs = Math.max(MIN_CAP + 12, Math.round(height * (isPortrait ? 0.027 : 0.037)));
const metaFs = Math.max(MIN_CAP + 5, Math.round(height * (isPortrait ? 0.020 : 0.026)));
const endLabelBaseFs = Math.max(MIN_CAP + 12, Math.round(height * (isPortrait ? 0.026 : 0.038)));
const box = isPortrait
  ? { x: width * 0.16, y: height * 0.36, w: width * 0.54, h: height * 0.39 }
  : { x: width * 0.155, y: height * 0.315, w: width * 0.605, h: height * 0.485 };
const pRBox = isPortrait ? Math.round(width - box.x - box.w - 22) : 320;
const estBoldSansEm = (text) => {
  const s = String(text || '');
  let em = 0;
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if ('iljtI1.,:;!|\' '.includes(ch)) em += 0.34;
    else if ('mwMWQG'.includes(ch)) em += 0.86;
    else if (ch >= 'A' && ch <= 'Z') em += 0.72;
    else em += 0.58;
  }
  return Math.max(0.6, em);
};
const endLabelMaxW = pRBox - 36;
const endLabelFs = Math.min(
  endLabelBaseFs,
  ...C.series.map((s) => {
    const est = estBoldSansEm(s.id) * endLabelBaseFs;
    return est > endLabelMaxW ? Math.max(20, Math.round(endLabelBaseFs * (endLabelMaxW / est))) : endLabelBaseFs;
  }),
);

const mapX = (idx) => (idx / Math.max(1, C.xLabels.length - 1)) * box.w;
const mapY = (v) => box.h - ((v - C.yDomain[0]) / (C.yDomain[1] - C.yDomain[0])) * box.h;

const scanX = -40 + (box.w + 300) * scanU;
const showScan = scanU > 0.002 && scanU < 0.998;

const startDotAbsX = box.x + mapX(0);
const startDotAbsY = box.y + mapY(C.series[0].values[0]);
const maxIrisR = Math.hypot(width, height) * 1.05;

const seriesColor = (tone) => {
  if (tone === 'accent') return C.accent;
  if (tone === 'secondary') return C.secondary;
  if (tone === 'tertiary') return C.tertiary || '#2A6F4E';
  if (tone === 'quaternary') return C.quaternary || '#7B4F8A';
  if (tone === 'warm') return C.warmGlow;
  return C.ink;
};

const renderSeriesGroup = (monochrome) => (
  <g>
    {C.series.map((s, sIdx) => {
      const col = monochrome ? C.monoInk : seriesColor(s.tone);
      const pts = s.values.map((v, idx) => [mapX(idx), mapY(v)]);
      const segLens = [];
      let total = 0;
      for (let k = 0; k < pts.length - 1; k++) {
        const l = Math.hypot(pts[k + 1][0] - pts[k][0], pts[k + 1][1] - pts[k][1]);
        segLens.push(l);
        total += l;
      }
      let rem = total * drawU;
      let dStr = `M ${pts[0][0]} ${pts[0][1]}`;
      for (let k = 0; k < segLens.length; k++) {
        if (rem <= 0) break;
        const uSeg = clamp(rem / Math.max(0.0001, segLens[k]));
        const nx = pts[k][0] + (pts[k + 1][0] - pts[k][0]) * uSeg;
        const ny = pts[k][1] + (pts[k + 1][1] - pts[k][1]) * uSeg;
        dStr += ` L ${nx} ${ny}`;
        rem -= segLens[k];
      }
      const useDash = encodeU > 0.25 ? s.dash : undefined;
      const lastPt = pts[pts.length - 1];
      const decimals = C.valueDecimals ?? 0;
      return (
        <g key={s.id}>
          <path d={dStr} fill="none" stroke={col}
            style={{
              strokeWidth: isPortrait ? 8.0 : 7.8,
              strokeLinecap: 'round',
              strokeLinejoin: 'round',
              ...(useDash ? { strokeDasharray: useDash } : {}),
            }} />

          {pts.map(([px, py], pi) => {
            const threshold = pts.length <= 1 ? 0
              : (pts.length === 3 ? (pi === 0 ? 0 : pi === 1 ? 0.44 : 0.80) : (pi / (pts.length - 1)) * 0.80);
            const mU = easeOutBack(clamp((drawU - threshold) / 0.16));
            if (mU <= 0.02) return null;
            const rawVal = decimals > 0 ? Number(s.values[pi]).toFixed(decimals) : String(Math.round(s.values[pi]));
            const valLabel = `${rawVal}${C.unitLabel ?? ''}`;
            const valDy = Array.isArray(s.valDys) && s.valDys[pi] != null
              ? s.valDys[pi]
              : (typeof s.labelDy === 'number' ? s.labelDy : (sIdx % 2 === 0 ? -28 : 42));
            const sqHalf = isPortrait ? 13 : 14.5;
            const triR = isPortrait ? 16 : 18;
            const diaR = isPortrait ? 15 : 17;
            const cirR = isPortrait ? 12.5 : 14;
            return (
              <g key={pi}>
                {encodeU > 0.28 ? (
                  s.shape === 'square'
                    ? <rect x={px - sqHalf * mU} y={py - sqHalf * mU} width={sqHalf * 2 * mU} height={sqHalf * 2 * mU} fill={col} stroke={C.paper} style={{ strokeWidth: 2.6 }} />
                    : s.shape === 'diamond'
                      ? <polygon points={`${px},${py - diaR * mU} ${px + diaR * mU},${py} ${px},${py + diaR * mU} ${px - diaR * mU},${py}`} fill={col} stroke={C.paper} style={{ strokeWidth: 2.6 }} />
                      : s.shape === 'circle'
                        ? <circle cx={px} cy={py} r={cirR * mU} fill={col} stroke={C.paper} style={{ strokeWidth: 2.6 }} />
                        : <polygon points={`${px},${py - triR * mU} ${px + triR * mU},${py + triR * 0.85 * mU} ${px - triR * mU},${py + triR * 0.85 * mU}`} fill={col} stroke={C.paper} style={{ strokeWidth: 2.6 }} />
                ) : (
                  <circle cx={px} cy={py} r={12 * mU} fill={col} stroke={C.paper} style={{ strokeWidth: 2.6 }} />
                )}
                <text x={px} y={py + valDy} fill={monochrome ? C.monoInk : col} opacity={clamp((drawU - threshold) / 0.16)}
                  style={{ fontFamily: SANS, fontSize: tickFs, fontWeight: 700, textAnchor: 'middle' }}>
                  {valLabel}
                </text>
              </g>
            );
          })}

          <text x={lastPt[0] + 28} y={lastPt[1] + Math.round(endLabelFs * 0.34) + (s.endLabelDy || 0)} fill={monochrome ? C.monoInk : col} opacity={labelU}
            style={{ fontFamily: SANS, fontSize: endLabelFs, fontWeight: 700, textAnchor: 'start' }}>
            {s.id}
          </text>
        </g>
      );
    })}
  </g>
);

return (
  <div style={{ position: 'relative', width, height, background: C.paper, overflow: 'hidden' }}>
    {renderCornerChrome(1)}

    <div style={{
      position: 'absolute', left: width * 0.06, right: width * 0.06,
      top: isPortrait ? height * 0.115 : height * 0.088,
      textAlign: 'center', height: Math.ceil(headFs * 1.48), overflow: 'hidden',
    }}>
      {h1OutU < 0.99 ? (
        <div style={{
          position: 'absolute', inset: 0,
          fontFamily: SERIF, fontSize: headFs, fontWeight: 400, color: C.ink, lineHeight: 1.15,
          transform: `translateY(${-115 * h1OutU}%)`,
        }}>
          {C.headline1}
        </div>
      ) : null}
      {time >= C.swapHeadAt ? (
        <div style={{
          position: 'absolute', inset: 0,
          fontFamily: SERIF, fontSize: headFs, fontWeight: 400, fontStyle: 'italic', color: C.accent, lineHeight: 1.15,
          transform: `translateY(${(1 - h2InU) * 115}%)`,
        }}>
          {C.headline2}
        </div>
      ) : null}
    </div>

    {(() => {
      const pL = isPortrait ? 116 : 112;
      const pR = pRBox;
      const pT = isPortrait ? 148 : 86;
      const pB = 112;
      const svgW = box.w + pL + pR;
      const svgH = box.h + pT + pB;
      const clipScanX = scanU >= 0.998 ? (box.w + pR + 40) : scanX;
      return (
    <div style={{ position: 'absolute', left: box.x - pL, top: box.y - pT, width: svgW, height: svgH }}>
      <div style={{
        position: 'absolute', left: pL,
        top: isPortrait ? pT - Math.max(118, axLabelFs + metaFs + 46) : pT - Math.max(54, axLabelFs + 22),
        width: isPortrait ? (width - box.x - 40) : box.w,
        display: 'flex', justifyContent: 'space-between', alignItems: 'baseline', gap: isPortrait ? 8 : 14, flexWrap: 'wrap',
      }}>
        <span style={{ fontFamily: SANS, fontSize: axLabelFs, fontWeight: 700, color: C.ink }}>
          {C.chartTitle}
        </span>
        <span style={{ fontFamily: SANS, fontSize: metaFs, fontWeight: 500, color: mixHex(C.ink, C.paper, 0.34) }}>
          {C.chartMeta}
        </span>
      </div>

      <svg width={svgW} height={svgH} viewBox={`${-pL} ${-pT} ${svgW} ${svgH}`} style={{ display: 'block' }}>
        <defs>
          <clipPath id="cbColorSide">
            <rect x={clipScanX} y={-80} width={box.w + pR + 80} height={box.h + 190} />
          </clipPath>
          <clipPath id="cbMonoSide">
            <rect x={-130} y={-80} width={Math.max(0, clipScanX + 130)} height={box.h + 190} />
          </clipPath>
        </defs>

        {C.yTicks.map((tk, idx) => (
          <g key={`y${tk}`}>
            <line x1={0} y1={mapY(tk)} x2={box.w} y2={mapY(tk)}
              stroke={mixHex(C.ink, C.paper, (C.yTicks.length >= 3 && idx === Math.floor(C.yTicks.length / 2)) ? 0.80 : 0.89)} style={{ strokeWidth: 1.4 }} />
            <text x={-22} y={mapY(tk) + tickFs * 0.34} fill={C.ink}
              style={{ fontFamily: SANS, fontSize: tickFs, fontWeight: 500, textAnchor: 'end' }}>{tk}</text>
          </g>
        ))}

        {C.xLabels.map((lb, idx) => (
          <text key={lb} x={mapX(idx)} y={box.h + tickFs + 34} fill={C.ink}
            style={{ fontFamily: SANS, fontSize: tickFs, fontWeight: 600, textAnchor: 'middle' }}>
            {lb}
          </text>
        ))}

        <g clipPath="url(#cbColorSide)">
          {renderSeriesGroup(false)}
        </g>

        <g clipPath="url(#cbMonoSide)">
          {renderSeriesGroup(true)}
        </g>

        {showScan ? (
          <g>
            <line x1={scanX} y1={-56} x2={scanX} y2={box.h + 64} stroke={C.accent}
              style={{ strokeWidth: 3.0 }} />
            <rect x={scanX - 24} y={-56} width={24} height={box.h + 120} fill={rgba(C.accent, 0.09)} />
          </g>
        ) : null}
      </svg>
    </div>
      );
    })()}

    {irisU > 0.002 ? (
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}
        style={{ position: 'absolute', inset: 0, pointerEvents: 'none' }}>
        <circle cx={startDotAbsX} cy={startDotAbsY} r={maxIrisR * irisU} fill={C.irisBg} />
      </svg>
    ) : null}
  </div>
);
}
