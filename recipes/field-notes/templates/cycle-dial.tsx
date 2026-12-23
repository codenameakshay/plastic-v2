// size: 1920x1080 or 1080x1920
// Field notes: circular cycle dial showing CONFIG.phases around an animated CONFIG.medallion
// cutaway while the tabular counter runs startValue -> endValue (default: Old Faithful).
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }) {
const CONFIG = {
  paper: '#FBF8F5',
  irisBg: '#EDF1F7',
  ink: '#141D2E',
  accent: '#284B9A',
  secondary: '#B85A28',
  warmGlow: '#D98A2B',
  brandName: 'Field Notes',
  figTag: 'FIG. 07  /  MEAN CYCLE',
  citation: 'Mean wait: 70.9 min  ·  Mean eruption: 3.5 min  ·  Schematic phases',
  headlineLine1: 'One geyser cycle:',
  headlineLine2a: 'fill, heat,',
  headlineLine2b: 'erupt, rest.',
  unitLabel: 'min',
  valueDecimals: 1,
  startValue: 0.0,
  endValue: 70.9,
  phases: [
    { key: 'Fill',  start: 0.00, end: 0.42, title: '1. Fill',  desc: 'Ground water refills the crooked pipe.', tone: 'accent', rOff: 64, level: [0.20, 0.92], glow: [0.12, 0.12] },
    { key: 'Heat',  start: 0.42, end: 0.80, title: '2. Heat',  desc: 'Deep rock superheats the trapped water.', tone: 'warm', rOff: 68, level: [0.92, 0.92], glow: [0.12, 1.00], glowStart: 0.38 },
    { key: 'Erupt', start: 0.80, end: 0.90, title: '3. Erupt', desc: 'Steam bursts a 3.5-min water column.', tone: 'secondary', rOff: 74, level: [0.92, 0.24], glow: [1.00, 0.35], active: true },
    { key: 'Rest',  start: 0.90, end: 1.01, title: '4. Rest',  desc: 'Conduit drains and settles to begin again.', tone: 'accent', rOff: 62, labelMid: 0.955, level: [0.24, 0.24], glow: [0.22, 0.22] },
  ],
  medallion: {
    viewBox: '-189 -189 378 378',
    pivot: [0, -7.56],
    motion: 'rise',
    fillBounds: [7.56, 128.52],
    glowCenter: [6, 142.52, 105.84],
    activeRange: [0.78, 0.92],
    washes: [
      { d: 'M -189 6.44 Q -32 0.44, -10 -7.56 L 10 -7.56 Q 38 2.44, 189 8.44 L 189 189 L -189 189 Z', tone: 'light', op: 1, part: 'ground' },
      { d: 'M -7 -7.56 C -10 18.44, -18 34.44, -8 54.44 C -2 68.44, -48 74.44, -46 118.52 C -44 138.52, 52 138.52, 54 118.52 C 56 74.44, 18 66.44, 12 48.44 C 8 30.44, 6 14.44, 7 -7.56 Z', tone: 'paper', op: 1, part: 'interior' },
      { d: 'M -7 -7.56 C -10 18.44, -18 34.44, -8 54.44 C -2 68.44, -48 74.44, -46 118.52 C -44 138.52, 52 138.52, 54 118.52 C 56 74.44, 18 66.44, 12 48.44 C 8 30.44, 6 14.44, 7 -7.56 Z', tone: 'accent', op: 0.55, part: 'fill' },
      { d: 'M -6 -7.56 C -8 -80.7, -4 -137.6, 8 -170.1 C 22 -124.6, 16 -64.4, 7 -7.56 Z', tone: 'accent', op: 0.55, part: 'plume' },
    ],
    strokes: [
      { d: 'M -7 -7.56 C -10 18.44, -18 34.44, -8 54.44 C -2 68.44, -48 74.44, -46 118.52 C -44 138.52, 52 138.52, 54 118.52 C 56 74.44, 18 66.44, 12 48.44 C 8 30.44, 6 14.44, 7 -7.56 Z', w: 2.2, tone: 'ink', op: 1, part: 'ground', cap: 'butt' },
      { d: 'M -189 6.44 Q -32 0.44, -10 -7.56 M 10 -7.56 Q 38 2.44, 189 8.44', w: 2.2, tone: 'ink', op: 1, part: 'ground', cap: 'butt' },
      { d: 'M -2 -7.56 C -2 -88.83, 2 -137.59, 10 -170.1', w: 2.6, tone: 'ink', op: 1, part: 'plume', cap: 'round' },
      { d: 'M 3 -7.56 C 5 -80.7, 12 -129.46, 22 -158.1', w: 2.0, tone: 'accent', op: 1, part: 'plume', cap: 'round' },
    ],
    dots: [
      { cx: 0, cy: 116.52, r: 3.0, tone: 'secondary', op: 0.82, part: 'heat', idx: 0 },
      { cx: 0, cy: 116.52, r: 4.0, tone: 'secondary', op: 0.82, part: 'heat', idx: 1 },
      { cx: 0, cy: 116.52, r: 3.0, tone: 'secondary', op: 0.82, part: 'heat', idx: 2 },
      { cx: 0, cy: 116.52, r: 4.0, tone: 'secondary', op: 0.82, part: 'heat', idx: 3 },
      { cx: 0, cy: 116.52, r: 3.0, tone: 'secondary', op: 0.82, part: 'heat', idx: 4 },
      { cx: 6, cy: -174.1, r: 2.8, tone: 'accent', op: 1, part: 'plume' },
      { cx: 14, cy: -164.1, r: 2.8, tone: 'accent', op: 1, part: 'plume' },
      { cx: 22, cy: -154.1, r: 2.8, tone: 'accent', op: 1, part: 'plume' },
      { cx: 30, cy: -174.1, r: 2.8, tone: 'accent', op: 1, part: 'plume' },
      { cx: 38, cy: -164.1, r: 2.8, tone: 'accent', op: 1, part: 'plume' },
      { cx: 46, cy: -154.1, r: 2.8, tone: 'accent', op: 1, part: 'plume' },
    ],
  },
  emblem: {"viewBox":"0 0 40 40","strokes":[{"d":"M 19.5 32.5 C 19.5 25.5, 20.0 19.5, 21.6 13.0","w":2.35},{"d":"M 13.5 32.5 C 13.2 27.5, 13.0 23.0, 12.6 18.8","w":1.85},{"d":"M 25.5 32.5 C 26.2 28.0, 27.4 24.0, 29.0 20.5","w":1.7},{"d":"M 7.5 35.5 Q 19.5 33.0, 32.5 35.5","w":1.45}],"drop":"M 22.8 3.6 C 21.4 5.9, 20.8 7.1, 20.8 8.0 A 2.0 2.0 0 1 0 24.8 8.0 C 24.8 7.1, 24.2 5.9, 22.8 3.6 Z"},
  countStart: 0.28,
  countDur: 3.55,
  irisStart: 4.62,
  irisDur: 0.38,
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

const openFade = easeOut3(prog(time, 0.00, 0.22));
const head1U = easeOut4(prog(time, 0.02, 0.34));
const head2U = easeOut4(prog(time, 0.14, 0.36));
const rawCountU = prog(time, C.countStart, C.countDur);
const countU = 0.55 * rawCountU + 0.45 * easeInOut3(rawCountU);
const irisU = easeInOut3(prog(time, C.irisStart, C.irisDur));

const val = C.startValue + (C.endValue - C.startValue) * countU;
const curIdx = Math.max(0, C.phases.findIndex((p) => countU < p.end));
const curPhase = C.phases[curIdx === -1 ? C.phases.length - 1 : curIdx];

const padX = isPortrait ? width * 0.064 : width * 0.048;
const leftW = isPortrait ? width * 0.87 : width * 0.425;
const headFs = Math.min(
  fitFontSize(C.headlineLine1, isPortrait ? width * 0.120 : height * 0.120, leftW, false),
  fitFontSize(C.headlineLine2b, isPortrait ? width * 0.120 : height * 0.120, leftW, true),
);
const headMaskPad = Math.ceil(headFs * 0.30);
const counterFs = Math.round(height * (isPortrait ? 0.056 : 0.088));
const phaseTitleFs = Math.max(MIN_CAP + 10, Math.round(height * (isPortrait ? 0.028 : 0.040)));
const phaseDescFs = Math.max(MIN_CAP + 6, Math.round(height * (isPortrait ? 0.021 : 0.028)));
const stageTagFs = Math.max(MIN_CAP + 6, Math.round(height * (isPortrait ? 0.021 : 0.028)));

const cx = isPortrait ? width * 0.50 : width * 0.725;
const cy = isPortrait ? height * 0.70 : height * 0.50;
const dialR = Math.round(U * (isPortrait ? 0.255 : 0.312));
const innerR = Math.round(dialR * 0.56);

const startA = -Math.PI / 2;
const curA = startA + countU * Math.PI * 2;
const ptrX = cx + Math.cos(curA) * dialR;
const ptrY = cy + Math.sin(curA) * dialR;

const makeArc = (r, a0, a1) => {
  const span = a1 - a0;
  if (span <= 0.008) return '';
  const sx = cx + Math.cos(a0) * r;
  const sy = cy + Math.sin(a0) * r;
  const ex = cx + Math.cos(a1) * r;
  const ey = cy + Math.sin(a1) * r;
  const large = span > Math.PI ? 1 : 0;
  return `M ${sx} ${sy} A ${r} ${r} 0 ${large} 1 ${ex} ${ey}`;
};

const phaseTone = (tone) => {
  if (tone === 'secondary') return C.secondary;
  if (tone === 'warm') return C.warmGlow;
  if (tone === 'tertiary') return C.tertiary || '#2A6F4E';
  return C.accent;
};
const phaseLabelColor = (tone) => (tone === 'secondary' || tone === 'warm') ? C.secondary : C.accent;

// Drive fillLevel, heatIntensity (glow), and activeIntensity purely from CONFIG.phases & CONFIG.medallion
const curSpan = Math.max(0.001, Math.min(1, curPhase.end) - curPhase.start);
const phaseLocalU = clamp((countU - curPhase.start) / curSpan);
const fillLevel = Array.isArray(curPhase.level)
  ? curPhase.level[0] + (curPhase.level[1] - curPhase.level[0]) * phaseLocalU
  : clamp(countU);

const glowPhase = C.phases.find((p) => p.glowStart != null && countU >= p.glowStart && countU < Math.min(1, p.end));
const heatIntensity = glowPhase && Array.isArray(glowPhase.glow)
  ? glowPhase.glow[0] + (glowPhase.glow[1] - glowPhase.glow[0]) * clamp((countU - glowPhase.glowStart) / Math.max(0.001, Math.min(1, glowPhase.end) - glowPhase.glowStart))
  : Array.isArray(curPhase.glow)
    ? curPhase.glow[0] + (curPhase.glow[1] - curPhase.glow[0]) * phaseLocalU
    : (curPhase.tone === 'warm' || curPhase.tone === 'secondary' ? 0.85 : 0.15);

const activePhase = C.phases.find((p) => p.active) || C.phases.find((p) => p.tone === 'secondary');
const actLo = C.medallion?.activeRange ? C.medallion.activeRange[0] : (activePhase ? activePhase.start : 0.75);
const actHi = C.medallion?.activeRange ? C.medallion.activeRange[1] : (activePhase ? Math.min(1, activePhase.end) : 0.92);
const activeIntensity = (countU >= actLo && countU <= actHi)
  ? Math.sin(((countU - actLo) / Math.max(0.001, actHi - actLo)) * Math.PI)
  : 0;

const outerTicks = [];
for (let i = 0; i < 72; i++) {
  const a = startA + (i / 72) * Math.PI * 2;
  const major = i % 6 === 0;
  const r1 = dialR + 10;
  const r2 = dialR + (major ? 24 : 16);
  outerTicks.push({
    x1: cx + Math.cos(a) * r1, y1: cy + Math.sin(a) * r1,
    x2: cx + Math.cos(a) * r2, y2: cy + Math.sin(a) * r2,
    major,
  });
}

const stageLabels = C.phases.map((p) => ({
  key: p.key,
  tone: p.tone || 'accent',
  mid: p.labelMid ?? (p.start + Math.min(1, p.end)) / 2,
  rOff: p.rOff || 66,
}));

const maxIrisR = Math.hypot(width, height) * 1.05;
const med = C.medallion || {};
const medVb = (med.viewBox || '-189 -189 378 378').split(/\s+/).map(Number);
const medHalf = (medVb[2] || 378) / 2;
const medScale = innerR / medHalf;
const medFillTop = med.fillBounds ? med.fillBounds[0] : -medHalf * 0.6;
const medFillBot = med.fillBounds ? med.fillBounds[1] : medHalf * 0.72;
const medWaterY = medFillBot - fillLevel * (medFillBot - medFillTop);
const medPivot = med.pivot || [0, 0];
const medMotion = med.motion || 'rise';
const medTone = (tone) => {
  if (tone === 'ink') return C.ink;
  if (tone === 'accent') return C.accent;
  if (tone === 'secondary') return C.secondary;
  if (tone === 'mid') return mixHex(C.accent, C.paper, 0.34);
  if (tone === 'light') return mixHex(C.accent, C.paper, 0.80);
  if (tone === 'deep') return mixHex(C.accent, C.ink, 0.36);
  if (tone === 'paper') return C.paper;
  if (tone === 'warm') return C.warmGlow;
  return C.accent;
};

return (
  <div style={{ position: 'relative', width, height, background: C.paper, overflow: 'hidden' }}>
    <div style={{ position: 'absolute', inset: 0, opacity: openFade }}>
      {renderCornerChrome(1)}

      <div style={{
        position: 'absolute',
        left: padX,
        top: isPortrait ? height * 0.098 : '50%',
        transform: isPortrait ? 'none' : 'translateY(-50%)',
        width: leftW,
      }}>
        <div style={{ overflow: 'hidden', paddingBottom: headMaskPad, marginBottom: -Math.round(headMaskPad * 0.80) }}>
          <div style={{
            fontFamily: SERIF, fontSize: headFs, fontWeight: 400, color: C.ink, lineHeight: 1.04,
            transform: `translateY(${(1 - head1U) * 118}%)`,
          }}>
            {C.headlineLine1}
          </div>
        </div>
        {isPortrait ? (
          <div style={{ overflow: 'hidden', paddingBottom: headMaskPad }}>
            <div style={{
              fontFamily: SERIF,
              fontSize: fitFontSize(`${C.headlineLine2a} ${C.headlineLine2b}`, headFs, leftW, true),
              fontWeight: 400, fontStyle: 'italic', color: C.accent,
              lineHeight: 1.04, transform: `translateY(${(1 - head2U) * 118}%)`,
            }}>
              {`${C.headlineLine2a} ${C.headlineLine2b}`}
            </div>
          </div>
        ) : (
          <>
            <div style={{ overflow: 'hidden', paddingBottom: headMaskPad, marginBottom: -Math.round(headMaskPad * 0.82) }}>
              <div style={{
                fontFamily: SERIF, fontSize: headFs, fontWeight: 400, fontStyle: 'italic', color: C.accent,
                lineHeight: 1.02, transform: `translateY(${(1 - head2U) * 118}%)`,
              }}>
                {C.headlineLine2a}
              </div>
            </div>
            <div style={{ overflow: 'hidden', paddingBottom: headMaskPad }}>
              <div style={{
                fontFamily: SERIF, fontSize: headFs, fontWeight: 400, fontStyle: 'italic', color: C.accent,
                lineHeight: 1.02, transform: `translateY(${(1 - head2U) * 118}%)`,
              }}>
                {C.headlineLine2b}
              </div>
            </div>
          </>
        )}

        <div style={{ marginTop: isPortrait ? 20 : 48 }}>
          <div style={{
            fontFamily: SANS, fontSize: counterFs, fontWeight: 700, color: C.ink,
            fontVariantNumeric: 'tabular-nums', letterSpacing: '-0.025em', lineHeight: 1.04,
          }}>
            {val.toFixed(C.valueDecimals ?? 1)} {C.unitLabel}
          </div>
          <div style={{
            marginTop: 14, fontFamily: SANS, fontSize: phaseTitleFs, fontWeight: 700,
            color: phaseLabelColor(curPhase.tone),
          }}>
            {curPhase.title}
          </div>
          <div style={{
            marginTop: 8, fontFamily: SANS, fontSize: phaseDescFs, fontWeight: 400,
            color: mixHex(C.ink, C.paper, 0.22), lineHeight: 1.32,
          }}>
            {curPhase.desc}
          </div>
        </div>
      </div>

      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}
        style={{ position: 'absolute', inset: 0, display: 'block', pointerEvents: 'none' }}>
        <defs>
          <clipPath id="medallionClip">
            <circle cx={cx} cy={cy} r={innerR - 2} />
          </clipPath>
          <clipPath id="medallionFillClip">
            <rect x={-medHalf} y={medWaterY} width={medHalf * 2} height={medHalf - medWaterY + 10} />
          </clipPath>
          <radialGradient id="medallionGlow" cx="50%" cy="50%" r="50%">
            <stop offset="0%" stopColor={C.warmGlow} stopOpacity={0.78 * heatIntensity} />
            <stop offset="55%" stopColor={C.secondary} stopOpacity={0.28 * heatIntensity} />
            <stop offset="100%" stopColor={C.warmGlow} stopOpacity="0" />
          </radialGradient>
        </defs>

        {outerTicks.map((tk, i) => (
          <line key={`ot${i}`} x1={tk.x1} y1={tk.y1} x2={tk.x2} y2={tk.y2}
            stroke={mixHex(C.accent, C.paper, tk.major ? 0.36 : 0.64)}
            style={{ strokeWidth: tk.major ? 1.7 : 1.0 }} />
        ))}

        {C.phases.map((p) => {
          const a0 = startA + p.start * Math.PI * 2;
          const a1 = startA + Math.min(1, p.end) * Math.PI * 2;
          const arcCol = phaseTone(p.tone);
          const active = p.key === curPhase.key;
          return (
            <g key={p.key}>
              <path d={makeArc(dialR, a0 + 0.025, a1 - 0.025)} fill="none"
                stroke={mixHex(arcCol, C.paper, active ? 0.32 : 0.72)}
                style={{ strokeWidth: active ? 8.5 : 5.0, strokeLinecap: 'round' }} />
              <line x1={cx + Math.cos(a0) * (dialR - 11)} y1={cy + Math.sin(a0) * (dialR - 11)}
                x2={cx + Math.cos(a0) * (dialR + 13)} y2={cy + Math.sin(a0) * (dialR + 13)}
                stroke={C.ink} opacity={0.44} style={{ strokeWidth: 1.6 }} />
            </g>
          );
        })}

        {countU > 0.005 ? (
          <path d={makeArc(dialR, startA, curA)} fill="none"
            stroke={curPhase.tone === 'secondary' ? C.secondary : C.accent}
            style={{ strokeWidth: 5.2, strokeLinecap: 'round' }} />
        ) : null}

        {stageLabels.map((sl) => {
          const a = startA + sl.mid * Math.PI * 2;
          const cosA = Math.cos(a);
          const sinA = Math.sin(a);
          const isLong = String(sl.key || '').length > 5;
          let anchor = 'middle';
          let lx = cx + cosA * (dialR + sl.rOff);
          let ly = cy + sinA * (dialR + sl.rOff) + stageTagFs * 0.34;
          let lblFs = stageTagFs;
          if (isLong) {
            if (cosA > 0.25) {
              anchor = 'start';
              lx = cx + cosA * (dialR + 36);
              ly = cy + sinA * (dialR + 40) + stageTagFs * 0.34;
              const avail = Math.max(70, width - lx - 18);
              const est = String(sl.key).length * 0.56 * stageTagFs;
              if (est > avail) lblFs = Math.max(18, Math.round(stageTagFs * (avail / est)));
            } else if (cosA < -0.25) {
              anchor = 'end';
              lx = cx + cosA * (dialR + 36);
              ly = cy + sinA * (dialR + 44) + stageTagFs * 0.34;
              const minX = isPortrait ? 18 : (padX + leftW + 16);
              const avail = Math.max(70, lx - minX);
              const est = String(sl.key).length * 0.56 * stageTagFs;
              if (est > avail) lblFs = Math.max(18, Math.round(stageTagFs * (avail / est)));
            }
          }
          const active = sl.key === curPhase.key;
          const col = active ? phaseLabelColor(sl.tone) : mixHex(C.ink, C.paper, 0.34);
          return (
            <text key={sl.key} x={lx} y={ly} fill={col}
              style={{ fontFamily: SANS, fontSize: lblFs, fontWeight: active ? 700 : 500, textAnchor: anchor }}>
              {sl.key}
            </text>
          );
        })}

        <circle cx={cx} cy={cy} r={innerR} fill={C.paper} stroke={mixHex(C.accent, C.paper, 0.42)} style={{ strokeWidth: 2.0 }} />
        <g clipPath="url(#medallionClip)">
          <g transform={`translate(${cx} ${cy}) scale(${medScale})`}>
            {(med.washes || []).filter((w) => w.part === 'ground' || !w.part).map((w, i) => (
              <path key={`mw${i}`} d={w.d} fill={medTone(w.tone)} opacity={w.op ?? 1} />
            ))}
            {med.glowCenter ? (
              <circle cx={med.glowCenter[0]} cy={med.glowCenter[1]} r={med.glowCenter[2]} fill="url(#medallionGlow)" />
            ) : null}
            {(med.washes || []).filter((w) => w.part === 'interior').map((w, i) => (
              <path key={`mi${i}`} d={w.d} fill={medTone(w.tone)} opacity={w.op ?? 1} />
            ))}
            <g clipPath="url(#medallionFillClip)">
              {(med.washes || []).filter((w) => w.part === 'fill').map((w, i) => (
                <path key={`mf${i}`} d={w.d} fill={mixHex(medTone(w.tone), C.warmGlow, heatIntensity * 0.45)} opacity={w.op ?? 0.55} />
              ))}
            </g>
            {(med.strokes || []).filter((s) => s.part !== 'plume' && s.part !== 'active').map((s, i) => (
              <path key={`ms${i}`} d={s.d} fill="none" stroke={medTone(s.tone)} opacity={s.op ?? 1}
                style={{ strokeWidth: s.w || 2.2, ...(s.cap ? { strokeLinecap: s.cap } : { strokeLinecap: 'round', strokeLinejoin: 'round' }) }} />
            ))}
            {heatIntensity > 0.30 ? (
              <g opacity={heatIntensity}>
                {(med.dots || []).filter((d) => d.part === 'heat').map((d, b) => {
                  const idx = d.idx ?? b;
                  const cyB = d.cy - (((time * 48 + idx * 24) % 92));
                  const cxB = d.cx + Math.sin(idx * 2.1 + time * 4) * (cyB > (medPivot[1] + 75) ? 24 : 5);
                  return <circle key={`mh${b}`} cx={cxB} cy={cyB} r={d.r} fill={medTone(d.tone)} opacity={d.op ?? 0.82} />;
                })}
              </g>
            ) : null}
            {(med.dots || []).filter((d) => d.part === 'ground').map((d, i) => (
              <circle key={`mgd${i}`} cx={d.cx} cy={d.cy} r={d.r} fill={medTone(d.tone)} opacity={d.op ?? 1} />
            ))}
            {activeIntensity > 0.02 ? (() => {
              const [px, py] = medPivot;
              const activeTransform = medMotion === 'drift'
                ? `translate(${(activeIntensity - 0.5) * 38} ${Math.sin(time * 2.2) * 4})`
                : medMotion === 'pulse'
                  ? `translate(${px} ${py}) scale(${0.55 + 0.45 * activeIntensity + 0.06 * Math.sin(time * 4)}) translate(${-px} ${-py})`
                  : `translate(${px} ${py}) scale(1 ${activeIntensity}) translate(${-px} ${-py})`;
              const activeWashes = (med.washes || []).filter((w) => w.part === 'plume' || w.part === 'active');
              const activeStrokes = (med.strokes || []).filter((s) => s.part === 'plume' || s.part === 'active');
              const activeDots = (med.dots || []).filter((d) => d.part === 'plume' || d.part === 'active');
              return (
                <g opacity={activeIntensity}>
                  <g transform={activeTransform}>
                    {activeWashes.map((w, i) => (
                      <path key={`mpw${i}`} d={w.d} fill={medTone(w.tone)} opacity={w.op ?? 0.55} />
                    ))}
                    {activeStrokes.map((s, i) => (
                      <path key={`mps${i}`} d={s.d} fill="none" stroke={medTone(s.tone)} opacity={s.op ?? 1}
                        style={{ strokeWidth: s.w || 2.2, strokeLinecap: 'round', strokeLinejoin: 'round' }} />
                    ))}
                  </g>
                  {activeDots.map((d, i) => {
                    const dx = medMotion === 'drift' ? d.cx + (activeIntensity - 0.5) * 38
                      : medMotion === 'pulse' ? px + (d.cx - px) * (0.55 + 0.45 * activeIntensity)
                      : d.cx;
                    const dy = medMotion === 'drift' ? d.cy + Math.sin(time * 2.2 + i) * 4
                      : medMotion === 'pulse' ? py + (d.cy - py) * (0.55 + 0.45 * activeIntensity)
                      : py + (d.cy - py) * activeIntensity;
                    return <circle key={`mpd${i}`} cx={dx} cy={dy} r={d.r} fill={medTone(d.tone)} opacity={d.op ?? 1} />;
                  })}
                </g>
              );
            })() : null}
          </g>
        </g>

        <line x1={cx + Math.cos(curA) * (innerR + 4)} y1={cy + Math.sin(curA) * (innerR + 4)}
          x2={ptrX} y2={ptrY} stroke={mixHex(C.ink, C.paper, 0.54)}
          style={{ strokeWidth: 1.5, strokeDasharray: '4 5' }} />

        <circle cx={ptrX} cy={ptrY} r={14} fill={C.paper} stroke={curPhase.tone === 'secondary' ? C.secondary : C.accent} style={{ strokeWidth: 3.8 }} />
        <circle cx={ptrX} cy={ptrY} r={6} fill={C.secondary} />
      </svg>
    </div>

    {irisU > 0.002 ? (
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}
        style={{ position: 'absolute', inset: 0, pointerEvents: 'none' }}>
        <circle cx={ptrX} cy={ptrY} r={maxIrisR * irisU} fill={C.irisBg} />
      </svg>
    ) : null}
  </div>
);
}
