// size: 1440x1080 (works at 4:3 and 9:16)
// Visual essay: opening question on textured off-white paper.
// Scribble flash -> accent/gold 1-frame hits -> giant dashed-construction-line words -> pixel-block smear collapse
// -> dead-center tight lowercase words landing on voice onsets (pinned left-to-right so earlier words stay still)
// -> cursive pen scribble + hand-drawn oval locked directly onto the stressed word
// -> 1-frame accent waveform burst -> sharp 4-pointed star sweeping in from the left edge to turn day into night
// with floating pixel objects and white-to-accent spotlight collapse.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
export default function Graphic({ time, frame, fps, width, height }) {
const CONFIG = {
  font: 'Inter Tight',
  paper: '#dad7db',
  paperEdge: '#bcb6bc',
  ink: '#2b1e16',
  dashColor: '#7d6356',
  dark: '#151216',
  accent: '#e02712',
  flashGold: '#d6a318',
  starAccent: '#125a9c',
  starGlow: '#42f0ff',
  heroWord: 'why',
  heroNext: 'do we',
  // Each word arrives on its spoken time (seconds from clip start) through a brief pixel-block smear
  words: [
    { text: 'why', at: 0.03 },
    { text: 'do', at: 0.30 },
    { text: 'we', at: 0.41 },
    { text: 'remember', at: 0.55 },
    { text: 'songs', at: 0.91, circle: true, spotlight: true },
    { text: 'from', at: 1.27 },
    { text: 'years', at: 1.47 },
    { text: 'ago,', at: 1.71 },
    { text: 'yet', at: 1.99 },
    { text: 'forget', at: 2.18 },
    { text: "yesterday's", at: 2.54 },
    { text: 'lecture?', at: 3.07 },
  ],
  // Beats (seconds)
  smearStart: 0.54,
  smearEnd: 0.75,
  scribbleStart: 0.78,
  scribbleEnd: 1.32,
  circleStart: 1.33,
  circleEnd: 1.66,
  accentFlashAt: 2.00,
  starStart: 2.06,
  spotlightStart: 3.45,
  collapseAt: 3.70,
  collapseEnd: 3.88,
  // 4 floating mini pixel sprites during the star sweep (names from CONFIG.sprites or inline { pal, rows })
  floatSprites: ['book', 'vinyl', 'heart', 'cassette'],
  // Pixel sprites in palette-and-grid format ('.' = transparent, 'K' = dark contour)
  sprites: {
    book: {
      pal: { K: '#151218', R: '#c8241d', D: '#8c1714', P: '#efe9df', S: '#c9c0b1', G: '#eab928' },
      rows: [
        '....KKKKKKKK....',
        '..KKRRRRRRRRKK..',
        '.KRRRRRRRRRRRDK.',
        '.KRGGRRRRRRRRDK.',
        'KRRRRRRRRRRRRDDK',
        'KDDDDDDDDDDDDPPK',
        'KDDDDDDDDDDDPPPK',
        'KDDDDDDDDDDPSSPK',
        '.KKKKKKKKKKSSSK.',
        '..........KKKK..',
      ],
    },
    vinyl: {
      pal: { K: '#141218', G: '#2c2b33', H: '#4f4e5a', R: '#e02712', W: '#f4ece8' },
      rows: [
        '....KKKKKK....',
        '..KKGGGGGGKK..',
        '.KGGHGGGGGGGK.',
        '.KGHGGGGGGGGK.',
        'KGGGGKRRKGGGGK',
        'KGGGRRWRRGGGGK',
        'KGGGGKRRKGGGGK',
        '.KGGGGGGGGHGK.',
        '.KGGGGGGGHGGK.',
        '..KKGGGGGGKK..',
        '....KKKKKK....',
      ],
    },
    heart: {
      pal: { K: '#151218', R: '#d91f18', H: '#ff6e66', D: '#961210' },
      rows: [
        '..KKKK..KKKK..',
        '.KRRRRKKRRRRK.',
        'KRHHRRRRRRRRDK',
        'KRHRRRRRRRRRDK',
        'KRRRRRRRRRRDDK',
        '.KRRRRRRRRDDK.',
        '..KRRRRRRDDK..',
        '...KRRRRDDK...',
        '....KRRDDK....',
        '.....KDDK.....',
        '......KK......',
      ],
    },
    cassette: {
      pal: { K: '#141218', B: '#34323b', L: '#e9e4dc', R: '#e02712', W: '#ffffff', G: '#87838f' },
      rows: [
        '.KKKKKKKKKKKKKK.',
        'KBBBBBBBBBBBBBBK',
        'KBLLLLLLLLLLLLBK',
        'KBRRRRRRRRRRRRBK',
        'KBLKKBLLLLKKBLBK',
        'KBLKWKBBBBKWKLBK',
        'KBLKKBLLLLKKBLBK',
        'KBBBBGGGGGGGBBBK',
        'KBBBGGGGGGGGGBBK',
        '.KKKKKKKKKKKKKK.',
      ],
    },
  },
};

const C = CONFIG;
const F = typeof frame === 'number' ? frame : Math.round(time * (fps || 24));
const isPortrait = height > width;
const u = Math.min(width, height) / 1080;
const cx = width / 2;
const cy = height / 2;
const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
const eo3 = (x) => 1 - Math.pow(1 - clamp(x), 3);
const eio = (x) => { const t = clamp(x); return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2; };
const eo5 = (x) => 1 - Math.pow(1 - clamp(x), 5);
const A = { position: 'absolute' };

const parseHex = (hex) => {
  const h = (hex || '#000000').replace('#', '');
  const full = h.length === 3 ? h.split('').map((c) => c + c).join('') : h;
  return [parseInt(full.slice(0, 2), 16), parseInt(full.slice(2, 4), 16), parseInt(full.slice(4, 6), 16)];
};
const mixHex = (a, b, t) => {
  const [r1, g1, b1] = parseHex(a);
  const [r2, g2, b2] = parseHex(b);
  const r = Math.round(r1 + (r2 - r1) * t);
  const g = Math.round(g1 + (g2 - g1) * t);
  const bl = Math.round(b1 + (b2 - b1) * t);
  return `#${((1 << 24) + (r << 16) + (g << 8) + bl).toString(16).slice(1)}`;
};
const withAlpha = (hex, a) => {
  const [r, g, b] = parseHex(hex);
  return `rgba(${r},${g},${b},${clamp(a).toFixed(3)})`;
};

const renderSprite = (entry, size) => {
  const sp = typeof entry === 'string' ? (C.sprites && C.sprites[entry]) : entry;
  if (!sp) return null;
  const rows = sp.rows;
  const h = rows.length;
  const w = rows[0].length;
  const rects = [];
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const fill = sp.pal[rows[y][x]];
      if (fill) rects.push(<rect key={`${x}-${y}`} x={x} y={y} width={1.04} height={1.04} fill={fill} />);
    }
  }
  return (
    <svg width={size} height={(size * h) / w} viewBox={`0 0 ${w} ${h}`} style={{ display: 'block', shapeRendering: 'crispEdges' }}>
      {rects}
    </svg>
  );
};

const grainBg = 'radial-gradient(ellipse at 50% 48%, rgba(255,255,255,0.24) 0%, rgba(185,178,186,0.08) 55%, rgba(95,88,96,0.28) 100%)';
const flashAccent = mixHex(C.accent, '#000000', 0.04);

// Frame 0: bold energetic marker scribble of hero word (custom strokes for WHY, dynamic rough sketch for any other heroWord)
if (F === 0) {
  const label = C.heroWord.toUpperCase();
  const sketchSize = Math.min(330, Math.round(1150 / Math.max(3, label.length * 0.62)));
  return (
    <div style={{ ...A, inset: 0, background: C.paper, overflow: 'hidden' }}>
      <div style={{ ...A, inset: 0, background: grainBg }} />
      <svg width={width} height={height} viewBox="0 0 1440 1080" style={{ ...A, inset: 0, width: '100%', height: '100%' }}>
        {label === 'WHY' ? (
          <g transform="translate(720 540) rotate(-4) scale(1.42)">
            <path d="M -215 -145 L -185 155 L -120 -35 L -65 140 L -15 -135" fill="none" stroke={C.ink} style={{ strokeWidth: 22, strokeLinecap: 'round', strokeLinejoin: 'round' }} />
            <path d="M -204 -118 L -168 168 L -114 -8 L -56 150 L -8 -122" fill="none" stroke={C.ink} style={{ strokeWidth: 9, strokeLinecap: 'round', strokeLinejoin: 'round', opacity: 0.72 }} />
            <path d="M 14 -138 L 8 148 M 12 4 L 116 -18 M 122 -132 L 108 145" fill="none" stroke={C.ink} style={{ strokeWidth: 20, strokeLinecap: 'round' }} />
            <path d="M 155 -132 L 202 14 L 265 -142 M 202 14 L 184 156" fill="none" stroke={C.ink} style={{ strokeWidth: 20, strokeLinecap: 'round', strokeLinejoin: 'round' }} />
            <path d="M -235 12 L 270 -14" fill="none" stroke={C.dashColor} style={{ strokeWidth: 4, opacity: 0.58 }} />
          </g>
        ) : (
          <g transform="translate(720 540) rotate(-4)">
            <text x={0} y={Math.round(sketchSize * 0.29)} fill="none" stroke={C.ink} style={{ fontFamily: `${C.font}, Inter, sans-serif`, fontWeight: 800, fontSize: sketchSize, textAnchor: 'middle', letterSpacing: '-0.06em', strokeWidth: Math.max(8, Math.round(sketchSize * 0.048)), strokeLinejoin: 'round' }}>{label}</text>
            <text x={8} y={Math.round(sketchSize * 0.31)} fill={C.ink} style={{ fontFamily: `${C.font}, Inter, sans-serif`, fontWeight: 800, fontSize: sketchSize, textAnchor: 'middle', letterSpacing: '-0.06em', opacity: 0.88 }}>{label}</text>
            <path d="M -340 16 L 350 -22 M -290 124 L 310 92" fill="none" stroke={C.dashColor} style={{ strokeWidth: 5, strokeLinecap: 'round', opacity: 0.6 }} />
          </g>
        )}
      </svg>
    </div>
  );
}

// Frame 1: 1-frame accent flash with tall stretched hero word
if (F === 1) {
  const f1Size = Math.min(360, Math.round(1800 / Math.max(3, C.heroWord.length))) * u;
  return (
    <div style={{ ...A, inset: 0, background: flashAccent, overflow: 'hidden', display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
      <div style={{
        fontFamily: `${C.font}, Inter, sans-serif`, fontWeight: 800,
        fontSize: f1Size, color: '#141114', letterSpacing: '-0.08em', lineHeight: 0.8,
        transform: 'scaleX(0.46) scaleY(3.15)', whiteSpace: 'nowrap',
      }}>{C.heroWord}</div>
    </div>
  );
}

// Frame 2: 1-frame gold flash with dashed baseline
if (F === 2) {
  const f2Size = Math.min(255, Math.round(1350 / Math.max(3, C.heroWord.length * 0.60))) * u;
  return (
    <div style={{ ...A, inset: 0, background: C.flashGold, overflow: 'hidden', display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
      <div style={{
        fontFamily: `${C.font}, Inter, sans-serif`, fontWeight: 700,
        fontSize: f2Size, color: C.ink, letterSpacing: '-0.06em', whiteSpace: 'nowrap',
      }}>{C.heroWord}</div>
      <svg width={width} height={height} style={{ ...A, inset: 0 }}>
        <line x1={0} x2={width} y1={height * 0.84} y2={height * 0.84} stroke={C.ink} style={{ strokeWidth: 6 * u, strokeDasharray: `${26 * u} ${22 * u}` }} />
      </svg>
    </div>
  );
}

// Frames 3..12 (0.125s - smearStart): Giant hero word DEAD CENTER between horizontal dashed construction lines, sliding left as next words arrive
if (time < C.smearStart) {
  const slideStart = C.smearStart * (0.19 / 0.54);
  const slideDur = Math.max(0.10, C.smearStart * (0.31 / 0.54));
  const slideP = eio((time - slideStart) / slideDur);
  const baseHero = isPortrait ? 200 : 272;
  const heroSize = Math.min(baseHero, Math.round((isPortrait ? 860 : 1220) / Math.max(3, C.heroWord.length * 0.56))) * u;
  const topLineY = cy - heroSize * 0.42;
  const botLineY = cy + heroSize * 0.32;
  const showNext = time >= C.smearStart * (0.21 / 0.54);
  const panX = -slideP * (isPortrait ? 520 : 680) * u;
  return (
    <div style={{ ...A, inset: 0, background: C.paper, overflow: 'hidden' }}>
      <div style={{ ...A, inset: 0, background: grainBg }} />
      <svg width={width} height={height} style={{ ...A, inset: 0 }}>
        <line x1={0} x2={width} y1={topLineY} y2={topLineY} stroke={C.dashColor} style={{ strokeWidth: 3 * u, strokeDasharray: `${22 * u} ${20 * u}` }} />
        <line x1={0} x2={width} y1={botLineY} y2={botLineY} stroke={C.dashColor} style={{ strokeWidth: 3 * u, strokeDasharray: `${22 * u} ${20 * u}` }} />
        {F === 6 ? <path d={`M ${width * 0.02} ${botLineY + 18 * u} L ${width * 0.55} ${botLineY - 24 * u}`} fill="none" stroke={C.ink} style={{ strokeWidth: 6 * u }} /> : null}
        {F === 7 ? <rect x={cx - 190 * u} y={topLineY - 12 * u} width={380 * u} height={botLineY - topLineY + 24 * u} fill="none" stroke={C.ink} style={{ strokeWidth: 10 * u }} /> : null}
        {F >= 8 && F <= 9 ? (
          <g>
            <rect x={cx - 180 * u + (F - 8) * 140 * u} y={topLineY - 6 * u} width={(F === 8 ? 520 : 240) * u} height={botLineY - topLineY + 12 * u} fill="#181416" />
            <path d={`M ${cx - 190 * u} ${botLineY + 24 * u} L ${cx + 260 * u} ${botLineY - 12 * u}`} fill="none" stroke={C.ink} style={{ strokeWidth: 5 * u }} />
          </g>
        ) : null}
      </svg>
      <div style={{
        ...A, left: cx + panX, top: cy,
        transform: 'translate(-50%, -50%)',
        fontFamily: `${C.font}, Inter, sans-serif`, fontWeight: 700,
        fontSize: heroSize, color: C.ink, letterSpacing: '-0.06em', whiteSpace: 'nowrap',
      }}>
        <span>{C.heroWord}</span>
        {showNext ? (
          <span style={{ position: 'absolute', left: '100%', top: 0, marginLeft: 42 * u }}>{C.heroNext}</span>
        ) : null}
      </div>
    </div>
  );
}

// Pixel-block smear / morse collapse dead center
if (time < C.smearEnd) {
  const p = clamp((time - C.smearStart) / Math.max(0.05, C.smearEnd - C.smearStart));
  const blockH = (18 - 9 * p) * u;
  const segs = [
    { x: -300, w: 36 }, { x: -242, w: 72 }, { x: -152, w: 22 }, { x: -108, w: 54 },
    { x: -34, w: 18 }, { x: 4, w: 88 }, { x: 112, w: 24 }, { x: 158, w: 46 }, { x: 228, w: 18 },
  ];
  const jitter = (i) => ((F * 7 + i * 13) % 5 - 2) * 3 * u;
  return (
    <div style={{ ...A, inset: 0, background: C.paper, overflow: 'hidden' }}>
      <div style={{ ...A, inset: 0, background: grainBg }} />
      <svg width={width} height={height} style={{ ...A, inset: 0 }}>
        {segs.map((s, i) => (
          <rect
            key={i}
            x={cx + s.x * u * (1.05 - 0.22 * p) + jitter(i)}
            y={cy - blockH / 2 + ((i % 2 === 0 ? -1 : 1) * (1 - p) * 6 * u)}
            width={Math.max(8 * u, s.w * u * (1.15 - 0.35 * p))}
            height={blockH}
            fill={C.ink}
            style={{ opacity: 0.85 }}
          />
        ))}
        {[0, 1, 2, 3].map((k) => (
          <rect key={`v-${k}`} x={cx + 285 * u} y={cy - 44 * u + k * 24 * u} width={14 * u} height={12 * u} fill={C.ink} style={{ opacity: 0.78 }} />
        ))}
      </svg>
    </div>
  );
}

// 1-frame accent waveform flash at accentFlashAt
const bodySize = (isPortrait ? 70 : 41) * u;
if (Math.abs(time - C.accentFlashAt) < 0.025) {
  return (
    <div style={{ ...A, inset: 0, background: flashAccent, overflow: 'hidden' }}>
      <svg width={width} height={height} style={{ ...A, inset: 0 }}>
        <path
          d={`M ${width * 0.66} ${cy - 340 * u} L ${width * 0.76} ${cy - 210 * u} L ${width * 0.68} ${cy - 120 * u} L ${width * 0.84} ${cy - 40 * u} L ${width * 0.63} ${cy + 40 * u} L ${width * 0.82} ${cy + 140 * u} L ${width * 0.68} ${cy + 230 * u} L ${width * 0.75} ${cy + 340 * u}`}
          fill="none" stroke="#fff6eb" style={{ strokeWidth: 7 * u, strokeLinecap: 'round', strokeLinejoin: 'round' }}
        />
        <line x1={width * 0.81} x2={width * 0.81} y1={0} y2={height} stroke={mixHex(C.flashGold, '#ffffff', 0.22)} style={{ strokeWidth: 16 * u, opacity: 0.88 }} />
        <line x1={width * 0.81} x2={width * 0.81} y1={0} y2={height} stroke="#141114" style={{ strokeWidth: 4 * u }} />
      </svg>
      <div style={{ ...A, inset: 0, display: 'flex', alignItems: 'center', justifyContent: 'center', padding: `0 ${width * (isPortrait ? 0.10 : 0.045)}px` }}>
        <div style={{
          fontFamily: `${C.font}, Inter, sans-serif`, fontWeight: 700,
          fontSize: bodySize, color: '#1b110d', letterSpacing: '-0.055em', lineHeight: 1.24,
          display: 'flex', flexWrap: 'wrap', justifyContent: 'center', columnGap: `${bodySize * 0.24}px`, rowGap: `${bodySize * 0.12}px`,
        }}>
          {C.words.map((w, idx) => (
            <span key={idx} style={{ visibility: time >= w.at ? 'visible' : 'hidden' }}>{w.text}</span>
          ))}
        </div>
      </div>
    </div>
  );
}

// Main sentence phase: quiet paper -> expressive cursive scribble + oval locked to stressed word -> star sweeps day into night
const nightP = eo3(clamp((time - C.starStart) / 0.65));
const deepNightP = eio(clamp((time - (C.starStart + 0.59)) / 0.90));
const collapseP = eio(clamp((time - C.collapseAt) / Math.max(0.05, C.collapseEnd - C.collapseAt)));
const finalFade = clamp((time - (C.collapseEnd - 0.12)) / 0.12);

// Star sweeps in from left edge; tucked left & compact in portrait so it never covers the text
const starIn = eo3(clamp((time - C.starStart) / 0.42));
const starX = isPortrait
  ? -width * 0.19 + starIn * width * 0.12 - collapseP * width * 0.05
  : -width * 0.15 + starIn * width * 0.14 - collapseP * width * 0.05;
const starR = (isPortrait ? 330 : 520) * u * (0.45 + 0.55 * starIn) * (1 - 0.25 * collapseP);
const starInner = starR * 0.17;
const starPath = [
  `M ${starX} ${cy - starR * 1.15}`,
  `Q ${starX + starInner * 0.55} ${cy - starInner * 0.55} ${starX + starR * 0.80} ${cy}`,
  `Q ${starX + starInner * 0.55} ${cy + starInner * 0.55} ${starX} ${cy + starR * 1.15}`,
  `Q ${starX - starInner * 0.55} ${cy + starInner * 0.55} ${starX - starR * 0.80} ${cy}`,
  `Q ${starX - starInner * 0.55} ${cy - starInner * 0.55} ${starX} ${cy - starR * 1.15} Z`,
].join(' ');

const starMidGlow = mixHex(C.starGlow, C.starAccent, 0.35);
const starDeepFill = mixHex(C.starAccent, '#000000', 0.32);
const collapseFill = mixHex(C.accent, '#000000', 0.30);
const collapseGlowHex = mixHex(C.accent, '#ffffff', 0.08);
const collapseMidHex = mixHex(C.accent, '#000000', 0.28);

const starGlowCol = collapseP > 0.15 ? C.accent : deepNightP > 0.4 ? starMidGlow : C.starGlow;
const starFillCol = collapseP > 0.2 ? collapseFill : deepNightP > 0.4 ? starDeepFill : C.starAccent;

// Wide paper spotlight on the right half while edges go near-black
const spotCenterX = cx + (isPortrait ? 0 : 195 * u) * (1 - collapseP) - collapseP * 240 * u;
const spotRadius = (0.96 - 0.22 * deepNightP - 0.44 * collapseP) * Math.max(width, height) * 0.68;

// Expressive cursive pen scribble and hand-drawn oval circle
const scribP = clamp((time - C.scribbleStart) / Math.max(0.05, C.scribbleEnd - C.scribbleStart));
const scribVis = time >= C.scribbleStart && time <= C.scribbleEnd + 0.08;
const circP = clamp((time - C.circleStart) / Math.max(0.05, C.circleEnd - C.circleStart));
const circVis = time >= C.circleStart && time <= C.circleEnd + 0.08;

// Floating pixel sprites in the bright right halo (timed directly from CONFIG.starStart & CONFIG.spotlightStart)
const floatStart = C.starStart + 0.04;
const floatEnd = Math.max(floatStart + 0.30, C.spotlightStart - 0.11);
const floatVis = time >= floatStart && time <= floatEnd;
const floatFade = clamp((time - floatStart) / 0.16) * (1 - clamp((time - (floatEnd - 0.22)) / 0.20));
const floatPos = [
  { x: 0.54, y: 0.32, s: 66, rot: -10 },
  { x: 0.72, y: 0.30, s: 74, rot: 12 },
  { x: 0.66, y: 0.63, s: 70, rot: -6 },
  { x: 0.76, y: 0.79, s: 64, rot: 8 },
];

const highlightWhite = time >= C.spotlightStart;

return (
  <div style={{ ...A, inset: 0, background: C.paper, overflow: 'hidden' }}>
    <div style={{ ...A, inset: 0, background: grainBg }} />

    {/* Dramatic day-to-night radial darkness vignette closing in around the right-centered paper spotlight */}
    {time >= C.starStart ? (
      <div style={{
        ...A, inset: 0,
        background: collapseP > 0.12
          ? `radial-gradient(circle at ${spotCenterX}px ${cy}px, ${withAlpha(collapseGlowHex, 0.88)} 0%, ${withAlpha(collapseMidHex, 0.70)} ${Math.max(40, spotRadius * 0.58)}px, ${C.dark} ${Math.max(95, spotRadius * 1.15)}px)`
          : `radial-gradient(circle at ${spotCenterX}px ${cy}px, rgba(255,253,255,${0.22 * nightP}) 0%, rgba(21,18,22,0) ${spotRadius * 0.34}px, rgba(21,18,22,${0.48 * nightP}) ${spotRadius * 0.68}px, rgba(21,18,22,${0.95 * nightP}) ${spotRadius * 1.04}px, ${C.dark} 100%)`,
      }} />
    ) : null}

    {/* Floating mini pixel objects in the lit paper halo */}
    {floatVis ? (
      <div style={{ ...A, inset: 0, opacity: floatFade }}>
        {C.floatSprites.map((spEntry, idx) => {
          const fp = floatPos[idx % floatPos.length];
          const dt = time - floatStart;
          const bx = fp.x * width + Math.sin(dt * 2.2 + idx * 1.7) * 14 * u;
          const by = fp.y * height + Math.cos(dt * 1.9 + idx * 2.1) * 12 * u;
          const sc = 0.78 + 0.22 * eo3(clamp(dt / 0.25));
          const blurPx = dt < 0.14 ? (1 - dt / 0.14) * 10 : 0;
          return (
            <div key={typeof spEntry === 'string' ? `${spEntry}-${idx}` : `sp-${idx}`} style={{
              ...A, left: bx, top: by,
              transform: `translate(-50%, -50%) rotate(${fp.rot + Math.sin(dt * 1.5 + idx) * 5}deg) scale(${sc})`,
              filter: blurPx > 0.2 ? `blur(${blurPx.toFixed(1)}px)` : 'none',
            }}>
              {renderSprite(spEntry, fp.s * u)}
            </div>
          );
        })}
      </div>
    ) : null}

    {/* Expressive cursive pen scribble + blurred upper-right echo + razor-sharp 4-pointed light star */}
    <svg width={width} height={height} style={{ ...A, inset: 0 }}>
      <defs>
        <filter id="scribBlur" x="-30%" y="-30%" width="160%" height="160%">
          <feGaussianBlur stdDeviation="11" />
        </filter>
        <filter id="starHalo" x="-40%" y="-40%" width="180%" height="180%">
          <feGaussianBlur stdDeviation="14" result="b" />
          <feMerge>
            <feMergeNode in="b" />
            <feMergeNode in="SourceGraphic" />
          </feMerge>
        </filter>
      </defs>

      {scribVis ? (
        <g>
          <path
            d={`M ${cx + 120 * u} ${cy - 180 * u} C ${cx + 210 * u} ${cy - 360 * u}, ${cx + 260 * u} ${cy - 160 * u}, ${cx + 340 * u} ${cy - 310 * u} C ${cx + 420 * u} ${cy - 410 * u}, ${cx + 455 * u} ${cy - 190 * u}, ${cx + 590 * u} ${cy - 330 * u}`}
            fill="none" stroke={C.ink} filter="url(#scribBlur)"
            pathLength={100}
            style={{
              strokeWidth: 20 * u, strokeLinecap: 'round', opacity: 0.22 * (1 - clamp((scribP - 0.72) / 0.28)),
              strokeDasharray: '100', strokeDashoffset: `${100 * (1 - eo3(scribP * 1.35))}`,
            }}
          />
          <path
            d={`M ${cx - 560 * u} ${cy + 165 * u} C ${cx - 610 * u} ${cy + 270 * u}, ${cx - 530 * u} ${cy + 280 * u}, ${cx - 460 * u} ${cy + 150 * u} C ${cx - 410 * u} ${cy + 55 * u}, ${cx - 440 * u} ${cy + 240 * u}, ${cx - 385 * u} ${cy + 190 * u} C ${cx - 335 * u} ${cy + 145 * u}, ${cx - 310 * u} ${cy + 225 * u}, ${cx - 265 * u} ${cy + 110 * u} C ${cx - 220 * u} ${cy + 5 * u}, ${cx - 290 * u} ${cy + 320 * u}, ${cx - 210 * u} ${cy + 145 * u} C ${cx - 160 * u} ${cy + 35 * u}, ${cx - 175 * u} ${cy + 270 * u}, ${cx - 120 * u} ${cy + 170 * u}`}
            fill="none" stroke={C.ink}
            pathLength={100}
            style={{
              strokeWidth: 2.8 * u, strokeLinecap: 'round', opacity: 0.85 * (1 - clamp((scribP - 0.78) / 0.22)),
              strokeDasharray: '100', strokeDashoffset: `${100 * (1 - eo3(scribP * 1.25))}`,
            }}
          />
        </g>
      ) : null}

      {/* Sharp 4-pointed star sweeping in from left edge */}
      {time >= C.starStart ? (
        <g>
          <path d={starPath} fill={starGlowCol} filter="url(#starHalo)" style={{ opacity: 0.94 }} />
          <path d={starPath} fill={starFillCol} stroke={starGlowCol} style={{ strokeWidth: 5 * u }} />
        </g>
      ) : null}
    </svg>

    {/* Dead-center tight lowercase sentence — ALL words reserve layout so earlier words NEVER jump sideways */}
    <div style={{
      ...A, inset: 0, display: 'flex', alignItems: 'center', justifyContent: 'center',
      padding: `0 ${width * (isPortrait ? 0.10 : 0.04)}px`,
    }}>
      <div style={{
        fontFamily: `${C.font}, Inter, sans-serif`, fontWeight: 700,
        fontSize: bodySize, letterSpacing: '-0.055em', lineHeight: 1.24,
        textAlign: 'center', maxWidth: width * (isPortrait ? 0.80 : 0.92),
        display: 'flex', flexWrap: 'wrap', justifyContent: 'center', columnGap: `${bodySize * 0.23}px`, rowGap: `${bodySize * 0.12}px`,
      }}>
        {C.words.map((w, idx) => {
          const visible = time >= w.at;
          if (!visible) {
            return <span key={`${w.text}-${idx}`} style={{ visibility: 'hidden', display: 'inline-block' }}>{w.text}</span>;
          }
          const dt = time - w.at;
          const arrive = eo5(clamp(dt / 0.11));
          const smearing = dt < 0.095;
          const smearBlur = smearing ? (1 - dt / 0.095) * 8 * u : 0;
          const isSpotWord = highlightWhite && w.spotlight;
          const dimRest = highlightWhite && !w.spotlight ? Math.max(0.22, 1 - collapseP * 0.78) : 1;
          return (
            <span key={`${w.text}-${idx}`} style={{
              position: 'relative', display: 'inline-block',
              color: isSpotWord ? '#fff8f0' : C.ink,
              textShadow: isSpotWord ? '0 0 14px rgba(255,220,185,0.8)' : 'none',
              opacity: (0.25 + 0.75 * arrive) * dimRest,
              transform: `scaleX(${1 + (1 - arrive) * 0.28}) translateY(${(1 - arrive) * 4 * u}px)`,
              filter: smearBlur > 0.3 ? `blur(${smearBlur.toFixed(1)}px)` : 'none',
            }}>
              {w.text}
              {dt < 0.065 ? (
                <span style={{
                  position: 'absolute', left: '-6%', right: '-6%', top: '32%', height: '36%',
                  background: C.ink, opacity: (1 - dt / 0.065) * 0.72,
                }} />
              ) : null}
              {w.circle && circVis ? (
                <svg viewBox="0 0 180 96" style={{
                  position: 'absolute', left: '-22%', top: '-38%', width: '144%', height: '176%',
                  overflow: 'visible', pointerEvents: 'none',
                }}>
                  <path
                    d="M 16 42 C 26 8, 152 6, 168 44 C 178 78, 34 88, 12 58 C -2 38, 18 14, 52 16"
                    fill="none" stroke={C.ink} pathLength={100}
                    style={{
                      strokeWidth: 4.5, strokeLinecap: 'round',
                      opacity: 1 - clamp((circP - 0.80) / 0.20),
                      strokeDasharray: '100', strokeDashoffset: `${100 * (1 - eo3(circP * 1.45))}`,
                    }}
                  />
                  {circP > 0.58 ? (
                    <path
                      d="M 48 6 Q -90 -4 -220 8"
                      fill="none" stroke={C.ink} pathLength={100}
                      style={{
                        strokeWidth: 3.5, strokeLinecap: 'round',
                        opacity: 0.85 * (1 - clamp((circP - 0.80) / 0.20)),
                        strokeDasharray: '100', strokeDashoffset: `${100 * (1 - eo3((circP - 0.58) / 0.35))}`,
                      }}
                    />
                  ) : null}
                </svg>
              ) : null}
            </span>
          );
        })}
      </div>
    </div>

    {/* Clean fade to near-black dark stock on final frames (never exposes paper underneath) */}
    {finalFade > 0.005 ? (
      <div style={{ ...A, inset: 0, background: C.dark, opacity: finalFade, pointerEvents: 'none' }} />
    ) : null}
  </div>
);
}
