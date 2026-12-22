// size: 1920x1080 or 1080x1920
// Field notes: camera pulls smoothly back and tilts from the Scene 8 forecast sheets to reveal
// a sweeping archival wall of 30 Old Faithful field plates, closing with a warm-paper iris.
// Edit CONFIG only. Times are seconds from the start of THIS clip.

import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, fps, width, height }) {
const CONFIG = {
  paper: '#FBF8F5',
  plateBg: '#EDF1F7',
  ink: '#141D2E',
  accent: '#284B9A',
  secondary: '#B85A28',
  warmGlow: '#D98A2B',
  plateTitles: [
    'Wait forecast · r = 0.90',
    'Duration histogram · n = 272',
    'Two groups · 64% long / 36% short',
    'Geyser cross-section · Fig. 04',
    'After short vs after long',
    '70.9 min cycle · Schematic',
  ],
  primaryShare: 0.643, // 175 / 272 = 64.3% long, 35.7% short
  scatterPoints: [[3.6,79.0],[1.8,54.0],[3.333,74.0],[2.283,62.0],[4.533,85.0],[2.883,55.0],[4.7,88.0],[3.6,85.0],[1.95,51.0],[4.35,85.0],[1.833,54.0],[3.917,84.0],[4.2,78.0],[1.75,47.0],[4.7,83.0],[2.167,52.0],[1.75,62.0],[4.8,84.0],[1.6,52.0],[4.25,79.0],[1.8,51.0],[1.75,47.0],[3.45,78.0],[3.067,69.0],[4.533,74.0],[3.6,83.0],[1.967,55.0],[4.083,76.0],[3.85,78.0],[4.433,79.0],[4.3,73.0],[4.467,77.0],[3.367,66.0],[4.033,80.0],[3.833,74.0],[2.017,52.0],[1.867,48.0],[4.833,80.0],[1.833,59.0],[4.783,90.0],[4.35,80.0],[1.883,58.0],[4.567,84.0],[1.75,58.0],[4.533,73.0],[3.317,83.0],[3.833,64.0],[2.1,53.0],[4.633,82.0],[2.0,59.0],[4.8,75.0],[4.716,90.0],[1.833,54.0],[4.833,80.0],[1.733,54.0],[4.883,83.0],[3.717,71.0],[1.667,64.0],[4.567,77.0],[4.317,81.0],[2.233,59.0],[4.5,84.0],[1.75,48.0],[4.8,82.0],[1.817,60.0],[4.4,92.0],[4.167,78.0],[4.7,78.0],[2.067,65.0],[4.7,73.0],[4.033,82.0],[1.967,56.0],[4.5,79.0],[4.0,71.0],[1.983,62.0],[5.067,76.0],[2.017,60.0],[4.567,78.0],[3.883,76.0],[3.6,83.0],[4.133,75.0],[4.333,82.0],[4.1,70.0],[2.633,65.0],[4.067,73.0],[4.933,88.0],[3.95,76.0],[4.517,80.0],[2.167,48.0],[4.0,86.0],[2.2,60.0],[4.333,90.0],[1.867,50.0],[4.817,78.0],[1.833,63.0],[4.3,72.0],[4.667,84.0],[3.75,75.0],[1.867,51.0],[4.9,82.0],[2.483,62.0],[4.367,88.0],[2.1,49.0],[4.5,83.0],[4.05,81.0],[1.867,47.0],[4.7,84.0],[1.783,52.0],[4.85,86.0],[3.683,81.0],[4.733,75.0],[2.3,59.0],[4.9,89.0],[4.417,79.0],[1.7,59.0],[4.633,81.0],[2.317,50.0],[4.6,85.0],[1.817,59.0],[4.417,87.0],[2.617,53.0],[4.067,69.0],[4.25,77.0],[1.967,56.0],[4.6,88.0],[3.767,81.0],[1.917,45.0],[4.5,82.0],[2.267,55.0],[4.65,90.0],[1.867,45.0],[4.167,83.0],[2.8,56.0],[4.333,89.0],[1.833,46.0],[4.383,82.0],[1.883,51.0],[4.933,86.0],[2.033,53.0],[3.733,79.0],[4.233,81.0],[2.233,60.0],[4.533,82.0],[4.817,77.0],[4.333,76.0],[1.983,59.0],[4.633,80.0],[2.017,49.0],[5.1,96.0],[1.8,53.0],[5.033,77.0],[4.0,77.0],[2.4,65.0],[4.6,81.0],[3.567,71.0],[4.0,70.0],[4.5,81.0],[4.083,93.0],[1.8,53.0],[3.967,89.0],[2.2,45.0],[4.15,86.0],[2.0,58.0],[3.833,78.0],[3.5,66.0],[4.583,76.0],[2.367,63.0],[5.0,88.0],[1.933,52.0],[4.617,93.0],[1.917,49.0],[2.083,57.0],[4.583,77.0],[3.333,68.0],[4.167,81.0],[4.333,81.0],[4.5,73.0],[2.417,50.0],[4.0,85.0],[4.167,74.0],[1.883,55.0],[4.583,77.0],[4.25,83.0],[3.767,83.0],[2.033,51.0],[4.433,78.0],[4.083,84.0],[1.833,46.0],[4.417,83.0],[2.183,55.0],[4.8,81.0],[1.833,57.0],[4.8,76.0],[4.1,84.0],[3.966,77.0],[4.233,81.0],[3.5,87.0],[4.366,77.0],[2.25,51.0],[4.667,78.0],[2.1,60.0],[4.35,82.0],[4.133,91.0],[1.867,53.0],[4.6,78.0],[1.783,46.0],[4.367,77.0],[3.85,84.0],[1.933,49.0],[4.5,83.0],[2.383,71.0],[4.7,80.0],[1.867,49.0],[3.833,75.0],[3.417,64.0],[4.233,76.0],[2.4,53.0],[4.8,94.0],[2.0,55.0],[4.15,76.0],[1.867,50.0],[4.267,82.0],[1.75,54.0],[4.483,75.0],[4.0,78.0],[4.117,79.0],[4.083,78.0],[4.267,78.0],[3.917,70.0],[4.55,79.0],[4.083,70.0],[2.417,54.0],[4.183,86.0],[2.217,50.0],[4.45,90.0],[1.883,54.0],[1.85,54.0],[4.283,77.0],[3.95,79.0],[2.333,64.0],[4.15,75.0],[2.35,47.0],[4.933,86.0],[2.9,63.0],[4.583,85.0],[3.833,82.0],[2.083,57.0],[4.367,82.0],[2.133,67.0],[4.35,74.0],[2.2,54.0],[4.45,83.0],[3.567,73.0],[4.5,73.0],[4.15,88.0],[3.817,80.0],[3.917,71.0],[4.45,83.0],[2.0,56.0],[4.283,79.0],[4.767,78.0],[4.533,84.0],[1.85,58.0],[4.25,83.0],[1.983,43.0],[2.25,60.0],[4.75,75.0],[4.117,81.0],[2.15,46.0],[4.417,90.0],[1.817,46.0],[4.467,74.0]],
  overallLine: {"x1":1.6,"y1":50.64,"x2":5.1,"y2":88.2},
  histBins: [{"lo":1.5,"hi":1.75,"mid":1.625,"count":4},{"lo":1.75,"hi":2.0,"mid":1.875,"count":47},{"lo":2.0,"hi":2.25,"mid":2.125,"count":26},{"lo":2.25,"hi":2.5,"mid":2.375,"count":15},{"lo":2.5,"hi":2.75,"mid":2.625,"count":2},{"lo":2.75,"hi":3.0,"mid":2.875,"count":3},{"lo":3.0,"hi":3.25,"mid":3.125,"count":1},{"lo":3.25,"hi":3.5,"mid":3.375,"count":6},{"lo":3.5,"hi":3.75,"mid":3.625,"count":11},{"lo":3.75,"hi":4.0,"mid":3.875,"count":19},{"lo":4.0,"hi":4.25,"mid":4.125,"count":35},{"lo":4.25,"hi":4.5,"mid":4.375,"count":38},{"lo":4.5,"hi":4.75,"mid":4.625,"count":41},{"lo":4.75,"hi":5.0,"mid":4.875,"count":20},{"lo":5.0,"hi":5.25,"mid":5.125,"count":4}],
  afterShort: [54.6,80.2,65.6],
  afterLong: [80.0,65.7,73.9],
  cyclePhases: [
    { start: 0.00, end: 0.42, tone: 'accent' },
    { start: 0.42, end: 0.80, tone: 'warm' },
    { start: 0.80, end: 0.90, tone: 'secondary' },
    { start: 0.90, end: 1.00, tone: 'accent' },
  ],
  irisStart: 2.48,
  irisDur: 0.30,
  duration: 2.80,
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

const irisU = easeInOut3(prog(time, C.irisStart, C.irisDur));
const maxIrisR = Math.hypot(width, height) * 0.72;
const moving = time < C.irisStart;

// Precompute real data coordinates once so every wall card reflects the exact dataset!
const scPtsSample = C.scatterPoints.filter((_, i) => i % 3 === 0);
const scMapX = (v) => 28 + ((v - 1.4) / 4.0) * 296;
const scMapY = (v) => 168 - ((v - 40) / 60) * 148;
const ol = C.overallLine;
const wallBandPoly = `${scMapX(ol.x1)},${scMapY(ol.y1 + 10)} ${scMapX(ol.x2)},${scMapY(ol.y2 + 10)} ${scMapX(ol.x2)},${scMapY(ol.y2 - 10)} ${scMapX(ol.x1)},${scMapY(ol.y1 - 10)}`;

const histMax = Math.max(1, ...C.histBins.map((b) => b.count));

// Exact data-driven pie geometry for Variant 2 (64.3% long cobalt / 35.7% short terracotta)
const pieCx = 248;
const pieCy = 96;
const pieR = 48;
const pShare = clamp(C.primaryShare, 0.05, 0.95);
const pa0 = -Math.PI / 2;
const pa1 = pa0 + pShare * Math.PI * 2;
const px0 = pieCx + Math.cos(pa0) * pieR;
const py0 = pieCy + Math.sin(pa0) * pieR;
const px1 = pieCx + Math.cos(pa1) * pieR;
const py1 = pieCy + Math.sin(pa1) * pieR;
const pieWedge1 = `M ${pieCx} ${pieCy} L ${px0} ${py0} A ${pieR} ${pieR} 0 ${pShare > 0.5 ? 1 : 0} 1 ${px1} ${py1} Z`;
const pieWedge2 = `M ${pieCx} ${pieCy} L ${px1} ${py1} A ${pieR} ${pieR} 0 ${pShare < 0.5 ? 1 : 0} 1 ${px0} ${py0} Z`;

// Exact data-driven alternating lines for Variant 4
const lnX = (idx) => 42 + (idx / 2) * 274;
const lnY = (v) => 166 - ((v - 48) / 40) * 136;
const shortPts = C.afterShort.map((v, i) => [lnX(i), lnY(v)]);
const longPts = C.afterLong.map((v, i) => [lnX(i), lnY(v)]);

// Exact data-driven cycle arcs for Variant 5
const makeWallArc = (cx, cy, r, frac0, frac1) => {
  const a0 = -Math.PI / 2 + frac0 * Math.PI * 2;
  const a1 = -Math.PI / 2 + frac1 * Math.PI * 2;
  const sx = cx + Math.cos(a0) * r;
  const sy = cy + Math.sin(a0) * r;
  const ex = cx + Math.cos(a1) * r;
  const ey = cy + Math.sin(a1) * r;
  const large = (a1 - a0) > Math.PI ? 1 : 0;
  return `M ${sx} ${sy} A ${r} ${r} 0 ${large} 1 ${ex} ${ey}`;
};

const renderMiniCard = (variant, idx) => {
  const title = C.plateTitles[variant % C.plateTitles.length];
  const isDarkNight = variant === 5 && idx === 24;
  const bg = isDarkNight ? mixHex(C.ink, C.accent, 0.25) : '#FFFFFF';
  const fg = isDarkNight ? mixHex(C.plateBg, '#FFFFFF', 0.72) : C.ink;
  return (
    <div key={idx} style={{
      width: 390, height: 245, background: bg,
      border: `1px solid ${rgba(C.ink, 0.11)}`,
      boxShadow: `0 6px 20px ${rgba(C.ink, 0.08)}`,
      padding: 14, boxSizing: 'border-box',
      display: 'flex', flexDirection: 'column', justifyContent: 'space-between',
    }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <span style={{ fontFamily: SANS, fontSize: 13, fontWeight: 700, color: fg }}>{title}</span>
        <span style={{ fontFamily: MONO, fontSize: 11, color: isDarkNight ? C.warmGlow : C.accent }}>
          {`FIG. 0${(idx % 8) + 1}`}
        </span>
      </div>
      <svg width={360} height={192} viewBox="0 0 360 192" style={{ display: 'block' }}>
        {variant === 0 ? (
          <g>
            <polygon points={wallBandPoly} fill={rgba(C.accent, 0.13)} />
            <line x1={28} y1={168} x2={326} y2={168} stroke={C.ink} style={{ strokeWidth: 1.2 }} />
            <line x1={28} y1={18} x2={28} y2={168} stroke={C.ink} style={{ strokeWidth: 1.2 }} />
            {scPtsSample.map((pt, k) => {
              const cx = scMapX(pt[0]);
              const cy = scMapY(pt[1]);
              if (pt[0] < 3.0) {
                return <circle key={k} cx={cx} cy={cy} r={3.2} fill={C.secondary} opacity={0.86} />;
              }
              return <rect key={k} x={cx - 2.8} y={cy - 2.8} width={5.6} height={5.6} fill={C.accent} opacity={0.86} />;
            })}
            <line x1={scMapX(ol.x1)} y1={scMapY(ol.y1)} x2={scMapX(ol.x2)} y2={scMapY(ol.y2)} stroke={C.accent} style={{ strokeWidth: 2.6 }} />
          </g>
        ) : null}

        {variant === 1 ? (
          <g>
            <line x1={26} y1={166} x2={334} y2={166} stroke={C.ink} style={{ strokeWidth: 1.2 }} />
            {C.histBins.map((b, i) => {
              const bh = (b.count / histMax) * 136;
              return (
                <rect key={i} x={32 + i * 20} y={166 - bh} width={14.5} height={bh} rx={1.5}
                  fill={b.mid < 3.0 ? C.secondary : C.accent} opacity={0.88} />
              );
            })}
          </g>
        ) : null}

        {variant === 2 ? (
          <g>
            {scPtsSample.slice(0, 26).map((pt, k) => {
              const sx = 24 + ((pt[0] - 1.4) / 4.0) * 145;
              const sy = 166 - ((pt[1] - 40) / 60) * 138;
              return <circle key={k} cx={sx} cy={sy} r={3.8} fill={mixHex(C.accent, '#FFFFFF', 0.76)} />;
            })}
            <circle cx={pieCx} cy={pieCy} r={56} fill="none" stroke={C.secondary} style={{ strokeWidth: 2.2 }} />
            <path d={pieWedge1} fill={C.accent} stroke="#FFFFFF" style={{ strokeWidth: 2.5 }} />
            <path d={pieWedge2} fill={C.secondary} stroke="#FFFFFF" style={{ strokeWidth: 2.5 }} />
          </g>
        ) : null}

        {variant === 3 ? (
          <g>
            <path d="M 164 114 C 162 84, 168 50, 178 22 C 186 44, 186 78, 174 114 Z" fill={mixHex(C.accent, '#FFFFFF', 0.42)} stroke={C.accent} style={{ strokeWidth: 1.4 }} />
            <path d="M 180 46 Q 214 38, 248 48 M 176 74 Q 212 68, 240 76" fill="none" stroke={mixHex(C.accent, '#FFFFFF', 0.35)} style={{ strokeWidth: 1.1 }} />
            <path d="M 96 122 Q 134 114, 164 114 L 162 138 C 142 142, 146 158, 166 156 L 164 166 C 148 172, 152 184, 180 184 C 208 184, 212 172, 194 166 L 186 144 C 204 142, 206 130, 184 132 L 176 114 Q 214 114, 260 124"
              fill="none" stroke={C.ink} style={{ strokeWidth: 1.4 }} />
            <circle cx={180} cy={180} r={8} fill={C.warmGlow} opacity={0.7} />
          </g>
        ) : null}

        {variant === 4 ? (
          <g>
            {[55, 70, 80].map((tk) => (
              <line key={tk} x1={32} y1={lnY(tk)} x2={328} y2={lnY(tk)} stroke={mixHex(C.ink, '#FFFFFF', 0.87)} style={{ strokeWidth: 1 }} />
            ))}
            <polyline points={shortPts.map((p) => `${p[0]},${p[1]}`).join(' ')} fill="none" stroke={C.secondary} style={{ strokeWidth: 3.0, strokeDasharray: '9 5' }} />
            <polyline points={longPts.map((p) => `${p[0]},${p[1]}`).join(' ')} fill="none" stroke={C.accent} style={{ strokeWidth: 3.0, strokeDasharray: '3 5' }} />
            {shortPts.map(([x, y], i) => (
              <rect key={`sq${i}`} x={x - 5.5} y={y - 5.5} width={11} height={11} fill={C.secondary} stroke="#FFFFFF" style={{ strokeWidth: 1 }} />
            ))}
            {longPts.map(([x, y], i) => (
              <polygon key={`tr${i}`} points={`${x},${y - 7} ${x + 7},${y + 6} ${x - 7},${y + 6}`} fill={C.accent} stroke="#FFFFFF" style={{ strokeWidth: 1 }} />
            ))}
          </g>
        ) : null}

        {variant === 5 ? (
          <g>
            {C.cyclePhases.map((p, pi) => {
              const col = p.tone === 'secondary' ? C.secondary : p.tone === 'warm' ? C.warmGlow : (isDarkNight ? mixHex(C.accent, '#FFFFFF', 0.35) : C.accent);
              return (
                <path key={pi} d={makeWallArc(238, 96, 66, p.start + 0.015, p.end - 0.015)} fill="none"
                  stroke={col} style={{ strokeWidth: 4.5, strokeLinecap: 'round' }} />
              );
            })}
            <circle cx={238} cy={96} r={34} fill="none" stroke={mixHex(fg, bg, 0.55)} style={{ strokeWidth: 1.2 }} />
            <path d="M 238 118 L 238 74" stroke={isDarkNight ? C.warmGlow : C.accent} style={{ strokeWidth: 3.2, strokeLinecap: 'round' }} />
            <circle cx={238} cy={120} r={9} fill={C.warmGlow} opacity={0.75} />
            <rect x={24} y={48} width={96} height={9} rx={2} fill={fg} opacity={0.85} />
            <rect x={24} y={66} width={76} height={9} rx={2} fill={isDarkNight ? C.warmGlow : C.accent} />
            <rect x={24} y={108} width={84} height={14} rx={2} fill={fg} />
            <rect x={24} y={130} width={64} height={6} rx={2} fill={C.secondary} />
          </g>
        ) : null}
      </svg>
    </div>
  );
};

const renderWall = (t) => {
  const pullU = easeInOut3(prog(t, 0.00, 2.25));
  const scale = (isPortrait ? 0.92 : 1.38) - (isPortrait ? 0.44 : 0.72) * pullU;
  const rot = -7.8 * pullU;
  const panX = -165 * pullU;
  const panY = -58 * pullU;
  const cols = 6;
  const rows = 5;
  const gap = 18;
  const cardW = 390;
  const cardH = 245;
  const gridW = cols * cardW + (cols - 1) * gap;
  const gridH = rows * cardH + (rows - 1) * gap;

  const cards = [];
  for (let r = 0; r < rows; r++) {
    for (let c = 0; c < cols; c++) {
      const idx = r * cols + c;
      const variant = (r * 2 + c + (r === 2 && c === 2 ? 0 : 1)) % 6;
      cards.push(renderMiniCard(variant, idx));
    }
  }

  return (
    <div style={{ position: 'absolute', inset: 0, background: C.plateBg, overflow: 'hidden' }}>
      <div style={{
        position: 'absolute',
        left: width / 2 - gridW / 2,
        top: height / 2 - gridH / 2,
        width: gridW,
        height: gridH,
        display: 'grid',
        gridTemplateColumns: `repeat(${cols}, ${cardW}px)`,
        gap: `${gap}px`,
        transform: `translate(${panX}px, ${panY}px) rotate(${rot}deg) scale(${scale})`,
        transformOrigin: 'center center',
      }}>
        {cards}
      </div>
    </div>
  );
};

return (
  <div style={{ position: 'relative', width, height, background: C.plateBg, overflow: 'hidden' }}>
    <MotionBlur time={time} fps={fps || 30} samples={moving ? 22 : 1} shutter={moving ? 95 : 0} render={renderWall} />

    {irisU > 0.002 ? (
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}
        style={{ position: 'absolute', inset: 0, pointerEvents: 'none' }}>
        <circle cx={width / 2} cy={height / 2} r={maxIrisR * irisU}
          fill={C.paper} stroke={mixHex(C.accent, C.paper, 0.35)} style={{ strokeWidth: 1.8 }} />
      </svg>
    ) : null}
  </div>
);
}
