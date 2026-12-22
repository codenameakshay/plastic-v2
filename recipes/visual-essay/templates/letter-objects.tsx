// size: 1440x1080 (works at 4:3 and 9:16)
// Visual essay: final word spelled out letter by letter across 4 rapid beats,
// with one thick-outlined pixel-art object standing in the center per letter,
// alternating paper / near-black / flat accent / near-black surfaces and growing radial halos.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
export default function Graphic({ time, frame, fps, width, height }) {
const CONFIG = {
  word: 'ECHO', // resolving word (4 letters default; adapts cleanly to shorter or longer words)
  font: 'Inter Tight',
  paper: '#dad7db',
  dark: '#151216',
  accent: '#e02712',
  accentText: '#66dcf7', // contrast ink on the accent surface (set to '#fff6eb' or null to auto-tint)
  // 4 beats (times in seconds from clip start): each reveals letters and swaps the central object + surface
  beats: [
    { from: 0.000, to: 0.333, bg: 'paper', textColor: '#1a1514', sprite: 'heart', halo: 'rgba(18,16,20,0.92)', spin: false },
    { from: 0.333, to: 0.667, bg: 'dark', textColor: '#fff6eb', sprite: 'cassette', halo: 'accent', spin: false },
    { from: 0.667, to: 0.917, bg: 'accent', textColor: 'accentText', sprite: 'book', halo: 'rgba(18,14,18,0.92)', spin: false },
    { from: 0.917, to: 1.334, bg: 'dark', textColor: '#fff6eb', sprite: 'vinyl', halo: 'rgba(255,252,255,0.96)', spin: true },
  ],
  // Pixel sprites in palette-and-grid format ('.' = transparent, 'K' = dark contour). Each beat can also pass an inline { pal, rows }.
  sprites: {
    heart: {
      pal: { K: '#111016', R: '#db1f18', H: '#ff7066', D: '#961110' },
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
      pal: { K: '#111016', B: '#34333d', L: '#eee9e1', R: '#e02712', W: '#ffffff', G: '#8e8a98' },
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
    book: {
      pal: { K: '#111016', R: '#cb241a', H: '#ed4f3e', D: '#8c1410', P: '#f0eae0', S: '#cabfb0', G: '#edb926' },
      rows: [
        '.....KKKKKKKKK..',
        '...KKRRRRRRRRRK.',
        '..KRRHHRRRRRRRDK',
        '.KRRRRGGRRRRRRDK',
        'KRRRRRGGRRRRRDDK',
        'KDDDDDDDDDDDPPPK',
        'KDDDDDDDDDDPPPSK',
        'KDDDDDDDDDPPPSSK',
        '.KKKKKKKKKSSSKK.',
        '..........KKKK..',
      ],
    },
    vinyl: {
      pal: { K: '#111016', G: '#292832', H: '#545363', R: '#e02712', W: '#f7f1ee' },
      rows: [
        '....KKKKKK....',
        '..KKGGGGGGKK..',
        '.KGGHGGGGGGGK.',
        '.KGHGGGGGGGGK.',
        'KGGGGKKKKGGGGK',
        'KGGGKRWRKGGGGK',
        'KGGGGKKKKGGGGK',
        '.KGGGGGGGGHGK.',
        '.KGGGGGGGHGGK.',
        '..KKGGGGGGKK..',
        '....KKKKKK....',
      ],
    },
  },
};

const C = CONFIG;
const isPortrait = height > width;
const u = Math.min(width, height) / 1080;
const cx = width / 2;
const cy = height / 2;
const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
const eo3 = (x) => 1 - Math.pow(1 - clamp(x), 3);
const A = { position: 'absolute' };

const withAlpha = (hex, a) => {
  const h = (hex || '#000000').replace('#', '');
  const full = h.length === 3 ? h.split('').map((c) => c + c).join('') : h;
  const r = parseInt(full.slice(0, 2), 16);
  const g = parseInt(full.slice(2, 4), 16);
  const b = parseInt(full.slice(4, 6), 16);
  return `rgba(${r},${g},${b},${clamp(a).toFixed(3)})`;
};

const renderSprite = (entry, size) => {
  const sp = typeof entry === 'string'
    ? ((C.sprites && C.sprites[entry]) || (C.sprites && Object.values(C.sprites)[0]))
    : entry;
  if (!sp) return null;
  const h = sp.rows.length;
  const w = sp.rows[0].length;
  const rects = [];
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const fill = sp.pal[sp.rows[y][x]];
      if (fill) rects.push(<rect key={`${x}-${y}`} x={x} y={y} width={1.04} height={1.04} fill={fill} />);
    }
  }
  return (
    <svg width={size} height={(size * h) / w} viewBox={`0 0 ${w} ${h}`} style={{ display: 'block', shapeRendering: 'crispEdges' }}>
      {rects}
    </svg>
  );
};

// Pick active beat
let beatIdx = 0;
for (let i = 0; i < C.beats.length; i++) {
  if (time >= C.beats[i].from) beatIdx = i;
}
const beat = C.beats[beatIdx];
const bt = Math.max(0, time - beat.from);
const bdur = Math.max(0.05, beat.to - beat.from);
const bp = clamp(bt / bdur);

const isAccentBg = beat.bg === 'accent' || beat.bg === 'red';
const bgHex = beat.bg === 'paper' ? C.paper : isAccentBg ? C.accent : C.dark;
const bgOverlay = beat.bg === 'paper'
  ? 'radial-gradient(ellipse at 50% 48%, rgba(255,255,255,0.2) 0%, rgba(110,102,110,0.22) 100%)'
  : 'radial-gradient(ellipse at 50% 50%, rgba(255,255,255,0.04) 0%, rgba(0,0,0,0.35) 100%)';
const haloColor = beat.halo === 'accent' ? withAlpha(C.accent, 0.88) : beat.halo;
const textColor = beat.textColor === 'accentText' ? (C.accentText || '#fff6eb') : beat.textColor;

// Object flips in smoothly from thin edge and grows a radial halo in the second half
const flipIn = eo3(clamp(bt / 0.11));
const haloP = eo3(clamp((bp - 0.18) / 0.72));
const haloSize = (230 + 420 * haloP) * u;
const objSize = (isPortrait ? 285 : 310) * u;

// Spaced letter positions across the frame midline (exact 4-letter positions for length 4, clean split for any length)
const letters = C.word.split('');
const n = letters.length;
const xFracs = n === 4
  ? (isPortrait ? [0.08, 0.27, 0.73, 0.92] : [0.08, 0.29, 0.71, 0.92])
  : (() => {
      const leftCount = Math.ceil(n / 2);
      const rightCount = n - leftCount;
      const out = [];
      for (let i = 0; i < leftCount; i++) {
        out.push(leftCount === 1 ? 0.16 : 0.06 + (i / (leftCount - 1)) * 0.26);
      }
      for (let i = 0; i < rightCount; i++) {
        out.push(rightCount === 1 ? 0.84 : 0.68 + (i / (rightCount - 1)) * 0.26);
      }
      return out;
    })();
const baseLetterSize = (isPortrait ? 50 : 52) * u;
const letterSize = n <= 4 ? baseLetterSize : Math.max(24 * u, baseLetterSize * (4 / Math.min(n, 10)));
const prevVisible = beatIdx === 0 ? 0 : Math.min(n, Math.round((beatIdx / C.beats.length) * n));
const visibleCount = beatIdx === C.beats.length - 1 ? n : Math.min(n, Math.max(beatIdx + 1, Math.round(((beatIdx + 1) / C.beats.length) * n)));

return (
  <div style={{ ...A, inset: 0, background: bgHex, overflow: 'hidden' }}>
    <div style={{ ...A, inset: 0, background: bgOverlay }} />

    {/* Growing radial halo behind central object */}
    {haloP > 0.01 ? (
      <div style={{
        ...A, left: cx - haloSize / 2, top: cy - haloSize / 2,
        width: haloSize, height: haloSize, borderRadius: '50%',
        background: `radial-gradient(circle, ${haloColor} 0%, ${haloColor} 36%, rgba(0,0,0,0) 72%)`,
        opacity: haloP,
      }} />
    ) : null}

    {/* Central pixel object flipping in on each beat */}
    <div style={{
      ...A, left: cx, top: cy,
      transform: `translate(-50%, -50%) scaleX(${(0.18 + 0.82 * flipIn).toFixed(3)}) scale(${(0.75 + 0.25 * flipIn).toFixed(3)}) rotate(${beat.spin ? (bt * 120).toFixed(1) : '0'}deg)`,
    }}>
      {renderSprite(beat.sprite, objSize)}
    </div>

    {/* Cumulative uppercase letters spelled across the midline */}
    {letters.map((ch, i) => {
      if (i >= visibleCount) return null;
      const isNew = i >= prevVisible;
      const lp = isNew ? eo3(clamp(bt / 0.09)) : 1;
      return (
        <div key={`${ch}-${i}`} style={{
          ...A, left: width * xFracs[i], top: cy,
          transform: `translate(-50%, -50%) scale(${0.85 + 0.15 * lp})`,
          fontFamily: `${C.font}, Inter, sans-serif`, fontWeight: 700,
          fontSize: letterSize, color: textColor, letterSpacing: '-0.04em',
          opacity: lp,
        }}>
          {ch}
        </div>
      );
    })}
  </div>
);
}
