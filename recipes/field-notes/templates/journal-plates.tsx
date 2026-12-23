// size: 1920x1080 or 1080x1920
// Field notes: two archival summary sheets drop and level onto the cool plate surface —
// left card (histogram + lookup table) and right card (OLS forecast + binned curve; default: Old Faithful).
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }) {
const CONFIG = {
  paper: '#FBF8F5',
  plateBg: '#EDF1F7',
  ink: '#141D2E',
  accent: '#284B9A',
  secondary: '#B85A28',
  warmGlow: '#D98A2B',
  brandName: 'Field Notes',
  figTag: 'FIG. 08  /  RANGER SHEETS',
  citation: '',
  headline: 'From record to forecast.',
  leftDim: 'Pocket guide',
  rightDim: 'Trailhead chart  ·  ±10 min',
  histTitle: 'Duration (n = 272)',
  tableTitle: 'Ranger lookup',
  lookupRows: [
    { input: '2.0 min', output: '~55 min', tone: 'secondary' },
    { input: '3.5 min', output: '~71 min', tone: 'ink' },
    { input: '4.5 min', output: '~82 min', tone: 'accent' },
  ],
  scatterTitle: 'Forecast vs length',
  curveTitle: 'Mean wait curve',
  xDomain: [1.4, 5.4],
  yDomain: [40, 100],
  xTicks: [2, 5],
  yTicks: [50, 90],
  xUnit: 'm',
  splitX: 3.0,
  secondarySide: 'left',
  bandHalf: 10,
  histAxisLabels: [
    { text: '2m', pos: 0.18, tone: 'secondary' },
    { text: '4.5m', pos: 0.78, tone: 'accent' },
  ],
  curveXDomain: [1.5, 5.0],
  curveYDomain: [45, 90],
  curveYTicks: [55, 85],
  curveAxisLabels: [
    { text: 'Short', pos: 0.18, tone: 'secondary' },
    { text: 'Long', pos: 0.80, tone: 'accent' },
  ],
  histBins: [{"lo":1.5,"hi":1.75,"mid":1.625,"count":4},{"lo":1.75,"hi":2.0,"mid":1.875,"count":47},{"lo":2.0,"hi":2.25,"mid":2.125,"count":26},{"lo":2.25,"hi":2.5,"mid":2.375,"count":15},{"lo":2.5,"hi":2.75,"mid":2.625,"count":2},{"lo":2.75,"hi":3.0,"mid":2.875,"count":3},{"lo":3.0,"hi":3.25,"mid":3.125,"count":1},{"lo":3.25,"hi":3.5,"mid":3.375,"count":6},{"lo":3.5,"hi":3.75,"mid":3.625,"count":11},{"lo":3.75,"hi":4.0,"mid":3.875,"count":19},{"lo":4.0,"hi":4.25,"mid":4.125,"count":35},{"lo":4.25,"hi":4.5,"mid":4.375,"count":38},{"lo":4.5,"hi":4.75,"mid":4.625,"count":41},{"lo":4.75,"hi":5.0,"mid":4.875,"count":20},{"lo":5.0,"hi":5.25,"mid":5.125,"count":4}],
  binnedCurve: [{"x":1.84,"y":52.9,"n":51},{"x":2.19,"y":56.0,"n":41},{"x":2.77,"y":58.4,"n":5},{"x":3.33,"y":71.7,"n":7},{"x":3.77,"y":77.8,"n":30},{"x":4.24,"y":80.2,"n":73},{"x":4.7,"y":81.6,"n":65}],
  scatterPoints: [[3.6,79.0],[1.8,54.0],[3.333,74.0],[2.283,62.0],[4.533,85.0],[2.883,55.0],[4.7,88.0],[3.6,85.0],[1.95,51.0],[4.35,85.0],[1.833,54.0],[3.917,84.0],[4.2,78.0],[1.75,47.0],[4.7,83.0],[2.167,52.0],[1.75,62.0],[4.8,84.0],[1.6,52.0],[4.25,79.0],[1.8,51.0],[1.75,47.0],[3.45,78.0],[3.067,69.0],[4.533,74.0],[3.6,83.0],[1.967,55.0],[4.083,76.0],[3.85,78.0],[4.433,79.0],[4.3,73.0],[4.467,77.0],[3.367,66.0],[4.033,80.0],[3.833,74.0],[2.017,52.0],[1.867,48.0],[4.833,80.0],[1.833,59.0],[4.783,90.0],[4.35,80.0],[1.883,58.0],[4.567,84.0],[1.75,58.0],[4.533,73.0],[3.317,83.0],[3.833,64.0],[2.1,53.0],[4.633,82.0],[2.0,59.0],[4.8,75.0],[4.716,90.0],[1.833,54.0],[4.833,80.0],[1.733,54.0],[4.883,83.0],[3.717,71.0],[1.667,64.0],[4.567,77.0],[4.317,81.0],[2.233,59.0],[4.5,84.0],[1.75,48.0],[4.8,82.0],[1.817,60.0],[4.4,92.0],[4.167,78.0],[4.7,78.0],[2.067,65.0],[4.7,73.0],[4.033,82.0],[1.967,56.0],[4.5,79.0],[4.0,71.0],[1.983,62.0],[5.067,76.0],[2.017,60.0],[4.567,78.0],[3.883,76.0],[3.6,83.0],[4.133,75.0],[4.333,82.0],[4.1,70.0],[2.633,65.0],[4.067,73.0],[4.933,88.0],[3.95,76.0],[4.517,80.0],[2.167,48.0],[4.0,86.0],[2.2,60.0],[4.333,90.0],[1.867,50.0],[4.817,78.0],[1.833,63.0],[4.3,72.0],[4.667,84.0],[3.75,75.0],[1.867,51.0],[4.9,82.0],[2.483,62.0],[4.367,88.0],[2.1,49.0],[4.5,83.0],[4.05,81.0],[1.867,47.0],[4.7,84.0],[1.783,52.0],[4.85,86.0],[3.683,81.0],[4.733,75.0],[2.3,59.0],[4.9,89.0],[4.417,79.0],[1.7,59.0],[4.633,81.0],[2.317,50.0],[4.6,85.0],[1.817,59.0],[4.417,87.0],[2.617,53.0],[4.067,69.0],[4.25,77.0],[1.967,56.0],[4.6,88.0],[3.767,81.0],[1.917,45.0],[4.5,82.0],[2.267,55.0],[4.65,90.0],[1.867,45.0],[4.167,83.0],[2.8,56.0],[4.333,89.0],[1.833,46.0],[4.383,82.0],[1.883,51.0],[4.933,86.0],[2.033,53.0],[3.733,79.0],[4.233,81.0],[2.233,60.0],[4.533,82.0],[4.817,77.0],[4.333,76.0],[1.983,59.0],[4.633,80.0],[2.017,49.0],[5.1,96.0],[1.8,53.0],[5.033,77.0],[4.0,77.0],[2.4,65.0],[4.6,81.0],[3.567,71.0],[4.0,70.0],[4.5,81.0],[4.083,93.0],[1.8,53.0],[3.967,89.0],[2.2,45.0],[4.15,86.0],[2.0,58.0],[3.833,78.0],[3.5,66.0],[4.583,76.0],[2.367,63.0],[5.0,88.0],[1.933,52.0],[4.617,93.0],[1.917,49.0],[2.083,57.0],[4.583,77.0],[3.333,68.0],[4.167,81.0],[4.333,81.0],[4.5,73.0],[2.417,50.0],[4.0,85.0],[4.167,74.0],[1.883,55.0],[4.583,77.0],[4.25,83.0],[3.767,83.0],[2.033,51.0],[4.433,78.0],[4.083,84.0],[1.833,46.0],[4.417,83.0],[2.183,55.0],[4.8,81.0],[1.833,57.0],[4.8,76.0],[4.1,84.0],[3.966,77.0],[4.233,81.0],[3.5,87.0],[4.366,77.0],[2.25,51.0],[4.667,78.0],[2.1,60.0],[4.35,82.0],[4.133,91.0],[1.867,53.0],[4.6,78.0],[1.783,46.0],[4.367,77.0],[3.85,84.0],[1.933,49.0],[4.5,83.0],[2.383,71.0],[4.7,80.0],[1.867,49.0],[3.833,75.0],[3.417,64.0],[4.233,76.0],[2.4,53.0],[4.8,94.0],[2.0,55.0],[4.15,76.0],[1.867,50.0],[4.267,82.0],[1.75,54.0],[4.483,75.0],[4.0,78.0],[4.117,79.0],[4.083,78.0],[4.267,78.0],[3.917,70.0],[4.55,79.0],[4.083,70.0],[2.417,54.0],[4.183,86.0],[2.217,50.0],[4.45,90.0],[1.883,54.0],[1.85,54.0],[4.283,77.0],[3.95,79.0],[2.333,64.0],[4.15,75.0],[2.35,47.0],[4.933,86.0],[2.9,63.0],[4.583,85.0],[3.833,82.0],[2.083,57.0],[4.367,82.0],[2.133,67.0],[4.35,74.0],[2.2,54.0],[4.45,83.0],[3.567,73.0],[4.5,73.0],[4.15,88.0],[3.817,80.0],[3.917,71.0],[4.45,83.0],[2.0,56.0],[4.283,79.0],[4.767,78.0],[4.533,84.0],[1.85,58.0],[4.25,83.0],[1.983,43.0],[2.25,60.0],[4.75,75.0],[4.117,81.0],[2.15,46.0],[4.417,90.0],[1.817,46.0],[4.467,74.0]],
  overallLine: {"x1":1.6,"y1":50.64,"x2":5.1,"y2":88.2},
  emblem: {"viewBox":"0 0 40 40","strokes":[{"d":"M 19.5 32.5 C 19.5 25.5, 20.0 19.5, 21.6 13.0","w":2.35},{"d":"M 13.5 32.5 C 13.2 27.5, 13.0 23.0, 12.6 18.8","w":1.85},{"d":"M 25.5 32.5 C 26.2 28.0, 27.4 24.0, 29.0 20.5","w":1.7},{"d":"M 7.5 35.5 Q 19.5 33.0, 32.5 35.5","w":1.45}],"drop":"M 22.8 3.6 C 21.4 5.9, 20.8 7.1, 20.8 8.0 A 2.0 2.0 0 1 0 24.8 8.0 C 24.8 7.1, 24.2 5.9, 22.8 3.6 Z"},
  leftStart: 0.04,
  rightStart: 0.48,
  duration: 3.00,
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

const headU = easeOut4(prog(time, 0.04, 0.34));
const p1U = easeOut4(prog(time, C.leftStart, 0.42));
const p2U = easeOut4(prog(time, C.rightStart, 0.44));
const floatY = Math.sin(time * 1.5) * 3.0;

const leftPlate = isPortrait
  ? { x: width * 0.06, y: height * 0.215, w: width * 0.88, h: height * 0.31 }
  : { x: width * 0.056, y: height * 0.130, w: width * 0.275, h: height * 0.725 };
const rightPlate = isPortrait
  ? { x: width * 0.06, y: height * 0.605, w: width * 0.88, h: height * 0.29 }
  : { x: width * 0.372, y: height * 0.295, w: width * 0.572, h: height * 0.495 };

const headMaxW = isPortrait ? width * 0.88 : rightPlate.w + 32;
const headFs = fitFontSize(C.headline, isPortrait ? width * 0.106 : height * 0.118, headMaxW, true);
const headMaskPad = Math.ceil(headFs * 0.30);
const dimFs = Math.max(MIN_CAP + 8, Math.round(height * (isPortrait ? 0.022 : 0.036)));
// Every single label inside the white cards is strictly >= 1.6% of frame height (cap-height >= 1.7%H)!
const cardLabelFs = Math.ceil(height * (isPortrait ? 0.0215 : 0.0235)); // 26px @ 1080p, 42px @ 1920h
const cardTitleFs = Math.ceil(height * (isPortrait ? 0.0240 : 0.0265)); // 29px @ 1080p, 47px @ 1920h

const estCardSansEm = (text) => {
  const s = String(text || '');
  let em = 0;
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if ('iljtI1.,:;!|\' '.includes(ch)) em += 0.34;
    else if ('mwMWQG'.includes(ch)) em += 0.85;
    else if (ch >= 'A' && ch <= 'Z') em += 0.72;
    else em += 0.58;
  }
  return Math.max(0.6, em);
};
const fitCardFs = (text, baseFs, maxW) => {
  const est = estCardSansEm(text) * baseFs;
  return est > maxW ? Math.max(18, Math.round(baseFs * (maxW / est))) : baseFs;
};

const isSecond = (x) => C.splitX != null && (C.secondarySide === 'right' ? x >= C.splitX : x < C.splitX);
const labelToneCol = (tone) => tone === 'accent' ? C.accent : tone === 'secondary' ? C.secondary : C.ink;

const renderHistogram = (w, h) => {
  const titleFs = fitCardFs(C.histTitle, cardTitleFs, Math.max(80, w - 16));
  const px = 12;
  const py = cardTitleFs + 18;
  const pw = Math.max(40, w - 24);
  const ph = Math.max(40, h - py - cardLabelFs - 16);
  const rawMax = Math.max(1, ...C.histBins.map((b) => b.count));
  const maxCnt = Math.ceil(rawMax / 5) * 5;
  const bw = pw / Math.max(1, C.histBins.length);
  const barGap = bw > 14 ? 3 : Math.max(1.5, bw * 0.18);
  const barPad = barGap / 2;
  return (
    <svg width={w} height={h} viewBox={`0 0 ${w} ${h}`} style={{ display: 'block' }}>
      <text x={8} y={cardTitleFs} fill={C.ink} style={{ fontFamily: SANS, fontSize: titleFs, fontWeight: 700 }}>{C.histTitle}</text>
      <line x1={px} y1={py + ph} x2={px + pw} y2={py + ph} stroke={C.ink} style={{ strokeWidth: 1.5 }} />
      {C.histBins.map((b, i) => {
        const bh = (b.count / maxCnt) * ph;
        const x = px + i * bw + barPad;
        const col = isSecond(b.mid) ? C.secondary : C.accent;
        return (
          <rect key={i} x={x} y={py + ph - bh} width={Math.max(2, bw - barGap)} height={bh} rx={2}
            fill={col} opacity={0.88} />
        );
      })}
      {(C.histAxisLabels || []).map((lb, idx) => (
        <text key={idx} x={px + pw * lb.pos} y={py + ph + cardLabelFs + 6} fill={labelToneCol(lb.tone)}
          style={{ fontFamily: SANS, fontSize: cardLabelFs, fontWeight: 700, textAnchor: 'middle' }}>{lb.text}</text>
      ))}
    </svg>
  );
};

const renderLookup = (w, h) => {
  const titleFs = fitCardFs(C.tableTitle, cardTitleFs, Math.max(80, w - 16));
  const rowFs = Math.min(
    cardLabelFs,
    ...C.lookupRows.map((r) => fitCardFs(`${r.input ?? ''}   ${r.output ?? ''}`, cardLabelFs, Math.max(80, w - 52))),
  );
  const topY = cardTitleFs + 18;
  const rowH = Math.max(44, (h - topY) / C.lookupRows.length);
  return (
    <svg width={w} height={h} viewBox={`0 0 ${w} ${h}`} style={{ display: 'block' }}>
      <text x={8} y={cardTitleFs} fill={C.ink} style={{ fontFamily: SANS, fontSize: titleFs, fontWeight: 700 }}>{C.tableTitle}</text>
      {C.lookupRows.map((r, i) => {
        const y = topY + i * rowH;
        const boxH = Math.max(36, rowH - 12);
        const col = labelToneCol(r.tone);
        const leftText = r.input ?? '';
        const rightText = r.output ?? '';
        return (
          <g key={`${leftText}-${i}`}>
            <rect x={6} y={y} width={w - 12} height={boxH} rx={7}
              fill={i % 2 === 0 ? mixHex(C.accent, '#FFFFFF', 0.94) : '#FFFFFF'}
              stroke={mixHex(C.ink, '#FFFFFF', 0.86)} style={{ strokeWidth: 1.2 }} />
            <text x={20} y={y + boxH * 0.50 + rowFs * 0.34} fill={C.ink}
              style={{ fontFamily: SANS, fontSize: rowFs, fontWeight: 600 }}>
              {leftText}
            </text>
            <text x={w - 20} y={y + boxH * 0.50 + rowFs * 0.34} fill={col}
              style={{ fontFamily: SANS, fontSize: rowFs, fontWeight: 700, textAnchor: 'end' }}>
              {rightText}
            </text>
          </g>
        );
      })}
    </svg>
  );
};

const renderForecastScatter = (w, h) => {
  const titleFs = fitCardFs(C.scatterTitle, cardTitleFs, Math.max(80, w - 16));
  const px = Math.round(cardLabelFs * 2.1);
  const py = cardTitleFs + 22;
  const pw = Math.max(40, w - px - 16);
  const ph = Math.max(40, h - py - cardLabelFs - 20);
  const xSpan = Math.max(0.0001, C.xDomain[1] - C.xDomain[0]);
  const ySpan = Math.max(0.0001, C.yDomain[1] - C.yDomain[0]);
  const mx = (v) => px + ((v - C.xDomain[0]) / xSpan) * pw;
  const my = (v) => py + ph - ((v - C.yDomain[0]) / ySpan) * ph;
  const ol = C.overallLine;
  const bh = C.bandHalf ?? 0;
  const y1Hi = Math.min(C.yDomain[1], ol.y1 + bh);
  const y1Lo = Math.max(C.yDomain[0], ol.y1 - bh);
  const y2Hi = Math.min(C.yDomain[1], ol.y2 + bh);
  const y2Lo = Math.max(C.yDomain[0], ol.y2 - bh);
  const band = `${mx(ol.x1)},${my(y1Hi)} ${mx(ol.x2)},${my(y2Hi)} ${mx(ol.x2)},${my(y2Lo)} ${mx(ol.x1)},${my(y1Lo)}`;
  const scStep = C.scatterPoints.length > 160 ? 2 : 1;
  return (
    <svg width={w} height={h} viewBox={`0 0 ${w} ${h}`} style={{ display: 'block' }}>
      <text x={8} y={cardTitleFs} fill={C.ink} style={{ fontFamily: SANS, fontSize: titleFs, fontWeight: 700 }}>{C.scatterTitle}</text>
      {bh > 0 ? <polygon points={band} fill={rgba(C.accent, 0.14)} /> : null}
      {C.yTicks.map((tk) => (
        <g key={tk}>
          <line x1={px} y1={my(tk)} x2={px + pw} y2={my(tk)} stroke={mixHex(C.ink, '#FFFFFF', 0.86)} style={{ strokeWidth: 1.1 }} />
          <text x={px - 10} y={my(tk) + cardLabelFs * 0.34} fill={C.ink}
            style={{ fontFamily: SANS, fontSize: cardLabelFs, fontWeight: 500, textAnchor: 'end' }}>{tk}</text>
        </g>
      ))}
      <line x1={px} y1={py} x2={px} y2={py + ph} stroke={C.ink} style={{ strokeWidth: 1.4 }} />
      <line x1={px} y1={py + ph} x2={px + pw} y2={py + ph} stroke={C.ink} style={{ strokeWidth: 1.4 }} />
      {C.scatterPoints.filter((_, i) => i % scStep === 0).map((pt, i) => (
        <circle key={i} cx={mx(pt[0])} cy={my(pt[1])} r={isPortrait ? 4.4 : 3.8} fill={isSecond(pt[0]) ? C.secondary : C.accent} opacity={0.82} />
      ))}
      <line x1={mx(ol.x1)} y1={my(ol.y1)} x2={mx(ol.x2)} y2={my(ol.y2)} stroke={C.ink} style={{ strokeWidth: 2.8 }} />
      {C.xTicks.map((tk) => (
        <text key={tk} x={mx(tk)} y={py + ph + cardLabelFs + 8} fill={C.ink}
          style={{ fontFamily: SANS, fontSize: cardLabelFs, fontWeight: 500, textAnchor: 'middle' }}>{`${tk}${C.xUnit ?? ''}`}</text>
      ))}
    </svg>
  );
};

const renderBinnedCurve = (w, h) => {
  const titleFs = fitCardFs(C.curveTitle, cardTitleFs, Math.max(80, w - 16));
  const px = Math.round(cardLabelFs * 2.1);
  const py = cardTitleFs + 22;
  const pw = Math.max(40, w - px - 16);
  const ph = Math.max(40, h - py - cardLabelFs - 20);
  const cxDom = C.curveXDomain || C.xDomain;
  const cyDom = C.curveYDomain || C.yDomain;
  const cyTicks = C.curveYTicks || C.yTicks;
  const mx = (v) => px + ((v - cxDom[0]) / Math.max(0.0001, cxDom[1] - cxDom[0])) * pw;
  const my = (v) => py + ph - ((v - cyDom[0]) / Math.max(0.0001, cyDom[1] - cyDom[0])) * ph;
  const pts = C.binnedCurve.map((p) => [mx(p.x), my(p.y), p]);
  return (
    <svg width={w} height={h} viewBox={`0 0 ${w} ${h}`} style={{ display: 'block' }}>
      <text x={8} y={cardTitleFs} fill={C.ink} style={{ fontFamily: SANS, fontSize: titleFs, fontWeight: 700 }}>{C.curveTitle}</text>
      {cyTicks.map((tk) => (
        <g key={tk}>
          <line x1={px} y1={my(tk)} x2={px + pw} y2={my(tk)} stroke={mixHex(C.ink, '#FFFFFF', 0.86)} style={{ strokeWidth: 1.1 }} />
          <text x={px - 10} y={my(tk) + cardLabelFs * 0.34} fill={C.ink}
            style={{ fontFamily: SANS, fontSize: cardLabelFs, fontWeight: 500, textAnchor: 'end' }}>{tk}</text>
        </g>
      ))}
      <line x1={px} y1={py} x2={px} y2={py + ph} stroke={C.ink} style={{ strokeWidth: 1.4 }} />
      <line x1={px} y1={py + ph} x2={px + pw} y2={py + ph} stroke={C.ink} style={{ strokeWidth: 1.4 }} />
      <polyline points={pts.map((p) => `${p[0]},${p[1]}`).join(' ')} fill="none" stroke={C.accent} style={{ strokeWidth: 3.2 }} />
      {pts.map(([x, y, p], i) => (
        <circle key={i} cx={x} cy={y} r={isPortrait ? 7.2 : 6.4} fill={isSecond(p.x) ? C.secondary : C.accent} stroke="#FFFFFF" style={{ strokeWidth: 1.6 }} />
      ))}
      {(C.curveAxisLabels || []).map((lb, idx) => (
        <text key={idx} x={px + pw * lb.pos} y={py + ph + cardLabelFs + 8} fill={labelToneCol(lb.tone)}
          style={{ fontFamily: SANS, fontSize: cardLabelFs, fontWeight: 700, textAnchor: 'middle' }}>{lb.text}</text>
      ))}
    </svg>
  );
};

const renderCaliper = (w, label) => (
  <div style={{ marginTop: 14, width: w, display: 'flex', flexDirection: 'column', alignItems: 'center' }}>
    <svg width={w} height={18} viewBox={`0 0 ${w} 18`} style={{ display: 'block' }}>
      <line x1={1.5} y1={2} x2={1.5} y2={16} stroke={C.accent} style={{ strokeWidth: 2.0 }} />
      <line x1={w - 1.5} y1={2} x2={w - 1.5} y2={16} stroke={C.accent} style={{ strokeWidth: 2.0 }} />
      <line x1={1.5} y1={9} x2={w - 1.5} y2={9} stroke={C.accent} style={{ strokeWidth: 1.6 }} />
    </svg>
    <div style={{ fontFamily: SANS, fontSize: dimFs, fontWeight: 700, color: C.ink, marginTop: 8, textAlign: 'center' }}>
      {label}
    </div>
  </div>
);

return (
  <div style={{ position: 'relative', width, height, background: C.plateBg, overflow: 'hidden' }}>
    {renderCornerChrome(1)}

    <div style={{
      position: 'absolute',
      left: isPortrait ? width * 0.06 : rightPlate.x - 16,
      width: headMaxW,
      top: isPortrait ? height * 0.105 : height * 0.118,
      textAlign: 'center',
      overflow: 'hidden',
      paddingBottom: headMaskPad,
    }}>
      <div style={{
        fontFamily: SERIF, fontSize: headFs, fontWeight: 400, fontStyle: 'italic', color: C.accent,
        lineHeight: 1.05,
        transform: `translateY(${(1 - headU) * 118}%)`,
      }}>
        {C.headline}
      </div>
    </div>

    <div style={{
      position: 'absolute', left: leftPlate.x, top: leftPlate.y + floatY * 0.6,
      opacity: p1U,
      transform: `translateY(${(1 - p1U) * 32}px) rotate(${(1 - p1U) * -3.5}deg)`,
      transformOrigin: 'center center',
    }}>
      <div style={{
        width: leftPlate.w, height: leftPlate.h, background: '#FFFFFF',
        border: `1px solid ${rgba(C.ink, 0.12)}`,
        boxShadow: `0 12px 32px ${rgba(C.ink, 0.09)}`,
        padding: isPortrait ? 20 : 18, boxSizing: 'border-box',
        display: 'flex', flexDirection: isPortrait ? 'row' : 'column',
        justifyContent: 'space-between', gap: isPortrait ? 18 : 10,
      }}>
        {isPortrait ? (
          <>
            <div style={{ flex: 1 }}>{renderHistogram((leftPlate.w - 58) * 0.50, leftPlate.h - 40)}</div>
            <div style={{ flex: 1 }}>{renderLookup((leftPlate.w - 58) * 0.50, leftPlate.h - 40)}</div>
          </>
        ) : (
          <>
            {renderHistogram(leftPlate.w - 36, (leftPlate.h - 46) * 0.46)}
            {renderLookup(leftPlate.w - 36, (leftPlate.h - 46) * 0.52)}
          </>
        )}
      </div>
      {renderCaliper(leftPlate.w, C.leftDim)}
    </div>

    <div style={{
      position: 'absolute', left: rightPlate.x, top: rightPlate.y - floatY * 0.5,
      opacity: p2U,
      transform: `translateY(${(1 - p2U) * 32}px) rotate(${(1 - p2U) * 2.6}deg)`,
      transformOrigin: 'center center',
    }}>
      <div style={{
        width: rightPlate.w, height: rightPlate.h, background: '#FFFFFF',
        border: `1px solid ${rgba(C.ink, 0.12)}`,
        boxShadow: `0 14px 36px ${rgba(C.ink, 0.09)}`,
        padding: 20, boxSizing: 'border-box',
        display: 'flex', flexDirection: 'row', gap: 18, alignItems: 'stretch',
      }}>
        <div style={{ flex: 1 }}>
          {renderForecastScatter((rightPlate.w - 58) * 0.52, rightPlate.h - 40)}
        </div>
        <div style={{ flex: 1 }}>
          {renderBinnedCurve((rightPlate.w - 58) * 0.48, rightPlate.h - 40)}
        </div>
      </div>
      {renderCaliper(rightPlate.w, C.rightDim)}
    </div>
  </div>
);
}
