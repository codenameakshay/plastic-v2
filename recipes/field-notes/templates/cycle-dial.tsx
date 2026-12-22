// size: 1920x1080 or 1080x1920
// Field notes: circular geyser cycle dial showing Fill -> Heat -> Erupt -> Rest around an
// animated miniature geyser cutaway while the tabular counter runs through the 70.9 min mean cycle.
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
  startValue: 0.0,
  endValue: 70.9,
  phases: [
    { key: 'Fill',  start: 0.00, end: 0.42, title: '1. Fill',  desc: 'Ground water refills the crooked pipe.' },
    { key: 'Heat',  start: 0.42, end: 0.80, title: '2. Heat',  desc: 'Deep rock superheats the trapped water.' },
    { key: 'Erupt', start: 0.80, end: 0.90, title: '3. Erupt', desc: 'Steam bursts a 3.5-min water column.' },
    { key: 'Rest',  start: 0.90, end: 1.01, title: '4. Rest',  desc: 'Conduit drains and settles to begin again.' },
  ],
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
    const padY = isPortrait ? height * 0.032 : height * 0.042;
    const embSize = Math.round(Math.max(height * 0.038, U * 0.044));
    const brandFs = Math.round(Math.max(MIN_CAP * 1.55, U * 0.042));
    const figFs = Math.max(MIN_CAP + 2, Math.round(height * 0.019));
    const citeFs = Math.max(MIN_CAP + 3, Math.round(height * 0.021));
    return (
      <div style={{ position: 'absolute', inset: 0, pointerEvents: 'none', opacity: op }}>
        <div style={{ position: 'absolute', left: padX, top: padY, display: 'flex', alignItems: 'center', gap: Math.round(embSize * 0.24) }}>
          {renderEmblem(embSize, C.accent)}
          <span style={{ fontFamily: SERIF, fontSize: brandFs, fontWeight: 500, color: C.accent, letterSpacing: '-0.01em', lineHeight: 1 }}>
            {C.brandName}
          </span>
        </div>
        {C.figTag ? (
          <div style={{
            position: 'absolute', right: padX, top: padY + Math.round((embSize - figFs) * 0.42),
            fontFamily: MONO, fontSize: figFs, fontWeight: 500, letterSpacing: '0.09em',
            color: C.accent, textTransform: 'uppercase', opacity: 0.92,
          }}>
            {C.figTag}
          </div>
        ) : null}
        {C.citation ? (
          <div style={{
            position: 'absolute', left: padX, bottom: padY * 0.85,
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

const fillLevel = countU < 0.42
  ? 0.20 + 0.72 * (countU / 0.42)
  : countU < 0.80
    ? 0.92
    : countU < 0.90
      ? 0.92 - 0.68 * ((countU - 0.80) / 0.10)
      : 0.24;
const heatIntensity = countU < 0.38
  ? 0.12
  : countU < 0.80
    ? 0.12 + 0.88 * ((countU - 0.38) / 0.42)
    : countU < 0.90
      ? 1.0 - 0.65 * ((countU - 0.80) / 0.10)
      : 0.22;
const eruptIntensity = (countU >= 0.78 && countU <= 0.92)
  ? Math.sin(((countU - 0.78) / 0.14) * Math.PI)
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

const stageLabels = [
  { key: 'Fill',  mid: 0.21, rOff: 64 },
  { key: 'Heat',  mid: 0.61, rOff: 68 },
  { key: 'Erupt', mid: 0.85, rOff: 74 },
  { key: 'Rest',  mid: 0.955, rOff: 62 },
];

const maxIrisR = Math.hypot(width, height) * 1.05;

const mBot = cy + innerR;
const ventY = cy - innerR * 0.04;
const chBot = cy + innerR * 0.68;
const waterY = chBot - fillLevel * (chBot - ventY - innerR * 0.08);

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
            {val.toFixed(1)} {C.unitLabel}
          </div>
          <div style={{
            marginTop: 14, fontFamily: SANS, fontSize: phaseTitleFs, fontWeight: 700,
            color: curPhase.key === 'Erupt' || curPhase.key === 'Heat' ? C.secondary : C.accent,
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
          <clipPath id="geyserMedallionClip">
            <circle cx={cx} cy={cy} r={innerR - 2} />
          </clipPath>
          <clipPath id="medallionWaterClip">
            <rect x={cx - innerR} y={waterY} width={innerR * 2} height={mBot - waterY + 10} />
          </clipPath>
          <radialGradient id="heatBedGlow" cx="50%" cy="50%" r="50%">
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
          const isErupt = p.key === 'Erupt';
          const isHeat = p.key === 'Heat';
          const arcCol = isErupt ? C.secondary : isHeat ? C.warmGlow : C.accent;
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
            stroke={curPhase.key === 'Erupt' ? C.secondary : C.accent}
            style={{ strokeWidth: 5.2, strokeLinecap: 'round' }} />
        ) : null}

        {stageLabels.map((sl) => {
          const a = startA + sl.mid * Math.PI * 2;
          const lx = cx + Math.cos(a) * (dialR + sl.rOff);
          const ly = cy + Math.sin(a) * (dialR + sl.rOff) + stageTagFs * 0.34;
          const active = sl.key === curPhase.key;
          const col = active ? (sl.key === 'Erupt' || sl.key === 'Heat' ? C.secondary : C.accent) : mixHex(C.ink, C.paper, 0.34);
          return (
            <text key={sl.key} x={lx} y={ly} fill={col}
              style={{ fontFamily: SANS, fontSize: stageTagFs, fontWeight: active ? 700 : 500, textAnchor: 'middle' }}>
              {sl.key}
            </text>
          );
        })}

        <circle cx={cx} cy={cy} r={innerR} fill={C.paper} stroke={mixHex(C.accent, C.paper, 0.42)} style={{ strokeWidth: 2.0 }} />
        <g clipPath="url(#geyserMedallionClip)">
          <path d={`M ${cx - innerR} ${ventY + 14} Q ${cx - 32} ${ventY + 8}, ${cx - 10} ${ventY} L ${cx + 10} ${ventY} Q ${cx + 38} ${ventY + 10}, ${cx + innerR} ${ventY + 16} L ${cx + innerR} ${mBot} L ${cx - innerR} ${mBot} Z`}
            fill={mixHex(C.accent, C.paper, 0.80)} />
          <circle cx={cx + 6} cy={chBot + 14} r={innerR * 0.56} fill="url(#heatBedGlow)" />

          {(() => {
            const pipeD = `M ${cx - 7} ${ventY} C ${cx - 10} ${ventY + 26}, ${cx - 18} ${ventY + 42}, ${cx - 8} ${ventY + 62} C ${cx - 2} ${ventY + 76}, ${cx - 48} ${ventY + 82}, ${cx - 46} ${chBot - 10} C ${cx - 44} ${chBot + 10}, ${cx + 52} ${chBot + 10}, ${cx + 54} ${chBot - 10} C ${cx + 56} ${ventY + 82}, ${cx + 18} ${ventY + 74}, ${cx + 12} ${ventY + 56} C ${cx + 8} ${ventY + 38}, ${cx + 6} ${ventY + 22}, ${cx + 7} ${ventY} Z`;
            return (
              <g>
                <path d={pipeD} fill={C.paper} />
                <g clipPath="url(#medallionWaterClip)">
                  <path d={pipeD} fill={mixHex(C.accent, C.warmGlow, heatIntensity * 0.45)} opacity={0.55} />
                </g>
                <path d={pipeD} fill="none" stroke={C.ink} style={{ strokeWidth: 2.2 }} />
              </g>
            );
          })()}

          <path d={`M ${cx - innerR} ${ventY + 14} Q ${cx - 32} ${ventY + 8}, ${cx - 10} ${ventY} M ${cx + 10} ${ventY} Q ${cx + 38} ${ventY + 10}, ${cx + innerR} ${ventY + 16}`}
            fill="none" stroke={C.ink} style={{ strokeWidth: 2.2 }} />

          {heatIntensity > 0.30 ? (
            <g opacity={heatIntensity}>
              {[0, 1, 2, 3, 4].map((b) => {
                const cyB = chBot - 12 - (((time * 48 + b * 24) % 92));
                const cxB = cx + Math.sin(b * 2.1 + time * 4) * (cyB > ventY + 75 ? 24 : 5);
                return <circle key={b} cx={cxB} cy={cyB} r={3.0 + (b % 2)} fill={C.secondary} opacity={0.82} />;
              })}
            </g>
          ) : null}

          {eruptIntensity > 0.02 ? (
            <g opacity={eruptIntensity}>
              {(() => {
                const ph = innerR * 0.86 * eruptIntensity;
                const topY = ventY - ph;
                return (
                  <g>
                    <path d={`M ${cx - 6} ${ventY} C ${cx - 8} ${ventY - ph * 0.45}, ${cx - 4} ${ventY - ph * 0.8}, ${cx + 8} ${topY} C ${cx + 22} ${ventY - ph * 0.72}, ${cx + 16} ${ventY - ph * 0.35}, ${cx + 7} ${ventY} Z`}
                      fill={C.accent} opacity={0.55} />
                    <path d={`M ${cx - 2} ${ventY} C ${cx - 2} ${ventY - ph * 0.5}, ${cx + 2} ${ventY - ph * 0.8}, ${cx + 10} ${topY}`}
                      fill="none" stroke={C.ink} style={{ strokeWidth: 2.6, strokeLinecap: 'round' }} />
                    <path d={`M ${cx + 3} ${ventY} C ${cx + 5} ${ventY - ph * 0.45}, ${cx + 12} ${ventY - ph * 0.75}, ${cx + 22} ${topY + 12}`}
                      fill="none" stroke={C.accent} style={{ strokeWidth: 2.0, strokeLinecap: 'round' }} />
                    {[0, 1, 2, 3, 4, 5].map((d) => (
                      <circle key={d} cx={cx + 6 + d * 8} cy={topY + (d % 3) * 10 - 4} r={2.8} fill={C.accent} />
                    ))}
                  </g>
                );
              })()}
            </g>
          ) : null}
        </g>

        <line x1={cx + Math.cos(curA) * (innerR + 4)} y1={cy + Math.sin(curA) * (innerR + 4)}
          x2={ptrX} y2={ptrY} stroke={mixHex(C.ink, C.paper, 0.54)}
          style={{ strokeWidth: 1.5, strokeDasharray: '4 5' }} />

        <circle cx={ptrX} cy={ptrY} r={14} fill={C.paper} stroke={curPhase.key === 'Erupt' ? C.secondary : C.accent} style={{ strokeWidth: 3.8 }} />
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
