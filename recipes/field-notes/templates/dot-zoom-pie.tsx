// size: 1920x1080 or 1080x1920
// Field notes: zoomed dot opens into a proportional pie computed directly from CONFIG.items counts,
// answering how big each group is and its average (default: Old Faithful).
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }) {
const CONFIG = {
  paper: '#FBF8F5',
  ink: '#141D2E',
  accent: '#284B9A',
  secondary: '#B85A28',
  warmGlow: '#D98A2B',
  brandName: 'Field Notes',
  figTag: 'FIG. 03  /  TWO GROUPS',
  citation: 'Azzalini & Bowman (1990)  ·  n = 272',
  headlineLine1: 'Two thirds long.',
  headlineLine2: 'One third short.',
  items: [
    { count: '175', label: 'Long (≥ 3 min) → 80 min wait', tone: 'accent' },
    { count: '97', label: 'Short (< 3 min) → 55 min wait', tone: 'secondary' },
  ],
  coordLine: 'Mean wait across all 272: 70.9 min',
  highlightDot: [4.5, 83],
  xDomain: [1.4, 5.4],
  yDomain: [40, 100],
  scatterPoints: [[3.6,79.0],[1.8,54.0],[3.333,74.0],[2.283,62.0],[4.533,85.0],[2.883,55.0],[4.7,88.0],[3.6,85.0],[1.95,51.0],[4.35,85.0],[1.833,54.0],[3.917,84.0],[4.2,78.0],[1.75,47.0],[4.7,83.0],[2.167,52.0],[1.75,62.0],[4.8,84.0],[1.6,52.0],[4.25,79.0],[1.8,51.0],[1.75,47.0],[3.45,78.0],[3.067,69.0],[4.533,74.0],[3.6,83.0],[1.967,55.0],[4.083,76.0],[3.85,78.0],[4.433,79.0],[4.3,73.0],[4.467,77.0],[3.367,66.0],[4.033,80.0],[3.833,74.0],[2.017,52.0],[1.867,48.0],[4.833,80.0],[1.833,59.0],[4.783,90.0],[4.35,80.0],[1.883,58.0],[4.567,84.0],[1.75,58.0],[4.533,73.0],[3.317,83.0],[3.833,64.0],[2.1,53.0],[4.633,82.0],[2.0,59.0],[4.8,75.0],[4.716,90.0],[1.833,54.0],[4.833,80.0],[1.733,54.0],[4.883,83.0],[3.717,71.0],[1.667,64.0],[4.567,77.0],[4.317,81.0],[2.233,59.0],[4.5,84.0],[1.75,48.0],[4.8,82.0],[1.817,60.0],[4.4,92.0],[4.167,78.0],[4.7,78.0],[2.067,65.0],[4.7,73.0],[4.033,82.0],[1.967,56.0],[4.5,79.0],[4.0,71.0],[1.983,62.0],[5.067,76.0],[2.017,60.0],[4.567,78.0],[3.883,76.0],[3.6,83.0],[4.133,75.0],[4.333,82.0],[4.1,70.0],[2.633,65.0],[4.067,73.0],[4.933,88.0],[3.95,76.0],[4.517,80.0],[2.167,48.0],[4.0,86.0],[2.2,60.0],[4.333,90.0],[1.867,50.0],[4.817,78.0],[1.833,63.0],[4.3,72.0],[4.667,84.0],[3.75,75.0],[1.867,51.0],[4.9,82.0],[2.483,62.0],[4.367,88.0],[2.1,49.0],[4.5,83.0],[4.05,81.0],[1.867,47.0],[4.7,84.0],[1.783,52.0],[4.85,86.0],[3.683,81.0],[4.733,75.0],[2.3,59.0],[4.9,89.0],[4.417,79.0],[1.7,59.0],[4.633,81.0],[2.317,50.0],[4.6,85.0],[1.817,59.0],[4.417,87.0],[2.617,53.0],[4.067,69.0],[4.25,77.0],[1.967,56.0],[4.6,88.0],[3.767,81.0],[1.917,45.0],[4.5,82.0],[2.267,55.0],[4.65,90.0],[1.867,45.0],[4.167,83.0],[2.8,56.0],[4.333,89.0],[1.833,46.0],[4.383,82.0],[1.883,51.0],[4.933,86.0],[2.033,53.0],[3.733,79.0],[4.233,81.0],[2.233,60.0],[4.533,82.0],[4.817,77.0],[4.333,76.0],[1.983,59.0],[4.633,80.0],[2.017,49.0],[5.1,96.0],[1.8,53.0],[5.033,77.0],[4.0,77.0],[2.4,65.0],[4.6,81.0],[3.567,71.0],[4.0,70.0],[4.5,81.0],[4.083,93.0],[1.8,53.0],[3.967,89.0],[2.2,45.0],[4.15,86.0],[2.0,58.0],[3.833,78.0],[3.5,66.0],[4.583,76.0],[2.367,63.0],[5.0,88.0],[1.933,52.0],[4.617,93.0],[1.917,49.0],[2.083,57.0],[4.583,77.0],[3.333,68.0],[4.167,81.0],[4.333,81.0],[4.5,73.0],[2.417,50.0],[4.0,85.0],[4.167,74.0],[1.883,55.0],[4.583,77.0],[4.25,83.0],[3.767,83.0],[2.033,51.0],[4.433,78.0],[4.083,84.0],[1.833,46.0],[4.417,83.0],[2.183,55.0],[4.8,81.0],[1.833,57.0],[4.8,76.0],[4.1,84.0],[3.966,77.0],[4.233,81.0],[3.5,87.0],[4.366,77.0],[2.25,51.0],[4.667,78.0],[2.1,60.0],[4.35,82.0],[4.133,91.0],[1.867,53.0],[4.6,78.0],[1.783,46.0],[4.367,77.0],[3.85,84.0],[1.933,49.0],[4.5,83.0],[2.383,71.0],[4.7,80.0],[1.867,49.0],[3.833,75.0],[3.417,64.0],[4.233,76.0],[2.4,53.0],[4.8,94.0],[2.0,55.0],[4.15,76.0],[1.867,50.0],[4.267,82.0],[1.75,54.0],[4.483,75.0],[4.0,78.0],[4.117,79.0],[4.083,78.0],[4.267,78.0],[3.917,70.0],[4.55,79.0],[4.083,70.0],[2.417,54.0],[4.183,86.0],[2.217,50.0],[4.45,90.0],[1.883,54.0],[1.85,54.0],[4.283,77.0],[3.95,79.0],[2.333,64.0],[4.15,75.0],[2.35,47.0],[4.933,86.0],[2.9,63.0],[4.583,85.0],[3.833,82.0],[2.083,57.0],[4.367,82.0],[2.133,67.0],[4.35,74.0],[2.2,54.0],[4.45,83.0],[3.567,73.0],[4.5,73.0],[4.15,88.0],[3.817,80.0],[3.917,71.0],[4.45,83.0],[2.0,56.0],[4.283,79.0],[4.767,78.0],[4.533,84.0],[1.85,58.0],[4.25,83.0],[1.983,43.0],[2.25,60.0],[4.75,75.0],[4.117,81.0],[2.15,46.0],[4.417,90.0],[1.817,46.0],[4.467,74.0]],
  emblem: {"viewBox":"0 0 40 40","strokes":[{"d":"M 19.5 32.5 C 19.5 25.5, 20.0 19.5, 21.6 13.0","w":2.35},{"d":"M 13.5 32.5 C 13.2 27.5, 13.0 23.0, 12.6 18.8","w":1.85},{"d":"M 25.5 32.5 C 26.2 28.0, 27.4 24.0, 29.0 20.5","w":1.7},{"d":"M 7.5 35.5 Q 19.5 33.0, 32.5 35.5","w":1.45}],"drop":"M 22.8 3.6 C 21.4 5.9, 20.8 7.1, 20.8 8.0 A 2.0 2.0 0 1 0 24.8 8.0 C 24.8 7.1, 24.2 5.9, 22.8 3.6 Z"},
  fadeOutStart: 2.52,
  fadeOutDuration: 0.38,
  duration: 2.90,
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

const pieOpenU = easeOutBack(prog(time, 0.00, 0.44));
const dialU = easeOut3(prog(time, 0.14, 0.55));
const head1U = easeOut4(prog(time, 0.04, 0.34));
const head2U = easeOut4(prog(time, 0.18, 0.36));
const row1U = easeOut3(prog(time, 0.34, 0.32));
const row2U = easeOut3(prog(time, 0.52, 0.32));
const coordU = easeOut3(prog(time, 0.72, 0.32));
const outFade = 1 - easeInOut3(prog(time, C.fadeOutStart, C.fadeOutDuration));

const padX = isPortrait ? width * 0.064 : width * 0.050;
const leftW = isPortrait ? width * 0.87 : width * 0.485;
const headFs = Math.min(
  fitFontSize(C.headlineLine1, isPortrait ? width * 0.128 : height * 0.126, leftW, false),
  fitFontSize(C.headlineLine2, isPortrait ? width * 0.128 : height * 0.126, leftW, true),
);
const itemFs = Math.max(MIN_CAP + 8, Math.round(height * (isPortrait ? 0.026 : 0.039)));
const coordFs = Math.max(MIN_CAP + 6, Math.round(height * (isPortrait ? 0.023 : 0.033)));
const headMaskPad = Math.ceil(headFs * 0.32);

const pieCx = isPortrait ? width * 0.50 : width * 0.755;
const pieCy = isPortrait ? height * 0.69 : height * 0.50;
const pieR = Math.round(U * (isPortrait ? 0.160 : 0.155));
const ringR = pieR * 1.24;

const bgSpread = (isPortrait ? width * 0.75 : width * 0.465) * 3.35;
const bgSpreadH = (isPortrait ? height * 0.34 : height * 0.56) * 3.35;
const drift = 1 + 0.035 * easeOut3(prog(time, 0, 2.5));

const ticks = [];
for (let i = 0; i < 60; i++) {
  const a = (i / 60) * Math.PI * 2 + time * 0.06;
  const major = i % 5 === 0;
  const r1 = ringR + 10;
  const r2 = ringR + (major ? 24 : 17);
  ticks.push({
    x1: pieCx + Math.cos(a) * r1, y1: pieCy + Math.sin(a) * r1,
    x2: pieCx + Math.cos(a) * r2, y2: pieCy + Math.sin(a) * r2,
    major,
  });
}

const curPieR = Math.max(4, pieR * (0.16 + 0.84 * pieOpenU));
const parseCount = (v) => {
  const n = parseFloat(String(v ?? '').replace(/[^0-9.]/g, ''));
  return Number.isFinite(n) ? n : 0;
};
const count0 = parseCount(C.items[0]?.count);
const count1 = parseCount(C.items[1]?.count);
const share = clamp((count0 + count1) > 0 ? count0 / (count0 + count1) : 0.5, 0.05, 0.95);
const pct1 = Math.round(share * 100);
const pct2 = 100 - pct1;
const toneCol = (t) => t === 'secondary' ? C.secondary : t === 'warm' ? C.warmGlow : C.accent;
const wedge1Col = toneCol(C.items[0]?.tone || 'accent');
const wedge2Col = toneCol(C.items[1]?.tone || 'secondary');
const a0 = -Math.PI / 2;
const a1 = a0 + share * Math.PI * 2;
const x0 = pieCx + Math.cos(a0) * curPieR;
const y0 = pieCy + Math.sin(a0) * curPieR;
const x1 = pieCx + Math.cos(a1) * curPieR;
const y1 = pieCy + Math.sin(a1) * curPieR;
const large1 = share > 0.5 ? 1 : 0;
const large2 = share < 0.5 ? 1 : 0;
const wedge1D = `M ${pieCx} ${pieCy} L ${x0} ${y0} A ${curPieR} ${curPieR} 0 ${large1} 1 ${x1} ${y1} Z`;
const wedge2D = `M ${pieCx} ${pieCy} L ${x1} ${y1} A ${curPieR} ${curPieR} 0 ${large2} 1 ${x0} ${y0} Z`;
const mid1 = a0 + share * Math.PI;
const mid2 = a1 + (1 - share) * Math.PI;
const lbl1X = pieCx + Math.cos(mid1) * curPieR * 0.444;
const lbl1Y = pieCy + Math.sin(mid1) * curPieR * 0.345;
const lbl2X = pieCx + Math.cos(mid2) * curPieR * 0.500;
const lbl2Y = pieCy + Math.sin(mid2) * curPieR * 0.345;

// Safe exclusion zones so background gray dots NEVER touch the headline, rows, top chrome, or bottom citation!
const textSafeRight = padX + leftW + 24;
const dotBgR = isPortrait ? 11.5 : 11;

return (
  <div style={{ position: 'relative', width, height, background: C.paper, overflow: 'hidden' }}>
    <div style={{ position: 'absolute', inset: 0, opacity: outFade }}>
      {renderCornerChrome(1)}

      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}
        style={{ position: 'absolute', inset: 0, display: 'block' }}>
        {C.scatterPoints.map((pt, i) => {
          const dx = ((pt[0] - C.highlightDot[0]) / (C.xDomain[1] - C.xDomain[0])) * bgSpread * drift;
          const dy = -((pt[1] - C.highlightDot[1]) / (C.yDomain[1] - C.yDomain[0])) * bgSpreadH * drift;
          const sx = pieCx + dx;
          const sy = pieCy + dy;
          if (sx < -20 || sx > width + 20 || sy < -20 || sy > height + 20) return null;
          // Exclude top chrome bar and bottom citation zone
          if (sy < height * 0.13) return null;
          if (sy > height * 0.87 && sx < width * 0.52) return null;
          // Exclude entire text/headline/rows area
          if (!isPortrait && sx < textSafeRight) return null;
          if (isPortrait && sy < height * 0.45) return null;
          const dist = Math.hypot(dx, dy);
          if (dist < ringR + 30) return null;
          return (
            <circle key={i} cx={sx} cy={sy} r={dotBgR}
              fill={mixHex(C.accent, C.paper, 0.84)} opacity={0.86} />
          );
        })}

        <g opacity={dialU}>
          <circle cx={pieCx} cy={pieCy} r={ringR + 6} fill="none"
            stroke={mixHex(C.accent, C.paper, 0.70)} style={{ strokeWidth: 1.1, strokeDasharray: '2 4' }} />
          {ticks.map((tk, i) => (
            <line key={i} x1={tk.x1} y1={tk.y1} x2={tk.x2} y2={tk.y2}
              stroke={mixHex(C.accent, C.paper, tk.major ? 0.40 : 0.64)}
              style={{ strokeWidth: tk.major ? 1.6 : 1.0 }} />
          ))}
        </g>

        <circle cx={pieCx} cy={pieCy} r={ringR * (0.28 + 0.72 * pieOpenU)}
          fill={C.paper} stroke={C.secondary} style={{ strokeWidth: 3.0 }} />

        <path d={wedge1D} fill={wedge1Col} stroke={C.paper} style={{ strokeWidth: 4.5 }} />
        <path d={wedge2D} fill={wedge2Col} stroke={C.paper} style={{ strokeWidth: 4.5 }} />

        <text x={lbl1X} y={lbl1Y} fill={C.paper} opacity={clamp((pieOpenU - 0.5) * 2)}
          style={{ fontFamily: SANS, fontSize: Math.max(MIN_CAP + 8, Math.round(curPieR * 0.24)), fontWeight: 700, textAnchor: 'middle' }}>
          {`${pct1}%`}
        </text>
        <text x={lbl2X} y={lbl2Y} fill={C.paper} opacity={clamp((pieOpenU - 0.5) * 2)}
          style={{ fontFamily: SANS, fontSize: Math.max(MIN_CAP + 6, Math.round(curPieR * 0.22)), fontWeight: 700, textAnchor: 'middle' }}>
          {`${pct2}%`}
        </text>
      </svg>

      <div style={{
        position: 'absolute',
        left: padX,
        top: isPortrait ? height * 0.11 : '50%',
        transform: isPortrait ? 'none' : 'translateY(-50%)',
        width: leftW,
      }}>
        <div style={{ overflow: 'hidden', paddingBottom: headMaskPad, marginBottom: -Math.round(headMaskPad * 0.80) }}>
          <div style={{
            fontFamily: SERIF, fontSize: headFs, fontWeight: 400, color: C.ink, lineHeight: 1.04,
            letterSpacing: '-0.015em', transform: `translateY(${(1 - head1U) * 118}%)`,
          }}>
            {C.headlineLine1}
          </div>
        </div>
        <div style={{ overflow: 'hidden', paddingBottom: headMaskPad }}>
          <div style={{
            fontFamily: SERIF, fontSize: headFs, fontWeight: 400, fontStyle: 'italic', color: C.accent,
            lineHeight: 1.04, letterSpacing: '-0.015em', transform: `translateY(${(1 - head2U) * 118}%)`,
          }}>
            {C.headlineLine2}
          </div>
        </div>

        <div style={{ marginTop: isPortrait ? 24 : 44, display: 'flex', flexDirection: 'column', gap: isPortrait ? 18 : 26 }}>
          {(() => {
            const availItemLabelW = Math.max(160, leftW - (itemFs * 0.42 + itemFs * 1.85 + 36));
            const baseItemLabelFs = itemFs * 1.08;
            const itemLabelFs = Math.min(
              baseItemLabelFs,
              ...C.items.map((it) => {
                const est = estEmWidth(it.label, true) * 1.15 * baseItemLabelFs;
                return est > availItemLabelW ? Math.max(MIN_CAP, Math.round(baseItemLabelFs * (availItemLabelW / est))) : baseItemLabelFs;
              }),
            );
            return C.items.map((item, idx) => {
              const u = idx === 0 ? row1U : row2U;
              const col = item.tone === 'accent' ? C.accent : C.secondary;
              return (
                <div key={idx} style={{
                  display: 'flex', alignItems: 'center', gap: 16,
                  opacity: u, transform: `translateY(${12 * (1 - u)}px)`,
                }}>
                  <div style={{ width: itemFs * 0.42, height: itemFs * 0.42, borderRadius: '50%', background: col, flexShrink: 0 }} />
                  <span style={{ fontFamily: SANS, fontSize: itemFs * 0.90, fontWeight: 700, color: col, fontVariantNumeric: 'tabular-nums', minWidth: itemFs * 1.85, flexShrink: 0 }}>
                    {item.count}
                  </span>
                  <span style={{ fontFamily: SERIF, fontSize: itemLabelFs, fontStyle: 'italic', color: C.ink, whiteSpace: itemLabelFs <= MIN_CAP ? 'normal' : 'nowrap' }}>
                    {item.label}
                  </span>
                </div>
              );
            });
          })()}
        </div>

        <div style={{
          marginTop: isPortrait ? 26 : 44,
          fontFamily: SANS, fontSize: coordFs, fontWeight: 500, color: C.ink,
          opacity: coordU, transform: `translateY(${10 * (1 - coordU)}px)`,
        }}>
          {C.coordLine}
        </div>
      </div>
    </div>
  </div>
);
}
