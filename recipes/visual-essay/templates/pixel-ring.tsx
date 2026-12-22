// size: 1440x1080 (works at 4:3 and 9:16)
// Visual essay: perspective ring of 12 thick-outlined pixel-art objects drawn in code (palette-and-grid format).
// Supports three modes:
//   'orbit'    - dense tilted elliptical 3D perspective ring turning continuously on paper with organic dark ink smudges
//   'carousel' - fast close-up horizontal pass of the ring across the midline with thin red speed dashes
//   'dissolve' - upright circular ring spins fast with ink trail, explodes outward, and objects fall apart into ragged ink dots
// Edit CONFIG only. Add or swap objects in CONFIG.sprites using any single-character palette map.
export default function Graphic({ time, frame, fps, width, height }) {
const CONFIG = {
  mode: 'orbit', // 'orbit' | 'carousel' | 'dissolve'
  paper: '#dad7db',
  accent: '#e02712',
  ink: '#161216',
  startAngle: 0.4,
  speed: 1.55,
  order: ['vinyl', 'headphones', 'book', 'heart', 'cassette', 'note', 'clock', 'chalkboard', 'coffee', 'lightbulb', 'speaker', 'mic'],
  explodeAt: 0.56,
  swirlAt: 1.66,
  duration: 1.875,
  // 12 thick-outlined pixel-art objects (palette-and-grid format: '.' = transparent)
  sprites: {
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
    headphones: {
      pal: { K: '#111016', M: '#545666', L: '#cdd0da', D: '#2c2c36', R: '#e02712', W: '#ffffff' },
      rows: [
        '....KKKKKKKK....',
        '..KKMMMMMMMMKK..',
        '.KMMLLLLLLLLMMK.',
        '.KMLKKKKKKKKLMK.',
        'KMLK........KLMK',
        'KDK..........KDK',
        'KDRK........KRDK',
        'KDRWK......KWRDK',
        'KDRWK......KWRDK',
        'KDDDK......KDDDK',
        '.KKK........KKK.',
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
    note: {
      pal: { K: '#111016', R: '#e02712', H: '#ff7466', D: '#9c160e' },
      rows: [
        '......KKKKKKKKK',
        '.....KRRRRRRRRK',
        '.....KRHHHHHHRK',
        '.....KRRRRRRRRK',
        '.....KRRKKKKRRK',
        '.....KRRK..KRRK',
        '..KKKKRRK..KRRK',
        '.KRHHRRRK.KKRRK',
        'KRRRRRRK.KRHRRK',
        'KRRRRDK..KRRRDK',
        '.KKKKK....KKKK.',
      ],
    },
    clock: {
      pal: { K: '#111016', G: '#ebb826', W: '#f6f3ec', R: '#e02712', D: '#54525c' },
      rows: [
        '..KKK....KKK..',
        '.KGGGK..KGGGK.',
        '..KKK.KK.KKK..',
        '...KKWWWWKK...',
        '..KWWWKWWWWK..',
        '.KWWWWKWWWWWK.',
        '.KWWWWKRRWWWK.',
        '.KWWWWWWWWWWK.',
        '..KWWWWWWWWK..',
        '...KKWWWWKK...',
        '..KDK.KK.KDK..',
      ],
    },
    chalkboard: {
      pal: { K: '#111016', B: '#946238', H: '#bf8552', G: '#264d36', W: '#e9ebe6' },
      rows: [
        '.KKKKKKKKKKKKKK.',
        'KBBBBBBBBBBBBBBK',
        'KBGGGGGGGGGGGGBK',
        'KBGWWGWWGGWGGGBK',
        'KBGGGGGGGGGGGGBK',
        'KBGWWWWWGGGGWGBK',
        'KBGGGGGGGGGGGGBK',
        'KBBBBBBWWBBBBBBK',
        '.KKKKKKKKKKKKKK.',
        '....KK....KK....',
      ],
    },
    coffee: {
      pal: { K: '#111016', W: '#f0ece4', S: '#c5beb4', B: '#5e3820', G: '#9a969e' },
      rows: [
        '....G...G.....',
        '...G...G......',
        '.KKKKKKKKKK...',
        'KBBBBBBBBBBKK.',
        'KWWWWWWWWWWKWK',
        'KWWWWWWWWWWKWK',
        'KWWWWWWWWWWKK.',
        'KWWWWWWWWSSK..',
        '.KWWWWWWSSK...',
        '..KKKKKKKK....',
      ],
    },
    lightbulb: {
      pal: { K: '#111016', Y: '#f7d238', H: '#fff7b8', O: '#db9618', G: '#8e909c' },
      rows: [
        '....KKKKKK....',
        '..KKYYYYYYKK..',
        '.KYYHYYYYYYOK.',
        '.KYHYYYYYYYOK.',
        '.KYYYYYYYYYOK.',
        '..KYYYYYYYOK..',
        '...KYYYYYOK...',
        '...KGGGGGGK...',
        '....KGGGGK....',
        '.....KKKK.....',
      ],
    },
    speaker: {
      pal: { K: '#111016', B: '#34353f', L: '#777988', D: '#1d1d24', R: '#e02712', W: '#f4f4f8' },
      rows: [
        '....KKKKKKKK....',
        '...KLLLLLLLLK...',
        '.KKKKKKKKKKKKKK.',
        'KBBBBBBBBBBBBBBK',
        'KBRRRBBBBBBBBBBK',
        'KBKKKKBBBBKKKKBK',
        'KBKDDKBBBBKDDKBK',
        'KBKDWKBBBBKDWKBK',
        'KBKKKKBBBBKKKKBK',
        'KBBBBBBBBBBBBBBK',
        '.KKKKKKKKKKKKKK.',
      ],
    },
    mic: {
      pal: { K: '#111016', L: '#c8cbd4', M: '#7a7d8a', D: '#32333d', R: '#e02712', W: '#ffffff' },
      rows: [
        '....KKKKKK....',
        '...KLLWWLLK...',
        '..KLMMLMMLMK..',
        '..KLLLLMLLMK..',
        '..KLMMLMMLMK..',
        '...KDDDDDDK...',
        '..KDKRRRRKDK..',
        '..KDKDDDDKDK..',
        '...KKKKKKKK...',
        '......KK......',
        '...KKKKKKKK...',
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

const grainBg = 'radial-gradient(ellipse at 50% 48%, rgba(255,255,255,0.22) 0%, rgba(185,178,186,0.08) 55%, rgba(92,84,92,0.32) 100%)';

const renderSprite = (name, size) => {
  const sp = typeof name === 'string' ? (C.sprites && C.sprites[name]) : name;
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

// Organic, irregular, softly blurred ink blot (varies shape by seed so they read like handmade ink drops, NOT geometric circles!)
const renderBlot = (size, seed) => {
  const shapes = [
    'M 52 16 C 72 10, 88 28, 84 48 C 92 64, 72 86, 50 82 C 28 90, 14 70, 20 50 C 10 34, 30 14, 52 16 Z',
    'M 48 22 C 66 12, 84 22, 82 44 C 94 58, 76 78, 56 86 C 34 82, 16 66, 18 44 C 20 26, 34 18, 48 22 Z',
    'M 42 18 C 68 16, 90 36, 78 58 C 72 78, 46 88, 30 74 C 12 62, 14 34, 30 22 C 34 18, 38 18, 42 18 Z',
    'M 50 14 C 66 20, 82 18, 86 38 C 88 58, 70 84, 48 84 C 28 84, 14 66, 22 46 C 14 30, 32 10, 50 14 Z',
  ];
  const d = shapes[seed % shapes.length];
  return (
    <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block', filter: 'blur(3.2px)' }}>
      <path d={d} fill={C.ink} />
      <circle cx={26 + (seed * 11) % 18} cy={74 - (seed * 7) % 16} r={5 + (seed % 4)} fill={C.ink} style={{ opacity: 0.8 }} />
    </svg>
  );
};

const n = C.order.length;

// MODE 1: 'orbit' — Dense, chunky 3D perspective ring turning continuously on paper (large overlapping foreground!)
if (C.mode === 'orbit') {
  const rx = (isPortrait ? 375 : 465) * u;
  const ry = (isPortrait ? 190 : 210) * u;
  const baseSize = (isPortrait ? 205 : 260) * u;
  const spin = C.startAngle + time * C.speed;

  const items = C.order.map((name, i) => {
    const a = spin + (i / n) * Math.PI * 2;
    const depth = (Math.sin(a) + 1) / 2;
    const x = cx + Math.cos(a) * rx;
    const y = cy + Math.sin(a) * ry - 14 * u;
    const scale = 0.52 + 0.78 * depth;
    const tilt = Math.cos(a) * 14;
    return { name, i, x, y, depth, size: baseSize * scale, tilt };
  }).sort((a, b) => a.depth - b.depth);

  // Organic dark ink smudge pulsing inside the ring
  const smudgePhase = (time * 1.45) % 1;
  const smudgeIdx = Math.floor(time * 1.45);
  const smA = smudgeIdx * 2.1 + smudgePhase * 1.6;
  const smX = cx + Math.cos(smA) * 125 * u;
  const smY = cy + Math.sin(smA) * 65 * u;
  const smOp = Math.sin(smudgePhase * Math.PI) * 0.88;

  return (
    <div style={{ ...A, inset: 0, background: C.paper, overflow: 'hidden' }}>
      <div style={{ ...A, inset: 0, background: grainBg }} />
      <div style={{
        ...A, left: smX, top: smY, opacity: smOp,
        transform: `translate(-50%, -50%) rotate(${smudgeIdx * 45 + smudgePhase * 80}deg) scale(${0.5 + 0.65 * Math.sin(smudgePhase * Math.PI)})`,
      }}>
        {renderBlot(96 * u, smudgeIdx + 3)}
      </div>

      {items.map((it) => (
        <div key={`${it.name}-${it.i}`} style={{
          ...A, left: it.x, top: it.y,
          transform: `translate(-50%, -50%) rotate(${it.tilt.toFixed(1)}deg)`,
          filter: 'drop-shadow(0px 7px 10px rgba(20,16,22,0.16))',
        }}>
          {renderSprite(it.name, it.size)}
        </div>
      ))}
    </div>
  );
}

// MODE 2: 'carousel' — Tight foreground close-up turn across the midline with subtle red speed dashes
if (C.mode === 'carousel') {
  const rx = (isPortrait ? 520 : 660) * u;
  const ry = 38 * u;
  const baseSize = (isPortrait ? 270 : 330) * u;
  const spin = C.startAngle + time * (C.speed * 1.75);
  const endBlur = C.duration && time > C.duration - 0.08 ? 6 * u : 0;

  const items = C.order.map((name, i) => {
    const a = spin + (i / n) * Math.PI * 2;
    const depth = (Math.sin(a) + 1) / 2;
    const x = cx + Math.cos(a) * rx;
    const y = cy + Math.sin(a) * ry;
    const scale = 0.50 + 0.70 * depth;
    return { name, i, x, y, depth, size: baseSize * scale };
  }).sort((a, b) => a.depth - b.depth);

  return (
    <div style={{ ...A, inset: 0, background: C.paper, overflow: 'hidden' }}>
      <div style={{ ...A, inset: 0, background: grainBg }} />
      <svg width={width} height={height} style={{ ...A, inset: 0 }}>
        {[0.28, 0.34, 0.68, 0.74].map((yf, idx) => {
          const lx = ((time * 1600 + idx * 410) % (width + 320)) - 160;
          return <line key={idx} x1={lx} x2={lx + 125 * u} y1={height * yf} y2={height * yf} stroke={C.accent} style={{ strokeWidth: 3 * u, opacity: 0.78 }} />;
        })}
      </svg>
      <div style={{ ...A, inset: 0, filter: endBlur > 0.2 ? `blur(${endBlur.toFixed(1)}px)` : 'none' }}>
        {items.map((it) => (
          <div key={`${it.name}-${it.i}`} style={{
            ...A, left: it.x, top: it.y,
            transform: 'translate(-50%, -50%)',
          }}>
            {renderSprite(it.name, it.size)}
          </div>
        ))}
      </div>
    </div>
  );
}

// MODE 3: 'dissolve' — Dense upright circular ring spins fast with ink trail, bursts outward, objects fall apart into organic ragged ink blots!
const exT = Math.max(0, time - C.explodeAt);
const exploded = time >= C.explodeAt;
const explodeP = eo3(clamp(exT / 0.36));
const swirlP = eo3(clamp((time - C.swirlAt) / Math.max(0.12, C.duration - C.swirlAt)));

const ringR = (isPortrait ? 255 : 268) * u;
const spinAngle = C.startAngle + (exploded ? C.explodeAt * 2.4 + exT * 0.3 : time * 2.4);
const baseSize = (isPortrait ? 205 : 248) * u;

// Keep objects clustered inside the vignetted frame, staggering their collapse so half are objects & half are organic ink blots at mid-dissolve!
const items = C.order.map((name, i) => {
  const a = spinAngle + (i / n) * Math.PI * 2;
  const spread = 1 + explodeP * (0.20 + ((i * 7) % 5) * 0.085);
  const driftX = exploded ? Math.cos(a + 0.4) * exT * 36 * u : 0;
  const driftY = exploded ? Math.sin(a - 0.3) * exT * 28 * u : 0;
  const pull = 1 - swirlP * 0.85;
  const x = cx + (Math.cos(a) * ringR * spread + driftX) * pull;
  const y = cy + (Math.sin(a) * ringR * spread + driftY) * pull;
  const collapseAt = C.explodeAt + 0.14 + ((i * 5) % n) * 0.105;
  const isDot = time >= collapseAt;
  const dotAge = Math.max(0, time - collapseAt);
  const sizeVar = 0.44 + ((i * 13) % 5) * 0.14;
  const popScale = isDot ? (sizeVar * (0.65 + 0.45 * eo3(clamp(dotAge / 0.14)))) : (0.72 - explodeP * 0.18);
  return { name, i, x, y, isDot, size: baseSize * popScale, rot: (i % 2 === 0 ? 1 : -1) * (explodeP * 16) };
});

return (
  <div style={{ ...A, inset: 0, background: C.paper, overflow: 'hidden' }}>
    <div style={{ ...A, inset: 0, background: grainBg }} />

    <svg width={width} height={height} style={{ ...A, inset: 0 }}>
      <defs>
        <filter id="inkSoft" x="-30%" y="-30%" width="160%" height="160%">
          <feGaussianBlur stdDeviation="6" />
        </filter>
      </defs>
      {!exploded ? (
        <g>
          <circle cx={cx} cy={cy} r={(20 + 18 * Math.sin(time * 7)) * u} fill={C.ink} filter="url(#inkSoft)" style={{ opacity: 0.78 }} />
          <circle cx={cx} cy={cy} r={ringR * 0.98} fill="none" stroke={C.ink} filter="url(#inkSoft)"
            style={{ strokeWidth: 20 * u, strokeDasharray: `${260 * u} ${900 * u}`, strokeDashoffset: `${-time * 1600 * u}`, opacity: 0.48 }} />
        </g>
      ) : (
        <g opacity={1 - swirlP}>
          {exT > 0.14 && exT < 0.88 ? (
            <path
              d={`M ${cx - 240 * u} ${cy - 310 * u} Q ${cx - 170 * u} ${cy - 200 * u} ${cx - 290 * u} ${cy - 160 * u} M ${cx + 210 * u} ${cy - 290 * u} C ${cx + 310 * u} ${cy - 110 * u}, ${cx + 190 * u} ${cy + 140 * u}, ${cx - 60 * u} ${cy + 95 * u}`}
              fill="none" stroke={C.ink} filter="url(#inkSoft)"
              style={{ strokeWidth: 10 * u, strokeLinecap: 'round', opacity: Math.sin(clamp((exT - 0.14) / 0.74) * Math.PI) * 0.75 }}
            />
          ) : null}
        </g>
      )}
    </svg>

    <div style={{
      ...A, inset: 0,
      filter: swirlP > 0.05 ? `blur(${(swirlP * 14 * u).toFixed(1)}px)` : 'none',
    }}>
      {items.map((it) => (
        <div key={`${it.name}-${it.i}`} style={{
          ...A, left: it.x, top: it.y,
          transform: `translate(-50%, -50%) rotate(${it.rot.toFixed(1)}deg)`,
        }}>
          {it.isDot ? renderBlot(it.size * 0.88, it.i + 1) : renderSprite(it.name, it.size)}
        </div>
      ))}
    </div>

    {swirlP > 0.02 ? (
      <div style={{
        ...A, inset: 0,
        background: `radial-gradient(circle at 50% 50%, rgba(21,18,22,${swirlP * 0.96}) 0%, rgba(21,18,22,${clamp(swirlP * 1.25)}) 100%)`,
      }} />
    ) : null}
  </div>
);
}
