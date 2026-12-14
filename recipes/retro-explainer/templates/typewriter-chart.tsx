// size: 1080x1920
// Retro history explainer: "the result" beat. A green line draws down a dark chart, a dark-emerald-to-black fill rises
// under it, and two typewriter lines type on (the claim in grey-white, the result in green) with an underline that grows.
// A fast rotational whip-snap with motion blur lands as line two starts. Green means the fix worked; for a rise in
// danger, set colours to crimson and turn the line upward.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets (optional): grunge = a dark scratched or dusty texture. Without it, fine noise stands in.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, width, height, assets }) {
const CONFIG = {
  line1: 'THE DEATH RATE',
  line2: 'DROPPED DRAMATICALLY',
  type1: [0.27, 0.0364], // [start s, s per letter]: put line 1's first letter on the voice onset
  type2: [0.82, 0.043],
  font: 'Courier Prime', // light typewriter weight (400), not bold
  size: 70,
  textTop: 300, // px
  colour1: '#dcdcdc',
  colour2: '#38e84a',
  line: '#3dff52',
  fill: ['#22a42c', '#0f5e19', '#04210a', '#010702'], // top to bottom of the area fill
  // The chart line in px of a 1080x1920 frame, left to right. Starts high, falls away (the death rate dropping).
  points: [[0, 490], [110, 540], [200, 640], [260, 700], [290, 780], [330, 800], [360, 900], [420, 960], [520, 1010], [640, 1060], [720, 1100], [800, 1300], [900, 1520], [1000, 1740], [1080, 1900]],
  draw: [0.15, 0.7], // the line draws between these times
  fillIn: [0.6, 1.05],
  // Camera: [time, rotate deg, ease]. The default holds a 6 deg tilt, snaps to -12 and settles level (the whip-snap).
  rotate: [[0.25, 9], [0.72, 6], [0.82, -12, 1], [0.92, -4, 2], [1.55, 0]],
  snap: [0.72, 0.92], // MotionBlur runs across this window
  zoom: [[0.25, 1.35], [1.05, 1.12], [1.95, 1.0, 2]],
  spotlight: 0.26, // strength of the diagonal light from the top
};

const C = CONFIG;
const A = { position: 'absolute' };
const io = (x) => x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
const oc = (x) => 1 - Math.pow(1 - x, 3);
const kf = (t, keys) => { if (t <= keys[0][0]) return keys[0][1]; for (let i = 1; i < keys.length; i++) { if (t <= keys[i][0]) { const u = (t - keys[i - 1][0]) / (keys[i][0] - keys[i - 1][0]); const e = keys[i][2] === 1 ? u : keys[i][2] === 2 ? oc(u) : io(u); return keys[i - 1][1] + (keys[i][1] - keys[i - 1][1]) * e; } } return keys[keys.length - 1][1]; };
const k = Math.max(width / 1080, height / 1920);
const grunge = assets && assets.grunge;
const line = C.points.map((p) => p.join(',')).join(' ');
const first = C.points[0];
const poly = `${line} 1080,2200 -100,2200 -100,${first[1]}`;
let len = 0;
for (let i = 1; i < C.points.length; i++) len += Math.hypot(C.points[i][0] - C.points[i - 1][0], C.points[i][1] - C.points[i - 1][1]);
const n1 = time >= C.type1[0] ? Math.min(C.line1.length, Math.floor((time - C.type1[0]) / C.type1[1]) + 1) : 0;
const n2 = time >= C.type2[0] ? Math.min(C.line2.length, Math.floor((time - C.type2[0]) / C.type2[1]) + 1) : 0;
const textW = Math.max(C.line1.length, C.line2.length) * C.size * 0.6;

const chart = (t) => {
  const draw = kf(t, [[C.draw[0], 0], [C.draw[1], 1, 1]]);
  const fill = kf(t, [[C.fillIn[0], 0], [C.fillIn[1], 1]]);
  return (
    <div style={{ ...A, inset: 0, transformOrigin: '540px 900px', transform: `rotate(${kf(t, C.rotate)}deg) scale(${kf(t, C.zoom)})` }}>
      {grunge
        ? <img src={grunge.url} style={{ ...A, left: -300, top: -300, width: 1680, height: 2520, objectFit: 'cover', opacity: 0.45, filter: 'brightness(0.7) contrast(0.8) grayscale(1) blur(1.5px)' }} />
        : <svg width={1680} height={2520} style={{ ...A, left: -300, top: -300, opacity: 0.22 }}><filter id="g"><feTurbulence type="fractalNoise" baseFrequency="0.7" numOctaves={3} seed={4} /><feColorMatrix type="saturate" values="0" /></filter><rect width={1680} height={2520} filter="url(#g)" /></svg>}
      <div style={{ ...A, left: -300, top: -300, width: 1680, height: 2520, background: `linear-gradient(118deg, rgba(255,255,255,0) 22%, rgba(255,255,255,${C.spotlight * 0.75}) 34%, rgba(255,255,255,${C.spotlight}) 42%, rgba(255,255,255,0) 58%)` }} />
      <svg width={1080} height={1920} style={{ ...A, left: 0, top: 0, overflow: 'visible' }}>
        <defs><linearGradient id="gf" x1="0" y1="0" x2="0" y2="1">{C.fill.map((c, i) => <stop key={i} offset={i / (C.fill.length - 1)} stopColor={c} />)}</linearGradient></defs>
        <polygon points={poly} fill="url(#gf)" opacity={0.9 * fill} />
        <polyline points={line} fill="none" stroke={C.line} strokeWidth={4} strokeDasharray={len} strokeDashoffset={len * (1 - draw)} style={{ filter: `drop-shadow(0 0 10px ${C.line})` }} />
      </svg>
      <div style={{ ...A, left: -300, top: 300, width: 1300, height: 2000, opacity: fill, background: 'radial-gradient(ellipse at 0% 100%, rgba(0,20,0,0.55), rgba(0,0,0,0) 70%)' }} />
    </div>
  );
};

return (
  <div style={{ ...A, left: 0, top: 0, width, height, overflow: 'hidden', background: '#121314' }}>
    <div style={{ ...A, left: (width - 1080 * k) / 2, top: (height - 1920 * k) / 2, width: 1080, height: 1920, transformOrigin: '0 0', transform: `scale(${k})`, overflow: 'hidden' }}>
      {time > C.snap[0] - 0.05 && time < C.snap[1] + 0.05 ? <MotionBlur time={time} samples={24} render={chart} /> : chart(time)}
      <div style={{ ...A, left: 0, top: C.textTop, width: 1080, display: 'flex', flexDirection: 'column', alignItems: 'center', fontFamily: `${C.font}, Courier, monospace`, fontWeight: 400, fontSize: C.size, lineHeight: 1.0 }}>
        <div style={{ color: C.colour1, whiteSpace: 'pre', width: textW, textAlign: 'center', textShadow: '0 0 6px rgba(255,255,255,0.25)' }}>{C.line1.slice(0, n1) || ' '}</div>
        <div style={{ color: C.colour2, whiteSpace: 'pre', width: textW, textAlign: 'left', marginTop: 4, textShadow: `0 0 8px ${C.colour2}59` }}>{C.line2.slice(0, n2) || ' '}</div>
        <div style={{ width: textW, height: 3, marginTop: 8, background: '#e8e8e8', transformOrigin: '0 0', transform: `scaleX(${Math.max(0.12, n2 / C.line2.length)})`, opacity: n2 > 0 ? 0.9 : 0 }} />
      </div>
      <div style={{ ...A, inset: 0, background: 'radial-gradient(ellipse at 50% 40%, rgba(0,0,0,0) 50%, rgba(0,0,0,0.45))' }} />
    </div>
  </div>
);
}
