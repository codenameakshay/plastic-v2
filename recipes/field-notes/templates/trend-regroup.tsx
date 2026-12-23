// size: 1920x1080 or 1080x1920
// Field notes: correlation & prediction plate — overall OLS trend sweeps across with an amber
// comet dot, then reveals the ±bandHalf error band, group badges, and plain forecasts (default: Old Faithful).
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }) {
const CONFIG = {
  paper: '#FBF8F5',
  ink: '#141D2E',
  accent: '#284B9A',
  secondary: '#B85A28',
  warmGlow: '#D98A2B',
  mutedDot: '#8E9BA8',
  brandName: 'Field Notes',
  figTag: 'FIG. 05  /  PREDICTION',
  citation: '92% of 272 waits fall within ±10 min (RMSE 5.9 min)',
  phase1Line1: 'Longer blast,',
  phase1Line2: 'longer wait.',
  phase1Stat: 'All 272 eruptions  ·  r = 0.90',
  phase2Line1: 'Call the',
  phase2Line2: 'next wait.',
  phase2Sub: 'Usually within ±10 min.',
  chartTitle: 'Wait to next eruption (min)',
  chartMeta: 'r = 0.90  ·  n = 272',
  xAxisLabel: 'Eruption length (min)',
  xDomain: [1.4, 5.4],
  yDomain: [40, 100],
  xTicks: [2, 3, 4, 5],
  yTicks: [50, 70, 90],
  overallLine: {"x1":1.6,"y1":50.64,"x2":5.1,"y2":88.2},
  bandHalf: 10,
  bandLabel: '±10 min band',
  bandLabelPos: [2.72, 79],
  groups: [
    { id: 0, name: '2.0 min blast', pred: 'Expect ~55 min', stat: 'Short (< 3 min) · n = 97', shape: 'circle', tone: 'secondary',
      anchor: [2.0, 54.9], line: {"x1":1.6,"y1":51.71,"x2":2.9,"y2":59.97},
      badge: {
        viewBox: '0 0 160 160',
        washes: [],
        strokes: [
          { d: 'M 43.808 107.456 Q 80 97.472, 116.192 107.456', w: 2.2, tone: 'ink', op: 1, cap: 'butt' },
          { d: 'M 80 102.464 C 78.5 83.264, 82.5 71.744, 85 64.064', w: 4.4, tone: 'secondary', op: 1, cap: 'round' },
        ],
        dots: [
          { cx: 86, cy: 58.064, r: 3.6, tone: 'secondary', op: 1 },
          { cx: 75, cy: 74.816, r: 2.6, tone: 'mid', op: 1 },
        ],
      } },
    { id: 1, name: '4.5 min blast', pred: 'Expect ~82 min', stat: 'Long (≥ 3 min) · n = 175', shape: 'square', tone: 'accent',
      anchor: [4.5, 81.8], line: {"x1":3.1,"y1":73.51,"x2":5.1,"y2":84.39},
      badge: {
        viewBox: '0 0 160 160',
        washes: [],
        strokes: [
          { d: 'M 43.808 107.456 Q 80 97.472, 116.192 107.456', w: 2.2, tone: 'ink', op: 1, cap: 'butt' },
          { d: 'M 80 102.464 C 78.5 67.264, 82.5 46.144, 85 32.064', w: 4.4, tone: 'accent', op: 1, cap: 'round' },
        ],
        dots: [
          { cx: 86, cy: 26.064, r: 3.6, tone: 'accent', op: 1 },
          { cx: 75, cy: 51.776, r: 2.6, tone: 'mid', op: 1 },
        ],
      } },
  ],
  scatterPoints: [[3.6,79.0,1],[1.8,54.0,0],[3.333,74.0,1],[2.283,62.0,0],[4.533,85.0,1],[2.883,55.0,0],[4.7,88.0,1],[3.6,85.0,1],[1.95,51.0,0],[4.35,85.0,1],[1.833,54.0,0],[3.917,84.0,1],[4.2,78.0,1],[1.75,47.0,0],[4.7,83.0,1],[2.167,52.0,0],[1.75,62.0,0],[4.8,84.0,1],[1.6,52.0,0],[4.25,79.0,1],[1.8,51.0,0],[1.75,47.0,0],[3.45,78.0,1],[3.067,69.0,1],[4.533,74.0,1],[3.6,83.0,1],[1.967,55.0,0],[4.083,76.0,1],[3.85,78.0,1],[4.433,79.0,1],[4.3,73.0,1],[4.467,77.0,1],[3.367,66.0,1],[4.033,80.0,1],[3.833,74.0,1],[2.017,52.0,0],[1.867,48.0,0],[4.833,80.0,1],[1.833,59.0,0],[4.783,90.0,1],[4.35,80.0,1],[1.883,58.0,0],[4.567,84.0,1],[1.75,58.0,0],[4.533,73.0,1],[3.317,83.0,1],[3.833,64.0,1],[2.1,53.0,0],[4.633,82.0,1],[2.0,59.0,0],[4.8,75.0,1],[4.716,90.0,1],[1.833,54.0,0],[4.833,80.0,1],[1.733,54.0,0],[4.883,83.0,1],[3.717,71.0,1],[1.667,64.0,0],[4.567,77.0,1],[4.317,81.0,1],[2.233,59.0,0],[4.5,84.0,1],[1.75,48.0,0],[4.8,82.0,1],[1.817,60.0,0],[4.4,92.0,1],[4.167,78.0,1],[4.7,78.0,1],[2.067,65.0,0],[4.7,73.0,1],[4.033,82.0,1],[1.967,56.0,0],[4.5,79.0,1],[4.0,71.0,1],[1.983,62.0,0],[5.067,76.0,1],[2.017,60.0,0],[4.567,78.0,1],[3.883,76.0,1],[3.6,83.0,1],[4.133,75.0,1],[4.333,82.0,1],[4.1,70.0,1],[2.633,65.0,0],[4.067,73.0,1],[4.933,88.0,1],[3.95,76.0,1],[4.517,80.0,1],[2.167,48.0,0],[4.0,86.0,1],[2.2,60.0,0],[4.333,90.0,1],[1.867,50.0,0],[4.817,78.0,1],[1.833,63.0,0],[4.3,72.0,1],[4.667,84.0,1],[3.75,75.0,1],[1.867,51.0,0],[4.9,82.0,1],[2.483,62.0,0],[4.367,88.0,1],[2.1,49.0,0],[4.5,83.0,1],[4.05,81.0,1],[1.867,47.0,0],[4.7,84.0,1],[1.783,52.0,0],[4.85,86.0,1],[3.683,81.0,1],[4.733,75.0,1],[2.3,59.0,0],[4.9,89.0,1],[4.417,79.0,1],[1.7,59.0,0],[4.633,81.0,1],[2.317,50.0,0],[4.6,85.0,1],[1.817,59.0,0],[4.417,87.0,1],[2.617,53.0,0],[4.067,69.0,1],[4.25,77.0,1],[1.967,56.0,0],[4.6,88.0,1],[3.767,81.0,1],[1.917,45.0,0],[4.5,82.0,1],[2.267,55.0,0],[4.65,90.0,1],[1.867,45.0,0],[4.167,83.0,1],[2.8,56.0,0],[4.333,89.0,1],[1.833,46.0,0],[4.383,82.0,1],[1.883,51.0,0],[4.933,86.0,1],[2.033,53.0,0],[3.733,79.0,1],[4.233,81.0,1],[2.233,60.0,0],[4.533,82.0,1],[4.817,77.0,1],[4.333,76.0,1],[1.983,59.0,0],[4.633,80.0,1],[2.017,49.0,0],[5.1,96.0,1],[1.8,53.0,0],[5.033,77.0,1],[4.0,77.0,1],[2.4,65.0,0],[4.6,81.0,1],[3.567,71.0,1],[4.0,70.0,1],[4.5,81.0,1],[4.083,93.0,1],[1.8,53.0,0],[3.967,89.0,1],[2.2,45.0,0],[4.15,86.0,1],[2.0,58.0,0],[3.833,78.0,1],[3.5,66.0,1],[4.583,76.0,1],[2.367,63.0,0],[5.0,88.0,1],[1.933,52.0,0],[4.617,93.0,1],[1.917,49.0,0],[2.083,57.0,0],[4.583,77.0,1],[3.333,68.0,1],[4.167,81.0,1],[4.333,81.0,1],[4.5,73.0,1],[2.417,50.0,0],[4.0,85.0,1],[4.167,74.0,1],[1.883,55.0,0],[4.583,77.0,1],[4.25,83.0,1],[3.767,83.0,1],[2.033,51.0,0],[4.433,78.0,1],[4.083,84.0,1],[1.833,46.0,0],[4.417,83.0,1],[2.183,55.0,0],[4.8,81.0,1],[1.833,57.0,0],[4.8,76.0,1],[4.1,84.0,1],[3.966,77.0,1],[4.233,81.0,1],[3.5,87.0,1],[4.366,77.0,1],[2.25,51.0,0],[4.667,78.0,1],[2.1,60.0,0],[4.35,82.0,1],[4.133,91.0,1],[1.867,53.0,0],[4.6,78.0,1],[1.783,46.0,0],[4.367,77.0,1],[3.85,84.0,1],[1.933,49.0,0],[4.5,83.0,1],[2.383,71.0,0],[4.7,80.0,1],[1.867,49.0,0],[3.833,75.0,1],[3.417,64.0,1],[4.233,76.0,1],[2.4,53.0,0],[4.8,94.0,1],[2.0,55.0,0],[4.15,76.0,1],[1.867,50.0,0],[4.267,82.0,1],[1.75,54.0,0],[4.483,75.0,1],[4.0,78.0,1],[4.117,79.0,1],[4.083,78.0,1],[4.267,78.0,1],[3.917,70.0,1],[4.55,79.0,1],[4.083,70.0,1],[2.417,54.0,0],[4.183,86.0,1],[2.217,50.0,0],[4.45,90.0,1],[1.883,54.0,0],[1.85,54.0,0],[4.283,77.0,1],[3.95,79.0,1],[2.333,64.0,0],[4.15,75.0,1],[2.35,47.0,0],[4.933,86.0,1],[2.9,63.0,0],[4.583,85.0,1],[3.833,82.0,1],[2.083,57.0,0],[4.367,82.0,1],[2.133,67.0,0],[4.35,74.0,1],[2.2,54.0,0],[4.45,83.0,1],[3.567,73.0,1],[4.5,73.0,1],[4.15,88.0,1],[3.817,80.0,1],[3.917,71.0,1],[4.45,83.0,1],[2.0,56.0,0],[4.283,79.0,1],[4.767,78.0,1],[4.533,84.0,1],[1.85,58.0,0],[4.25,83.0,1],[1.983,43.0,0],[2.25,60.0,0],[4.75,75.0,1],[4.117,81.0,1],[2.15,46.0,0],[4.417,90.0,1],[1.817,46.0,0],[4.467,74.0,1]],
  emblem: {"viewBox":"0 0 40 40","strokes":[{"d":"M 19.5 32.5 C 19.5 25.5, 20.0 19.5, 21.6 13.0","w":2.35},{"d":"M 13.5 32.5 C 13.2 27.5, 13.0 23.0, 12.6 18.8","w":1.85},{"d":"M 25.5 32.5 C 26.2 28.0, 27.4 24.0, 29.0 20.5","w":1.7},{"d":"M 7.5 35.5 Q 19.5 33.0, 32.5 35.5","w":1.45}],"drop":"M 22.8 3.6 C 21.4 5.9, 20.8 7.1, 20.8 8.0 A 2.0 2.0 0 1 0 24.8 8.0 C 24.8 7.1, 24.2 5.9, 22.8 3.6 Z"},
  pooledDrawStart: 0.22,
  pooledDrawDur: 0.90,
  swapAt: 1.78,
  groupStarts: [2.05, 2.72],
  duration: 5.00,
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

const p1LineU = easeInOut3(prog(time, C.pooledDrawStart, C.pooledDrawDur));
const p1OutU = easeOut3(prog(time, C.swapAt, 0.30));
const p2HeadU = easeOut4(prog(time, C.swapAt + 0.14, 0.36));
const bandU = easeOut3(prog(time, C.swapAt + 0.20, 0.55));

const padX = isPortrait ? width * 0.060 : width * 0.048;
const leftW = isPortrait ? width * 0.88 : width * 0.355;
const headFs1 = Math.min(
  fitFontSize(C.phase1Line1, isPortrait ? width * 0.126 : height * 0.120, leftW, false),
  fitFontSize(C.phase1Line2, isPortrait ? width * 0.126 : height * 0.120, leftW, true),
);
const headFs2 = Math.min(
  fitFontSize(C.phase2Line1, isPortrait ? width * 0.124 : height * 0.126, leftW, true),
  fitFontSize(C.phase2Line2, isPortrait ? width * 0.124 : height * 0.126, leftW, true),
);
const head2MaskPad = Math.ceil(headFs2 * 0.30);

const tickFs = Math.max(MIN_CAP + 6, Math.round(height * (isPortrait ? 0.022 : 0.029)));
const axLabelFs = Math.max(MIN_CAP + 10, Math.round(height * (isPortrait ? 0.026 : 0.035)));
const metaFs = Math.max(MIN_CAP + 4, Math.round(height * (isPortrait ? 0.020 : 0.026)));

const box = isPortrait
  ? { x: width * 0.16, y: height * 0.535, w: width * 0.77, h: height * 0.31 }
  : { x: width * 0.440, y: height * 0.220, w: width * 0.500, h: height * 0.565 };

const mapX = (v) => ((v - C.xDomain[0]) / (C.xDomain[1] - C.xDomain[0])) * box.w;
const mapY = (v) => box.h - ((v - C.yDomain[0]) / (C.yDomain[1] - C.yDomain[0])) * box.h;

const groupColor = (tone) => {
  if (tone === 'accent') return C.accent;
  if (tone === 'secondary') return C.secondary;
  if (tone === 'tertiary') return C.tertiary || '#2A6F4E';
  if (tone === 'quaternary') return C.quaternary || '#7B4F8A';
  if (tone === 'warm') return C.warmGlow;
  return C.secondary;
};

const badgeTone = (tone, groupCol) => {
  if (tone === 'ink') return C.ink;
  if (tone === 'accent') return C.accent;
  if (tone === 'secondary') return C.secondary;
  if (tone === 'warm') return C.warmGlow;
  if (tone === 'paper') return C.paper;
  if (tone === 'mid') return mixHex(groupCol, C.paper, 0.28);
  if (tone === 'light') return mixHex(groupCol, C.paper, 0.52);
  if (tone === 'deep') return mixHex(groupCol, C.ink, 0.36);
  return groupCol;
};

const renderGroupBadge = (g, size) => {
  const col = groupColor(g.tone);
  const bW = 160;
  const cx = bW / 2;
  const cy = bW / 2;
  const r = bW * 0.39;
  const ticks = [];
  for (let i = 0; i < 36; i++) {
    const a = (i / 36) * Math.PI * 2;
    const r1 = r + bW * 0.03;
    const r2 = r + bW * (i % 3 === 0 ? 0.085 : 0.055);
    ticks.push([cx + Math.cos(a) * r1, cy + Math.sin(a) * r1, cx + Math.cos(a) * r2, cy + Math.sin(a) * r2]);
  }
  const b = g.badge;
  return (
    <svg width={size} height={size} viewBox={b && b.viewBox ? b.viewBox : '0 0 160 160'} style={{ display: 'block', flexShrink: 0 }}>
      {ticks.map(([x1, y1, x2, y2], i) => (
        <line key={i} x1={x1} y1={y1} x2={x2} y2={y2} stroke={mixHex(col, C.paper, 0.58)} style={{ strokeWidth: 1.0 }} />
      ))}
      <circle cx={cx} cy={cy} r={r} fill={mixHex(col, C.paper, 0.88)} stroke={mixHex(col, C.paper, 0.38)} style={{ strokeWidth: 1.8 }} />
      {b ? (
        <g>
          {(b.washes || []).map((w, i) => (
            <path key={`w${i}`} d={w.d} fill={badgeTone(w.tone, col)} opacity={w.op ?? 1} />
          ))}
          {(b.strokes || []).map((s, i) => (
            <path key={`s${i}`} d={s.d} fill="none" stroke={badgeTone(s.tone, col)} opacity={s.op ?? 1}
              style={{ strokeWidth: s.w || 2.0, ...(s.cap ? { strokeLinecap: s.cap } : { strokeLinecap: 'round', strokeLinejoin: 'round' }) }} />
          ))}
          {(b.dots || []).map((d, i) => (
            <circle key={`d${i}`} cx={d.cx} cy={d.cy} r={d.r} fill={badgeTone(d.tone, col)} opacity={d.op ?? 1} />
          ))}
        </g>
      ) : (
        <circle cx={cx} cy={cy} r={r * 0.32} fill={col} />
      )}
    </svg>
  );
};

const px1 = mapX(C.overallLine.x1);
const px2 = mapX(C.overallLine.x2);
const py1Hi = mapY(Math.min(C.yDomain[1], C.overallLine.y1 + C.bandHalf));
const py1Lo = mapY(Math.max(C.yDomain[0], C.overallLine.y1 - C.bandHalf));
const py2Hi = mapY(Math.min(C.yDomain[1], C.overallLine.y2 + C.bandHalf));
const py2Lo = mapY(Math.max(C.yDomain[0], C.overallLine.y2 - C.bandHalf));
const bandPoly = `${px1},${py1Hi} ${px2},${py2Hi} ${px2},${py2Lo} ${px1},${py1Lo}`;
const bandLblX = C.bandLabelPos ? C.bandLabelPos[0] : (C.overallLine.x1 + C.overallLine.x2) * 0.5;
const bandLblY = C.bandLabelPos ? C.bandLabelPos[1] : Math.min(C.yDomain[1], (C.overallLine.y1 + C.overallLine.y2) * 0.5 + C.bandHalf * 1.4);

return (
  <div style={{ position: 'relative', width, height, background: C.paper, overflow: 'hidden' }}>
    {renderCornerChrome(1)}

    {p1OutU < 0.99 ? (
      <div style={{
        position: 'absolute',
        left: padX,
        top: isPortrait ? height * 0.13 : '50%',
        width: leftW,
        opacity: 1 - p1OutU,
        transform: isPortrait
          ? `translateY(${-18 * p1OutU}px)`
          : `translateY(calc(-50% + ${-18 * p1OutU}px))`,
      }}>
        <div style={{ fontFamily: SERIF, fontSize: headFs1, fontWeight: 400, color: C.ink, lineHeight: 1.04 }}>
          {C.phase1Line1}
        </div>
        <div style={{ fontFamily: SERIF, fontSize: headFs1, fontWeight: 400, fontStyle: 'italic', color: C.accent, lineHeight: 1.04 }}>
          {C.phase1Line2}
        </div>
        <div style={{
          marginTop: isPortrait ? 20 : 34, fontFamily: SANS,
          fontSize: Math.max(MIN_CAP + 8, Math.round(height * (isPortrait ? 0.025 : 0.034))), fontWeight: 600, color: C.ink,
        }}>
          {C.phase1Stat}
        </div>
      </div>
    ) : null}

    {time >= C.swapAt ? (
      <div style={{
        position: 'absolute',
        left: padX,
        top: isPortrait ? height * 0.098 : '50%',
        transform: isPortrait ? 'none' : 'translateY(-50%)',
        width: isPortrait ? width * 0.88 : width * 0.365,
      }}>
        {isPortrait ? (
          <div style={{ overflow: 'hidden', paddingBottom: head2MaskPad }}>
            <div style={{
              fontFamily: SERIF, fontSize: fitFontSize(`${C.phase2Line1} ${C.phase2Line2}`, width * 0.116, width * 0.88, true),
              fontWeight: 400, fontStyle: 'italic', color: C.accent,
              lineHeight: 1.04, transform: `translateY(${(1 - p2HeadU) * 118}%)`,
            }}>
              {`${C.phase2Line1} ${C.phase2Line2}`}
            </div>
          </div>
        ) : (
          <>
            <div style={{ overflow: 'hidden', paddingBottom: head2MaskPad, marginBottom: -Math.round(head2MaskPad * 0.82) }}>
              <div style={{
                fontFamily: SERIF, fontSize: headFs2, fontWeight: 400, fontStyle: 'italic', color: C.accent,
                lineHeight: 1.00, transform: `translateY(${(1 - p2HeadU) * 118}%)`,
              }}>
                {C.phase2Line1}
              </div>
            </div>
            <div style={{ overflow: 'hidden', paddingBottom: head2MaskPad }}>
              <div style={{
                fontFamily: SERIF, fontSize: headFs2, fontWeight: 400, fontStyle: 'italic', color: C.accent,
                lineHeight: 1.00, transform: `translateY(${(1 - p2HeadU) * 118}%)`,
              }}>
                {C.phase2Line2}
              </div>
            </div>
          </>
        )}

        <div style={{
          marginTop: isPortrait ? 6 : 10, fontFamily: SANS,
          fontSize: Math.max(MIN_CAP + 6, Math.round(height * (isPortrait ? 0.022 : 0.028))),
          fontWeight: 500, color: mixHex(C.ink, C.paper, 0.22), opacity: p2HeadU,
        }}>
          {C.phase2Sub}
        </div>

        <div style={{
          marginTop: isPortrait ? 20 : 32,
          display: 'flex',
          flexDirection: isPortrait ? 'row' : 'column',
          flexWrap: 'wrap',
          gap: isPortrait ? 18 : 28,
        }}>
          {C.groups.map((g, idx) => {
            const gStart = C.groupStarts[idx] ?? (C.swapAt + 0.27 + idx * 0.67);
            const gU = easeOut3(prog(time, gStart, 0.38));
            const col = groupColor(g.tone);
            const bSize = Math.round(U * (isPortrait ? 0.112 : 0.148));
            const titleFs = Math.max(MIN_CAP + 6, Math.round(height * (isPortrait ? 0.022 : 0.032)));
            const predFs = Math.max(MIN_CAP + 8, Math.round(height * (isPortrait ? 0.025 : 0.037)));
            const statFs = Math.max(MIN_CAP + 3, Math.round(height * (isPortrait ? 0.017 : 0.022)));
            return (
              <div key={g.id} style={{
                display: 'flex', alignItems: 'center', gap: isPortrait ? 12 : 18,
                opacity: gU, transform: `translateY(${14 * (1 - gU)}px)`,
              }}>
                {renderGroupBadge(g, bSize)}
                <div>
                  <div style={{ fontFamily: SANS, fontSize: titleFs, fontWeight: 600, color: C.ink, lineHeight: 1.15 }}>
                    {g.name}
                  </div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginTop: 4 }}>
                    <svg width={18} height={18} viewBox="0 0 18 18" style={{ display: 'block', flexShrink: 0 }}>
                      {g.shape === 'circle' ? <circle cx={9} cy={9} r={7} fill={col} /> : null}
                      {g.shape === 'square' ? <rect x={2} y={2} width={14} height={14} fill={col} /> : null}
                      {g.shape === 'triangle' ? <polygon points="9,1.5 16.5,15.5 1.5,15.5" fill={col} /> : null}
                      {g.shape === 'diamond' ? <polygon points="9,1.5 16.5,9 9,16.5 1.5,9" fill={col} /> : null}
                    </svg>
                    <span style={{ fontFamily: SANS, fontSize: predFs, fontWeight: 700, color: col, fontVariantNumeric: 'tabular-nums', whiteSpace: 'nowrap' }}>
                      {g.pred}
                    </span>
                  </div>
                  <div style={{ marginTop: 4, fontFamily: SANS, fontSize: statFs, fontWeight: 400, color: mixHex(C.ink, C.paper, 0.36), whiteSpace: 'nowrap' }}>
                    {g.stat}
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      </div>
    ) : null}

    {(() => {
      const pL = isPortrait ? 104 : 96;
      const pR = 44;
      const pT = 72;
      const pB = isPortrait ? 124 : 118;
      const svgW = box.w + pL + pR;
      const svgH = box.h + pT + pB;
      return (
    <div style={{ position: 'absolute', left: box.x - pL, top: box.y - pT, width: svgW, height: svgH }}>
      <div style={{
        position: 'absolute', left: pL, top: pT - Math.max(48, axLabelFs + 18), width: box.w,
        display: 'flex', justifyContent: 'space-between', alignItems: 'baseline', gap: 12,
      }}>
        <span style={{ fontFamily: SANS, fontSize: axLabelFs, fontWeight: 700, color: C.ink }}>
          {C.chartTitle}
        </span>
        <span style={{ fontFamily: SANS, fontSize: metaFs, fontWeight: 500, color: mixHex(C.ink, C.paper, 0.34), whiteSpace: 'nowrap' }}>
          {C.chartMeta}
        </span>
      </div>

      <svg width={svgW} height={svgH} viewBox={`${-pL} ${-pT} ${svgW} ${svgH}`} style={{ display: 'block' }}>
        {bandU > 0.01 ? (
          <g opacity={bandU}>
            <polygon points={bandPoly} fill={rgba(C.accent, 0.11)} />
            <line x1={px1} y1={py1Hi} x2={px2} y2={py2Hi} stroke={rgba(C.accent, 0.38)} style={{ strokeWidth: 1.5, strokeDasharray: '7 6' }} />
            <line x1={px1} y1={py1Lo} x2={px2} y2={py2Lo} stroke={rgba(C.accent, 0.38)} style={{ strokeWidth: 1.5, strokeDasharray: '7 6' }} />
            <text x={mapX(bandLblX)} y={mapY(bandLblY)} fill={C.accent}
              style={{ fontFamily: SANS, fontSize: metaFs, fontWeight: 700, textAnchor: 'middle' }}>
              {C.bandLabel || `±${C.bandHalf}`}
            </text>
          </g>
        ) : null}

        {C.yTicks.map((tk) => (
          <line key={`g${tk}`} x1={0} y1={mapY(tk)} x2={box.w} y2={mapY(tk)}
            stroke={mixHex(C.ink, C.paper, 0.89)} style={{ strokeWidth: 1.2 }} />
        ))}
        <line x1={0} y1={box.h} x2={box.w} y2={box.h} stroke={C.ink} style={{ strokeWidth: 2.0 }} />
        <line x1={0} y1={0} x2={0} y2={box.h} stroke={C.ink} style={{ strokeWidth: 2.0 }} />
        {C.xTicks.map((tk) => (
          <g key={`xt${tk}`}>
            <line x1={mapX(tk)} y1={box.h} x2={mapX(tk)} y2={box.h + 9} stroke={C.ink} style={{ strokeWidth: 1.6 }} />
            <text x={mapX(tk)} y={box.h + tickFs + 14} fill={C.ink}
              style={{ fontFamily: SANS, fontSize: tickFs, fontWeight: 500, textAnchor: 'middle' }}>{tk}</text>
          </g>
        ))}
        {C.yTicks.map((tk) => (
          <g key={`yt${tk}`}>
            <line x1={-9} y1={mapY(tk)} x2={0} y2={mapY(tk)} stroke={C.ink} style={{ strokeWidth: 1.6 }} />
            <text x={-16} y={mapY(tk) + tickFs * 0.34} fill={C.ink}
              style={{ fontFamily: SANS, fontSize: tickFs, fontWeight: 500, textAnchor: 'end' }}>{tk}</text>
          </g>
        ))}
        <text x={box.w / 2} y={box.h + tickFs + axLabelFs + 30} fill={C.ink}
          style={{ fontFamily: SANS, fontSize: axLabelFs, fontWeight: 600, textAnchor: 'middle' }}>
          {C.xAxisLabel}
        </text>

        {C.scatterPoints.map((pt, i) => {
          const px = mapX(pt[0]);
          const py = mapY(pt[1]);
          const gid = pt[2] ?? 0;
          const g = C.groups[gid] || C.groups[0];
          const gStart = C.groupStarts[gid] ?? (C.swapAt + 0.27 + gid * 0.67);
          const gU = easeOut3(prog(time, gStart, 0.34));
          const col = mixHex(C.mutedDot, groupColor(g.tone), gU);
          const pop = 1 + 0.28 * Math.sin(gU * Math.PI);
          if (gU > 0.35 && g.shape === 'square') {
            const s = (isPortrait ? 12.2 : 11.4) * pop;
            return <rect key={i} x={px - s / 2} y={py - s / 2} width={s} height={s} fill={col} stroke={C.paper} style={{ strokeWidth: 1.0 }} />;
          }
          if (gU > 0.35 && g.shape === 'triangle') {
            const r = (isPortrait ? 8.2 : 7.6) * pop;
            return <polygon key={i} points={`${px},${py - r} ${px + r},${py + r * 0.85} ${px - r},${py + r * 0.85}`} fill={col} stroke={C.paper} style={{ strokeWidth: 1.0 }} />;
          }
          if (gU > 0.35 && g.shape === 'diamond') {
            const r = (isPortrait ? 8.0 : 7.4) * pop;
            return <polygon key={i} points={`${px},${py - r} ${px + r},${py} ${px},${py + r} ${px - r},${py}`} fill={col} stroke={C.paper} style={{ strokeWidth: 1.0 }} />;
          }
          return <circle key={i} cx={px} cy={py} r={(isPortrait ? 6.8 : 6.3) * pop} fill={col} stroke={C.paper} opacity={0.94} style={{ strokeWidth: 1.0 }} />;
        })}

        {(() => {
          if (p1LineU <= 0.005) return null;
          const x1 = mapX(C.overallLine.x1);
          const y1 = mapY(C.overallLine.y1);
          const x2 = mapX(C.overallLine.x2);
          const y2 = mapY(C.overallLine.y2);
          const cx = x1 + (x2 - x1) * p1LineU;
          const cy = y1 + (y2 - y1) * p1LineU;
          const cometOp = p1LineU < 0.96 ? 1 : (1 - (p1LineU - 0.96) / 0.04);
          return (
            <g opacity={1 - 0.20 * bandU}>
              <line x1={x1} y1={y1} x2={cx} y2={cy} stroke={C.paper}
                style={{ strokeWidth: 8.4, strokeLinecap: 'round' }} opacity={0.80} />
              <line x1={x1} y1={y1} x2={cx} y2={cy} stroke={C.accent}
                style={{ strokeWidth: 4.8, strokeLinecap: 'round' }} />
              <circle cx={cx} cy={cy} r={12.5} fill={C.warmGlow} opacity={0.32 * cometOp} />
              <circle cx={cx} cy={cy} r={6.2} fill={C.warmGlow} opacity={cometOp} />
            </g>
          );
        })()}

        {C.groups.map((g, idx) => {
          const pinU = easeOutBack(prog(time, C.groupStarts[idx] + 0.16, 0.42));
          if (pinU <= 0.02) return null;
          const col = groupColor(g.tone);
          const ax = mapX(g.anchor[0]);
          const ay = mapY(g.anchor[1]);
          return (
            <g key={`pin${g.id}`} opacity={clamp(pinU)}>
              <line x1={ax} y1={box.h} x2={ax} y2={ay} stroke={col} style={{ strokeWidth: 2.0, strokeDasharray: '5 5' }} opacity={0.76} />
              <line x1={0} y1={ay} x2={ax} y2={ay} stroke={col} style={{ strokeWidth: 2.0, strokeDasharray: '5 5' }} opacity={0.76} />
              <circle cx={ax} cy={ay} r={12.5 * pinU} fill={C.paper} stroke={col} style={{ strokeWidth: 3.8 }} />
              <circle cx={ax} cy={ay} r={5.2 * pinU} fill={C.warmGlow} />
            </g>
          );
        })}
      </svg>
    </div>
      );
    })()}
  </div>
);
}
