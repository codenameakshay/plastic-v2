// size: 1080x1080
// Lyric collage reel: a torn kraft-paper sheet wipes in from the left edge behind two wax-sealed envelopes that
// fly across, then a handwritten line writes itself on the paper word by word (WriteOn, no hard clip wipe).
// Edit CONFIG. Times are seconds from the start of THIS clip (place it at 0 for song times).
// Keyframe rows are [time, value..., ease?]. ease is 'd' in-out (default), 'o' out, 'i' in or 'l' linear, for the move ending on that row.
import { MotionBlur, WriteOn } from 'plastic/motion';
export default function Graphic({ time, width, height }) {
const CONFIG = {
  // The sheet spans x0..(torn right edge) and y0..y1 in 1080 px. reveal rows: [time, rightEdgeX, ease?].
  paper: { x0: 104, y0: 344, y1: 756, fill: '#c9b99b', rim: '#e2d7c4', reveal: [[0.2, 104], [0.4, 600, 'l'], [0.6, 1016, 'o']] },
  // Thin slanted cursive. Never a bold or formal script.
  hand: { font: 'Cedarville Cursive', color: '#2b2723', letterSpacing: '13px' },
  // One entry per handwritten line. words = one {start, end} window per word in reading order.
  // x = left, base = baseline y, size = font size, all in 1080 px.
  lines: [
    { text: 'write your', x: 161, base: 477, size: 102, words: [{ start: 0.8, end: 1.2 }, { start: 1.3, end: 1.9 }] },
    { text: 'lyric here', x: 144, base: 638, size: 102, words: [{ start: 2.0, end: 2.5 }, { start: 2.6, end: 3.3 }] },
  ],
  // Envelopes that fly across with the paper. path rows: [time, centreX, centreY, scale, rotationDeg, ease?].
  envelopes: [
    { path: [[0, 1400, 360, 2.1, 50], [0.3, 330, 195, 1.15, 22, 'l'], [0.7, 175, 140, 1.0, 27, 'o'], [2.6, 140, 100, 1.0, 27], [3.2, -280, -180, 1.0, 20, 'i']] },
    { path: [[0.03, -250, 600, 2.1, -60], [0.3, 650, 880, 1.15, -35, 'l'], [0.7, 880, 940, 1.0, -30, 'o'], [3.6, 1300, 1080, 1.0, -30, 'i']] },
  ],
  // Camera on everything: rows [time, scale, dx, dy, ease?].
  camera: [[0, 0.86, -150, 0], [0.45, 1, 0, 0, 'o'], [2.6, 1.12, 24, 0, 'l'], [3.2, 1.3, -60, 0, 'd']],
  blur: [[0, 0.5, 24]], // [from, to, samples]: windows drawn through MotionBlur (fast envelope flight)
};

const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
const EZ = { d: (x) => (x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2), o: (x) => 1 - Math.pow(1 - x, 3), i: (x) => x * x * x, l: (x) => x };
const nums = (r) => r.slice(1).filter((v) => typeof v === 'number');
const kf = (T, K) => {
  if (!K.length) return [];
  if (T <= K[0][0]) return nums(K[0]);
  for (let i = 0; i < K.length - 1; i++) {
    const a = K[i], b = K[i + 1];
    if (T <= b[0]) {
      if (b[0] <= a[0]) return nums(b);
      const ease = typeof b[b.length - 1] === 'string' ? b[b.length - 1] : 'd';
      const f = (EZ[ease] || EZ.d)(clamp((T - a[0]) / (b[0] - a[0]), 0, 1));
      const bn = nums(b);
      return nums(a).map((v, j) => v + (bn[j] - v) * f);
    }
  }
  return nums(K[K.length - 1]);
};
const C = CONFIG;
const k = Math.min(width, height) / 1080;
const hsh = (n) => { const v = Math.sin(n * 12.9898 + 78.233) * 43758.5453; return v - Math.floor(v); };

const tear = (x1, amp, o, seed) => {
  const { x0, y0, y1 } = C.paper; const st = 7; const P = [];
  for (let x = x0; x <= x1; x += st) P.push([x, y0 - o + (hsh(x + seed) - 0.5) * amp]);
  for (let y = y0; y <= y1; y += st) P.push([x1 + o + (hsh(y + seed + 3000) - 0.5) * amp, y]);
  for (let x = x1; x >= x0; x -= st) P.push([x, y1 + o + (hsh(x + seed + 6000) - 0.5) * amp]);
  for (let y = y1; y >= y0; y -= st) P.push([x0 - o + (hsh(y + seed + 9000) - 0.5) * amp, y]);
  return 'M' + P.map((q) => q[0].toFixed(1) + ' ' + q[1].toFixed(1)).join(' L') + ' Z';
};
const seal = Array.from({ length: 16 }, (_, i) => { const a = i * Math.PI / 8; const r = 25 + (hsh(i + 40) - 0.5) * 7; return (-48 + r * Math.cos(a)).toFixed(1) + ',' + (r * Math.sin(a)).toFixed(1); }).join(' ');
const envelope = (id) => (
  <svg width={360} height={220} viewBox="-180 -110 360 220" style={{ position: 'absolute', left: -180, top: -110, overflow: 'visible' }}>
    <defs>
      <linearGradient id={id + 'g'} x1="0" y1="0" x2="1" y2="1"><stop offset="0" stopColor="#e4d9c6" /><stop offset="1" stopColor="#c9bba1" /></linearGradient>
      <radialGradient id={id + 'w'} cx="0.38" cy="0.35" r="0.75"><stop offset="0" stopColor="#a3242b" /><stop offset="0.5" stopColor="#76131a" /><stop offset="1" stopColor="#4a080d" /></radialGradient>
    </defs>
    <rect x={-170} y={-100} width={340} height={200} rx={5} fill={`url(#${id}g)`} stroke="rgba(110,90,60,0.35)" strokeWidth={1.5} />
    <path d="M -170 -100 L -48 0 L -170 100 Z" fill="rgba(255,250,238,0.22)" stroke="rgba(110,90,60,0.4)" strokeWidth={1.4} />
    <polygon points={seal} fill={`url(#${id}w)`} />
    <circle cx={-48} cy={0} r={14} fill="none" stroke="rgba(40,0,0,0.45)" strokeWidth={3} />
  </svg>
);

const scene = (T) => {
  const [s = 1, dx = 0, dy = 0] = kf(T, C.camera);
  const x1 = kf(T, C.paper.reveal)[0] ?? C.paper.x0;
  return (
    <div style={{ position: 'absolute', left: (width - 1080 * k) / 2, top: (height - 1080 * k) / 2, width: 1080, height: 1080, overflow: 'hidden', transformOrigin: '0 0', transform: `scale(${k})` }}>
      <div style={{ position: 'absolute', left: 0, top: 0, width: 1080, height: 1080, transformOrigin: '540px 540px', transform: `translate(${dx}px,${dy}px) scale(${s})` }}>
        {x1 > C.paper.x0 + 3 ? (
          <svg width={1080} height={1080} style={{ position: 'absolute', left: 0, top: 0, overflow: 'visible', filter: 'drop-shadow(0px 6px 10px rgba(70,0,0,0.22))' }}>
            <path d={tear(x1, 9, 2.5, 11)} fill={C.paper.rim} />
            <path d={tear(x1, 5, 0, 57)} fill={C.paper.fill} />
          </svg>
        ) : null}
        {C.lines.map((ln, i) => (
          ln.words?.length ? (
            <WriteOn key={i} time={T} text={ln.text} start={ln.words[0].start} end={ln.words[ln.words.length - 1].end} words={ln.words}
              style={{ position: 'absolute', left: ln.x, top: ln.base - 0.8 * ln.size, fontFamily: C.hand.font, fontSize: ln.size, color: C.hand.color, lineHeight: 1, whiteSpace: 'pre', letterSpacing: C.hand.letterSpacing }} />
          ) : null
        ))}
        {C.envelopes.map((e, i) => {
          if (!e.path?.length) return null;
          const [x, y, sc, rot] = kf(T, e.path);
          return <div key={i} style={{ position: 'absolute', left: x, top: y, width: 0, height: 0, transform: `rotate(${rot}deg) scale(${sc})`, filter: 'drop-shadow(0px 6px 8px rgba(60,0,0,0.3))' }}>{envelope('e' + i)}</div>;
        })}
      </div>
    </div>
  );
};
const win = C.blur.find((b) => time >= b[0] && time <= b[1]);
return (
  <div style={{ position: 'absolute', left: 0, top: 0, width, height, overflow: 'hidden' }}>
    {win ? <MotionBlur time={time} render={scene} samples={win[2]} /> : scene(time)}
  </div>
);
}
