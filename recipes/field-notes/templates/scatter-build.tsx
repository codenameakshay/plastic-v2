// size: 1920x1080 or 1080x1920
// Field notes: full scatter plot reveals the primary split and optional empty/target band,
// separates secondarySide, and zooms smoothly into highlightDot for S03 (default: Old Faithful).
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }) {
const CONFIG = {
  paper: '#FBF8F5',
  ink: '#141D2E',
  accent: '#284B9A',
  secondary: '#B85A28',
  warmGlow: '#D98A2B',
  brandName: 'Field Notes',
  figTag: 'FIG. 02  /  272 ERUPTIONS',
  citation: 'Azzalini & Bowman (1990)  ·  n = 272',
  headlineLine1: 'Short or long.',
  headlineLine2: 'Few in between.',
  subNote: 'Only 14 of 272 last 2.5 to 3.5 min.',
  xAxisLabel: 'Eruption length (min)',
  yAxisLabel: 'Wait to next (min)',
  xDomain: [1.4, 5.4],
  yDomain: [40, 100],
  xTicks: [2, 3, 4, 5],
  yTicks: [40, 60, 80, 100],
  splitX: 3.0,
  splitLabel: '3 min split',
  bandRange: [2.5, 3.5],
  secondarySide: 'left',
  highlightDot: [4.5, 83],
  scatterPoints: [[3.6,79.0],[1.8,54.0],[3.333,74.0],[2.283,62.0],[4.533,85.0],[2.883,55.0],[4.7,88.0],[3.6,85.0],[1.95,51.0],[4.35,85.0],[1.833,54.0],[3.917,84.0],[4.2,78.0],[1.75,47.0],[4.7,83.0],[2.167,52.0],[1.75,62.0],[4.8,84.0],[1.6,52.0],[4.25,79.0],[1.8,51.0],[1.75,47.0],[3.45,78.0],[3.067,69.0],[4.533,74.0],[3.6,83.0],[1.967,55.0],[4.083,76.0],[3.85,78.0],[4.433,79.0],[4.3,73.0],[4.467,77.0],[3.367,66.0],[4.033,80.0],[3.833,74.0],[2.017,52.0],[1.867,48.0],[4.833,80.0],[1.833,59.0],[4.783,90.0],[4.35,80.0],[1.883,58.0],[4.567,84.0],[1.75,58.0],[4.533,73.0],[3.317,83.0],[3.833,64.0],[2.1,53.0],[4.633,82.0],[2.0,59.0],[4.8,75.0],[4.716,90.0],[1.833,54.0],[4.833,80.0],[1.733,54.0],[4.883,83.0],[3.717,71.0],[1.667,64.0],[4.567,77.0],[4.317,81.0],[2.233,59.0],[4.5,84.0],[1.75,48.0],[4.8,82.0],[1.817,60.0],[4.4,92.0],[4.167,78.0],[4.7,78.0],[2.067,65.0],[4.7,73.0],[4.033,82.0],[1.967,56.0],[4.5,79.0],[4.0,71.0],[1.983,62.0],[5.067,76.0],[2.017,60.0],[4.567,78.0],[3.883,76.0],[3.6,83.0],[4.133,75.0],[4.333,82.0],[4.1,70.0],[2.633,65.0],[4.067,73.0],[4.933,88.0],[3.95,76.0],[4.517,80.0],[2.167,48.0],[4.0,86.0],[2.2,60.0],[4.333,90.0],[1.867,50.0],[4.817,78.0],[1.833,63.0],[4.3,72.0],[4.667,84.0],[3.75,75.0],[1.867,51.0],[4.9,82.0],[2.483,62.0],[4.367,88.0],[2.1,49.0],[4.5,83.0],[4.05,81.0],[1.867,47.0],[4.7,84.0],[1.783,52.0],[4.85,86.0],[3.683,81.0],[4.733,75.0],[2.3,59.0],[4.9,89.0],[4.417,79.0],[1.7,59.0],[4.633,81.0],[2.317,50.0],[4.6,85.0],[1.817,59.0],[4.417,87.0],[2.617,53.0],[4.067,69.0],[4.25,77.0],[1.967,56.0],[4.6,88.0],[3.767,81.0],[1.917,45.0],[4.5,82.0],[2.267,55.0],[4.65,90.0],[1.867,45.0],[4.167,83.0],[2.8,56.0],[4.333,89.0],[1.833,46.0],[4.383,82.0],[1.883,51.0],[4.933,86.0],[2.033,53.0],[3.733,79.0],[4.233,81.0],[2.233,60.0],[4.533,82.0],[4.817,77.0],[4.333,76.0],[1.983,59.0],[4.633,80.0],[2.017,49.0],[5.1,96.0],[1.8,53.0],[5.033,77.0],[4.0,77.0],[2.4,65.0],[4.6,81.0],[3.567,71.0],[4.0,70.0],[4.5,81.0],[4.083,93.0],[1.8,53.0],[3.967,89.0],[2.2,45.0],[4.15,86.0],[2.0,58.0],[3.833,78.0],[3.5,66.0],[4.583,76.0],[2.367,63.0],[5.0,88.0],[1.933,52.0],[4.617,93.0],[1.917,49.0],[2.083,57.0],[4.583,77.0],[3.333,68.0],[4.167,81.0],[4.333,81.0],[4.5,73.0],[2.417,50.0],[4.0,85.0],[4.167,74.0],[1.883,55.0],[4.583,77.0],[4.25,83.0],[3.767,83.0],[2.033,51.0],[4.433,78.0],[4.083,84.0],[1.833,46.0],[4.417,83.0],[2.183,55.0],[4.8,81.0],[1.833,57.0],[4.8,76.0],[4.1,84.0],[3.966,77.0],[4.233,81.0],[3.5,87.0],[4.366,77.0],[2.25,51.0],[4.667,78.0],[2.1,60.0],[4.35,82.0],[4.133,91.0],[1.867,53.0],[4.6,78.0],[1.783,46.0],[4.367,77.0],[3.85,84.0],[1.933,49.0],[4.5,83.0],[2.383,71.0],[4.7,80.0],[1.867,49.0],[3.833,75.0],[3.417,64.0],[4.233,76.0],[2.4,53.0],[4.8,94.0],[2.0,55.0],[4.15,76.0],[1.867,50.0],[4.267,82.0],[1.75,54.0],[4.483,75.0],[4.0,78.0],[4.117,79.0],[4.083,78.0],[4.267,78.0],[3.917,70.0],[4.55,79.0],[4.083,70.0],[2.417,54.0],[4.183,86.0],[2.217,50.0],[4.45,90.0],[1.883,54.0],[1.85,54.0],[4.283,77.0],[3.95,79.0],[2.333,64.0],[4.15,75.0],[2.35,47.0],[4.933,86.0],[2.9,63.0],[4.583,85.0],[3.833,82.0],[2.083,57.0],[4.367,82.0],[2.133,67.0],[4.35,74.0],[2.2,54.0],[4.45,83.0],[3.567,73.0],[4.5,73.0],[4.15,88.0],[3.817,80.0],[3.917,71.0],[4.45,83.0],[2.0,56.0],[4.283,79.0],[4.767,78.0],[4.533,84.0],[1.85,58.0],[4.25,83.0],[1.983,43.0],[2.25,60.0],[4.75,75.0],[4.117,81.0],[2.15,46.0],[4.417,90.0],[1.817,46.0],[4.467,74.0]],
  emblem: {"viewBox":"0 0 40 40","strokes":[{"d":"M 19.5 32.5 C 19.5 25.5, 20.0 19.5, 21.6 13.0","w":2.35},{"d":"M 13.5 32.5 C 13.2 27.5, 13.0 23.0, 12.6 18.8","w":1.85},{"d":"M 25.5 32.5 C 26.2 28.0, 27.4 24.0, 29.0 20.5","w":1.7},{"d":"M 7.5 35.5 Q 19.5 33.0, 32.5 35.5","w":1.45}],"drop":"M 22.8 3.6 C 21.4 5.9, 20.8 7.1, 20.8 8.0 A 2.0 2.0 0 1 0 24.8 8.0 C 24.8 7.1, 24.2 5.9, 22.8 3.6 Z"},
  zoomStart: 1.75,
  zoomDuration: 0.55,
  duration: 2.30,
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

const head1U = easeOut4(prog(time, 0.02, 0.34));
const head2U = easeOut4(prog(time, 0.16, 0.36));
const subU = easeOut3(prog(time, 0.34, 0.38));
const axisU = easeOut3(prog(time, 0.10, 0.40));
const splitU = easeOut3(prog(time, 0.45, 0.45));
const chromeU = easeOut3(prog(time, 0.00, 0.30));

const zoomU = easeInOut3(prog(time, C.zoomStart, C.zoomDuration));
const axisFade = 1 - easeOut3(prog(time, C.zoomStart - 0.10, 0.28));
const headFade = 1 - easeOut3(prog(time, C.zoomStart + 0.08, 0.36));

const padX = isPortrait ? width * 0.064 : width * 0.050;
const leftW = isPortrait ? width * 0.87 : width * 0.385;
const box = isPortrait
  ? { x: width * 0.17, y: height * 0.49, w: width * 0.75, h: height * 0.34 }
  : { x: width * 0.475, y: height * 0.215, w: width * 0.465, h: height * 0.56 };
const estSerifSafeEm = (text, italic = false) => {
  const s = String(text || '');
  let em = 0;
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if ('ilfjI1.,:;!|\' '.includes(ch)) em += 0.26;
    else if ('rt'.includes(ch)) em += 0.35;
    else if ('mwMWQG'.includes(ch)) em += 0.74;
    else if (ch >= 'A' && ch <= 'Z') em += 0.62;
    else em += 0.47;
  }
  return Math.max(0.6, em * (italic ? 0.84 : 1.0));
};
const safeHeadMaxW = isPortrait ? leftW : (box.x - padX - 116);
const fitSafeHead = (text, basePx, italic) => {
  const f1 = fitFontSize(text, basePx, leftW, italic);
  const est = estSerifSafeEm(text, italic) * f1;
  return est > safeHeadMaxW ? Math.max(18, Math.round(f1 * (safeHeadMaxW / est))) : f1;
};
const headFs = Math.min(
  fitSafeHead(C.headlineLine1, isPortrait ? width * 0.132 : height * 0.122, false),
  fitSafeHead(C.headlineLine2, isPortrait ? width * 0.132 : height * 0.122, true),
);
const subFs = Math.max(MIN_CAP + 8, Math.round(height * (isPortrait ? 0.025 : 0.036)));
const tickFs = Math.max(MIN_CAP + 6, Math.round(height * (isPortrait ? 0.022 : 0.029)));
const axLabelFs = Math.max(MIN_CAP + 10, Math.round(height * (isPortrait ? 0.026 : 0.035)));
const headMaskPad = Math.ceil(headFs * 0.30);

const mapX = (v) => ((v - C.xDomain[0]) / (C.xDomain[1] - C.xDomain[0])) * box.w;
const mapY = (v) => box.h - ((v - C.yDomain[0]) / (C.yDomain[1] - C.yDomain[0])) * box.h;
const hiX = mapX(C.highlightDot[0]);
const hiY = mapY(C.highlightDot[1]);

const s3CenterX = isPortrait ? width * 0.50 : width * 0.745;
const s3CenterY = isPortrait ? height * 0.67 : height * 0.50;

const scale = 1 + 2.35 * zoomU;
const curDotAbsX = box.x + hiX;
const curDotAbsY = box.y + hiY;
const shiftX = (s3CenterX - curDotAbsX) * zoomU;
const shiftY = (s3CenterY - curDotAbsY) * zoomU;

const pulseR = 19 + 4.0 * Math.sin(time * 4.5);

return (
  <div style={{ position: 'relative', width, height, background: C.paper, overflow: 'hidden' }}>
    {renderCornerChrome(chromeU)}

    <div style={{
      position: 'absolute',
      left: padX,
      top: isPortrait ? height * 0.12 : '50%',
      width: leftW,
      opacity: headFade,
      transform: isPortrait
        ? `translateY(${-18 * (1 - headFade)}px)`
        : `translateY(calc(-50% + ${-18 * (1 - headFade)}px))`,
    }}>
      <div style={{ overflow: 'hidden', paddingBottom: headMaskPad, marginBottom: -Math.round(headMaskPad * 0.58) }}>
        <div style={{
          fontFamily: SERIF, fontSize: headFs, fontWeight: 400, color: C.ink, lineHeight: 1.08,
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
      <div style={{
        marginTop: isPortrait ? 16 : 24,
        fontFamily: SANS, fontSize: subFs, fontWeight: 500, color: mixHex(C.ink, C.paper, 0.16),
        lineHeight: 1.32, opacity: subU, transform: `translateY(${10 * (1 - subU)}px)`,
      }}>
        {C.subNote}
      </div>
    </div>

    <div style={{
      position: 'absolute', left: 0, top: 0, width, height,
      transform: `translate(${shiftX}px, ${shiftY}px) translate(${curDotAbsX}px, ${curDotAbsY}px) scale(${scale}) translate(${-curDotAbsX}px, ${-curDotAbsY}px)`,
      transformOrigin: '0 0',
    }}>
      {(() => {
        const pL = isPortrait ? 148 : 138;
        const pR = 54;
        const pT = 56;
        const pB = isPortrait ? 140 : 126;
        const svgW = box.w + pL + pR;
        const svgH = box.h + pT + pB;
        const hasBand = Array.isArray(C.bandRange) && C.bandRange.length === 2;
        const gapX1 = hasBand ? mapX(C.bandRange[0]) : 0;
        const gapX2 = hasBand ? mapX(C.bandRange[1]) : 0;
        const isSecond = (x) => C.splitX != null && (C.secondarySide === 'right' ? x >= C.splitX : x < C.splitX);
        const xTol = (C.xDomain[1] - C.xDomain[0]) * 0.002;
        const yTol = (C.yDomain[1] - C.yDomain[0]) * 0.01;
        const targetCol = isSecond(C.highlightDot[0]) ? C.secondary : C.accent;
        return (
      <div style={{ position: 'absolute', left: box.x - pL, top: box.y - pT, width: svgW, height: svgH }}>
        <svg width={svgW} height={svgH} viewBox={`${-pL} ${-pT} ${svgW} ${svgH}`} style={{ display: 'block' }}>
          <g opacity={axisU * axisFade}>
            {hasBand ? (
              <rect x={Math.min(gapX1, gapX2)} y={0} width={Math.abs(gapX2 - gapX1)} height={box.h}
                fill={rgba(C.secondary, 0.075 * splitU)} />
            ) : null}
            {C.splitX != null ? (
              <>
                <line x1={mapX(C.splitX)} y1={0} x2={mapX(C.splitX)} y2={box.h}
                  stroke={mixHex(C.secondary, C.paper, 0.36)} opacity={splitU}
                  style={{ strokeWidth: 1.8, strokeDasharray: '7 6' }} />
                {C.splitLabel ? (
                  <text x={mapX(C.splitX)} y={-14} fill={C.secondary} opacity={splitU}
                    style={{ fontFamily: SANS, fontSize: tickFs, fontWeight: 700, textAnchor: 'middle' }}>
                    {C.splitLabel}
                  </text>
                ) : null}
              </>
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
            <text x={isPortrait ? -104 : -94} y={box.h / 2} fill={C.ink}
              transform={`rotate(-90 ${isPortrait ? -104 : -94} ${box.h / 2})`}
              style={{ fontFamily: SANS, fontSize: axLabelFs, fontWeight: 600, textAnchor: 'middle' }}>
              {C.yAxisLabel}
            </text>
          </g>

          {C.scatterPoints.map((pt, i) => {
            const isTarget = Math.abs(pt[0] - C.highlightDot[0]) < xTol && Math.abs(pt[1] - C.highlightDot[1]) < yTol;
            const px = mapX(pt[0]);
            const py = mapY(pt[1]);
            const baseCol = isSecond(pt[0]) ? mixHex(C.accent, C.secondary, splitU * 0.92) : C.accent;
            const dotOp = isTarget ? 1 : (0.88 - 0.55 * zoomU);
            const dotColor = isTarget ? targetCol : mixHex(baseCol, mixHex(C.accent, C.paper, 0.84), zoomU * 0.76);
            return (
              <circle key={i} cx={px} cy={py} r={isPortrait ? 7.4 : 6.5} fill={dotColor} opacity={dotOp} />
            );
          })}

          <circle cx={hiX} cy={hiY} r={pulseR} fill="none" stroke={C.secondary}
            opacity={0.94} style={{ strokeWidth: 2.8 / Math.sqrt(scale) }} />
        </svg>
      </div>
        );
      })()}
    </div>
  </div>
);
}
