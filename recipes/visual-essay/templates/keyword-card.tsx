// size: 1440x1080 (works at 4:3 and 9:16)
// Visual essay: single keyword card on near-black film stock.
// One pixel-art object on the left with ONE flat accent shape ('star' | 'ribbon' | 'sparks'),
// and one tight lowercase word on the right with a white block caret shrinking to a thin bar.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
export default function Graphic({ time, frame, fps, width, height }) {
const CONFIG = {
  word: 'rhythm.',
  wordAt: 0.04,
  // Name of a key in CONFIG.sprites OR an inline { pal, rows } pixel sprite object
  sprite: 'headphones',
  accentShape: 'star', // 'star' (4-pointed accent glint) | 'ribbon' (sweeping accent diagonal stripe) | 'sparks' (popping accent stars & motion curls)
  spin: false,         // true = continuous rotation (e.g. disc/wheel)
  tiltEnd: true,       // true = subtle perspective tilt at clip end; set false for upright sprites
  font: 'Inter Tight',
  bg: '#151216',
  text: '#fff6eb',
  accent: '#e02712',
  // Thick-outlined pixel-art sprite library (palette-and-grid format: '.' = transparent, 'K' = dark contour)
  sprites: {
    headphones: {
      pal: { K: '#111015', D: '#2d2d36', M: '#595a68', L: '#c8cbd4', W: '#f4f6fa', R: '#e02712' },
      rows: [
        '.....KKKKKKKK.....',
        '...KKMMMMMMMMKK...',
        '..KMMLLLLLLLLMMK..',
        '.KMLLKKKKKKKKLLMK.',
        '.KMLK........KLMK.',
        'KMLK..........KLMK',
        'KDK............KDK',
        'KDDK..........KDDK',
        'KDRDK........KDRDK',
        'KDRWK........KWRDK',
        'KDRWK........KWRDK',
        'KDRDK........KDRDK',
        'KDDDK........KDDDK',
        '.KKK..........KKK.',
      ],
    },
    cassette: {
      pal: { K: '#111015', B: '#34333d', D: '#1f1e25', L: '#ece7df', R: '#e02712', W: '#ffffff', G: '#8e8a98' },
      rows: [
        '.KKKKKKKKKKKKKKKK.',
        'KBBBBBBBBBBBBBBBBK',
        'KBLLLLLLLLLLLLLLBK',
        'KBRRRRRRRRRRRRRRBK',
        'KBLLLLLLLLLLLLLLBK',
        'KBLKKKBBBBBBKKKLBK',
        'KBLKWKDDDDDDKWKLBK',
        'KBLKKKBBBBBBKKKLBK',
        'KBBBBGGGGGGGGGBBBK',
        'KBBBGGKGGGGKGGGBBK',
        'KBBBGGGGGGGGGGGBBK',
        '.KKKKKKKKKKKKKKKK.',
      ],
    },
    vinyl: {
      pal: { K: '#100f14', G: '#26252f', M: '#3b3a47', H: '#616072', R: '#e02712', W: '#fff5f0' },
      rows: [
        '.....KKKKKK.....',
        '...KKGGGGGGKK...',
        '..KGGHGGGGGGGK..',
        '.KGGHMGGGGGGGGK.',
        '.KGHMGGGGGGGGGK.',
        'KGGGGGGKKKKGGGGK',
        'KGGGGGKRWRKGGGGK',
        'KGGGGGKRRRKGGGGK',
        'KGGGGGGKKKKGGGGK',
        '.KGGGGGGGGGMHGK.',
        '.KGGGGGGGGMHGGK.',
        '..KGGGGGGGHGGK..',
        '...KKGGGGGGKK...',
        '.....KKKKKK.....',
      ],
    },
    book: {
      pal: { K: '#111015', R: '#c9231a', H: '#eb4b3b', D: '#8c1410', P: '#efe9df', S: '#c9bfb0', G: '#edb924' },
      rows: [
        '......KKKKKKKKKK..',
        '....KKRRRRRRRRRRK.',
        '..KKRRHHRRRRRRRRDK',
        '.KRRRRRRRRRRRRRRDK',
        'KRRRRRGGRRRRRRRDDK',
        'KRRRRRGGRRRRRRDDPK',
        'KDDDDDDDDDDDDDPPPK',
        'KDDDDDDDDDDDPPPPSK',
        'KDDDDDDDDDPPPPSSK.',
        '.KKKKKKKKKSSSSKK..',
        '..........KKKK....',
      ],
    },
    heart: {
      pal: { K: '#111015', R: '#d91f18', H: '#ff7066', D: '#941110' },
      rows: [
        '..KKKK....KKKK..',
        '.KRRRRKKKKRRRRK.',
        'KRHHHRRRRRRRRRDK',
        'KRHHRRRRRRRRRRDK',
        'KRRRRRRRRRRRRDDK',
        'KRRRRRRRRRRRRDDK',
        '.KRRRRRRRRRRDDK.',
        '..KRRRRRRRRDDK..',
        '...KRRRRRRDDK...',
        '....KRRRRDDK....',
        '.....KRRDDK.....',
        '......KDDK......',
        '.......KK.......',
      ],
    },
    speaker: {
      pal: { K: '#111015', B: '#34353f', L: '#757786', D: '#1d1d24', R: '#e02712', W: '#f4f4f8' },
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
      pal: { K: '#111015', L: '#c8cbd4', M: '#7a7d8a', D: '#32333d', R: '#e02712', W: '#ffffff' },
      rows: [
        '....KKKKKKKK....',
        '...KLLWWLLK.....',
        '..KLMMLMMLMK....',
        '..KLLLLMLLMK....',
        '..KLMMLMMLMK....',
        '...KDDDDDDK.....',
        '..KDKRRRRKDK....',
        '..KDKDDDDKDK....',
        '...KKKKKKKK.....',
        '......KK........',
        '......KK........',
        '...KKKKKKKK.....',
      ],
    },
    clock: {
      pal: { K: '#111015', G: '#eab826', W: '#f5f2eb', R: '#e02712', D: '#54525c' },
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
const eo4 = (x) => 1 - Math.pow(1 - clamp(x), 4);
const A = { position: 'absolute' };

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

// Entry motion & dynamic tilt/rotation (driven by CONFIG.spin & CONFIG.tiltEnd, never sprite name)
const enterP = eo4(clamp(time / 0.22));
const blurIn = time < 0.10 ? (1 - time / 0.10) * 10 * u : 0;
const objX = isPortrait ? cx : width * 0.31;
const objY = isPortrait ? height * 0.42 : cy;
const objSize = (isPortrait ? 360 : 395) * u;
const spinDeg = C.spin ? time * 140 : -14 + Math.sin(time * 3.8) * 14 + eo3(clamp((time - 0.35) / 0.45)) * 18;
const tiltScaleY = C.tiltEnd && time > 0.55 ? Math.max(0.45, 1 - (time - 0.55) * 1.4) : 1;

// Word & caret animation (scales smoothly for long words up to 14+ letters without clipping)
const wordDt = Math.max(0, time - C.wordAt);
const wordP = eo3(clamp(wordDt / 0.12));
const wordBlur = wordDt < 0.08 ? (1 - wordDt / 0.08) * 9 * u : 0;
const maxTextW = isPortrait ? width * 0.78 : width * 0.36;
const textSize = Math.min(76 * u, maxTextW / Math.max(5, C.word.length * 0.58));
const caretWidth = wordDt < 0.12 ? 36 * u : wordDt < 0.22 ? (36 - 30 * ((wordDt - 0.12) / 0.10)) * u : 6 * u;

// Subtle film dust specks
const specks = [
  { x: 0.18, y: 0.24, r: 1.8 }, { x: 0.74, y: 0.16, r: 2.2 },
  { x: 0.62, y: 0.78, r: 1.6 }, { x: 0.88, y: 0.44, r: 1.5 },
];

// Flat accent shape behind/beside the object
const renderAccent = () => {
  if (C.accentShape === 'star') {
    const sr = (118 + 44 * eo3(clamp(time / 0.5))) * u;
    const si = sr * 0.16;
    const sx = objX + objSize * 0.28;
    const sy = objY - objSize * 0.28;
    const rot = -10 + time * 26;
    const d = `M ${sx} ${sy - sr} Q ${sx + si * 0.5} ${sy - si * 0.5} ${sx + sr * 0.92} ${sy} Q ${sx + si * 0.5} ${sy + si * 0.5} ${sx} ${sy + sr} Q ${sx - si * 0.5} ${sy + si * 0.5} ${sx - sr * 0.92} ${sy} Q ${sx - si * 0.5} ${sy - si * 0.5} ${sx} ${sy - sr} Z`;
    return (
      <g transform={`rotate(${rot} ${sx} ${sy})`}>
        <path d={d} fill={C.accent} />
      </g>
    );
  }
  if (C.accentShape === 'ribbon') {
    const p = eo3(clamp(time / 0.48));
    const wTop = (120 + 210 * p) * u;
    return (
      <g>
        <polygon
          points={`${-40 * u},${height + 40 * u} ${90 * u},${height + 40 * u} ${width * 0.82 + wTop * 0.5},${-40 * u} ${width * 0.58 - wTop * 0.35},${-40 * u}`}
          fill={C.accent}
        />
        {time < 0.28 ? (
          <path d={`M ${cx + 220 * u} ${cy + 140 * u} Q ${cx + 340 * u} ${cy + 190 * u} ${cx + 420 * u} ${cy + 260 * u}`}
            fill="none" stroke={C.text} style={{ strokeWidth: 3.5 * u, opacity: 1 - time / 0.28 }} />
        ) : null}
      </g>
    );
  }
  // 'sparks': topic-neutral 4-pointed accent glints + kinetic motion curls popping around the object
  const sparkList = [
    { x: 165, y: 175, at: 0.08, kind: 'star', rot: -12, r: 34 },
    { x: 170, y: -180, at: 0.22, kind: 'curl', rot: 14, r: 42 },
    { x: 250, y: 150, at: 0.38, kind: 'star', rot: 18, r: 26 },
    { x: -175, y: -155, at: 0.50, kind: 'curl', rot: -16, r: 36 },
  ];
  return (
    <g>
      {sparkList.map((sp, i) => {
        if (time < sp.at) return null;
        const np = eo3(clamp((time - sp.at) / 0.16));
        const nx = objX + sp.x * u * (0.7 + 0.3 * np);
        const ny = objY + sp.y * u * (0.7 + 0.3 * np) - Math.sin((time - sp.at) * 4) * 10 * u;
        const sr = sp.r * u;
        const si = sr * 0.20;
        return (
          <g key={i} transform={`translate(${nx} ${ny}) rotate(${sp.rot + (time - sp.at) * 18}) scale(${(0.70 + 0.55 * np).toFixed(2)})`} opacity={np}>
            {sp.kind === 'star' ? (
              <path
                d={`M 0 ${-sr} Q ${si} ${-si} ${sr} 0 Q ${si} ${si} 0 ${sr} Q ${-si} ${si} ${-sr} 0 Q ${-si} ${-si} 0 ${-sr} Z`}
                fill={C.accent}
              />
            ) : (
              <g>
                <path
                  d={`M ${-sr * 0.7} ${sr * 0.4} C ${-sr * 0.3} ${-sr * 0.5}, ${sr * 0.3} ${-sr * 0.5}, ${sr * 0.8} ${sr * 0.1}`}
                  fill="none" stroke={C.accent} style={{ strokeWidth: 9 * u, strokeLinecap: 'round' }}
                />
                <circle cx={sr * 0.9} cy={-sr * 0.35} r={7 * u} fill={C.accent} />
              </g>
            )}
          </g>
        );
      })}
    </g>
  );
};

return (
  <div style={{ ...A, inset: 0, background: C.bg, overflow: 'hidden' }}>
    <div style={{ ...A, inset: 0, background: 'radial-gradient(ellipse at 50% 50%, rgba(40,34,44,0.16) 0%, rgba(12,10,14,0.55) 100%)' }} />

    <svg width={width} height={height} style={{ ...A, inset: 0 }}>
      {C.accentShape === 'ribbon' ? renderAccent() : null}
      {specks.map((sp, i) => (
        <circle key={i} cx={((sp.x + (F % 4) * 0.003) % 1) * width} cy={sp.y * height} r={sp.r * u} fill={C.text} style={{ opacity: 0.16 }} />
      ))}
    </svg>

    <div style={{
      ...A, left: objX, top: objY,
      transform: `translate(-50%, -50%) scale(${(0.76 + 0.24 * enterP)}) scaleY(${tiltScaleY}) rotate(${spinDeg}deg)`,
      filter: blurIn > 0.3 ? `blur(${blurIn.toFixed(1)}px)` : 'none',
    }}>
      {renderSprite(C.sprite, objSize)}
    </div>

    {C.accentShape !== 'ribbon' ? (
      <svg width={width} height={height} style={{ ...A, inset: 0 }}>
        {renderAccent()}
      </svg>
    ) : null}

    <div style={{
      ...A,
      left: isPortrait ? 0 : width * 0.56,
      top: isPortrait ? height * 0.68 : cy,
      width: isPortrait ? width : width * 0.40,
      transform: 'translateY(-50%)',
      display: 'flex', alignItems: 'center', justifyContent: isPortrait ? 'center' : 'flex-start',
      gap: `${18 * u}px`,
    }}>
      <span style={{
        fontFamily: `${C.font}, Inter, sans-serif`, fontWeight: 700,
        fontSize: textSize, color: C.text, letterSpacing: '-0.055em',
        textShadow: '0 0 12px rgba(255,190,130,0.42)',
        opacity: 0.25 + 0.75 * wordP,
        transform: `scaleX(${1 + (1 - wordP) * 0.25})`,
        filter: wordBlur > 0.3 ? `blur(${wordBlur.toFixed(1)}px)` : 'none',
        whiteSpace: 'nowrap',
      }}>
        {C.word}
      </span>
      <span style={{
        display: 'inline-block', width: caretWidth, height: textSize * 0.88,
        background: C.text, boxShadow: '0 0 10px rgba(255,210,165,0.45)',
        flexShrink: 0,
      }} />
    </div>
  </div>
);
}
