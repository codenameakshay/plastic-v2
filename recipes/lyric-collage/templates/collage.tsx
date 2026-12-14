// size: 1080x1080
// Lyric collage reel: stock cut-outs (person, sofa, props) stacked on one camera that pushes in, tilts and
// finally rotates. Items can slide or drop in, and a drop can be motion-blurred along its path.
// Edit CONFIG. Times are seconds from the start of THIS clip (place it at 0 for song times).
// Images come from the project's media: add them to a code item with assets { name: mediaId } and use
// the name in `asset`. A missing asset draws a labelled placeholder so the layout can be checked early.
import { MotionBlur } from 'plastic/motion';
export default function Graphic({ time, width, height, assets }) {
const CONFIG = {
  // Camera keyframes on the whole collage. s scale, x/y pan px, r rotation degrees.
  // ease: 'd' cubic in-out (default), 'q' quad in-out, 'o' ease-out, 'i' ease-in, 'l' linear. The ease applies to the segment ending here.
  camera: [
    { t: 0, s: 1.05, x: 10, y: 0, r: 0 },
    { t: 0.62, s: 1, x: 0, y: 0, r: 0, ease: 'o' },
    { t: 5, s: 1.6, x: -120, y: -20, r: 0, ease: 'o' },
    { t: 8.4, s: 1, x: 0, y: 0, r: 0 },
    { t: 10.2, s: 1.02, x: 0, y: 0, r: 0, ease: 'l' },
    { t: 11.4, s: 1.06, x: -17, y: 0, r: 27, ease: 'q' }, // the closing clockwise turn
  ],
  // Layers bottom to top. x, y, w (h optional, keeps the aspect) in 1080 px. rot degrees.
  // enter: { type: 'drop'|'up'|'left'|'right'|'pop'|'fade', at, dur, dist } (dist in px, default 1100).
  // filter: any CSS filter, for example a sepia tint to pull a photo toward the palette.
  items: [
    { asset: 'sofa', x: 368, y: 445, w: 405, filter: 'sepia(0.8) saturate(1.3) hue-rotate(-14deg) drop-shadow(0px 8px 10px rgba(60,0,0,0.3))' },
    { asset: 'crate', x: 282, y: 588, w: 168, filter: 'drop-shadow(0px 6px 8px rgba(60,0,0,0.35))' },
    { asset: 'person', x: 272, y: 12, w: 330, filter: 'drop-shadow(0px 10px 12px rgba(50,0,0,0.35))', enter: { type: 'drop', at: 1.0, dur: 0.35, dist: 955 } },
  ],
  // Flat off-white five-point stars: x, y, radius, the time each pops in.
  stars: [[195, 155, 46, 0.2], [985, 880, 42, 0.3]],
  starColor: '#EFEAE5',
  // Windows where the scene is drawn through MotionBlur: [from, to, samples]. Use it for fast moves only.
  // About 1 sample per 8 px moved per frame: 16 to 24 for a drop, 32+ for a whip.
  blur: [[0.98, 1.4, 20]],
  fadeOut: null, // [from, to] seconds, to fade the collage out
};

const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
const EZ = { d: (x) => (x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2), o: (x) => 1 - Math.pow(1 - x, 3), i: (x) => x * x * x, l: (x) => x, q: (x) => (x < 0.5 ? 2 * x * x : 1 - Math.pow(-2 * x + 2, 2) / 2) };
const C = CONFIG;
const k = Math.min(width, height) / 1080;
const ox = (width - 1080 * k) / 2;
const oy = (height - 1080 * k) / 2;

const cam = (T) => {
  const K = C.camera;
  if (!K.length) return { s: 1, x: 0, y: 0, r: 0 };
  if (T <= K[0].t) return K[0];
  for (let i = 0; i < K.length - 1; i++) {
    const a = K[i], b = K[i + 1];
    if (T <= b.t) {
      if (b.t <= a.t) return b;
      const f = (EZ[b.ease || 'd'] || EZ.d)(clamp((T - a.t) / (b.t - a.t), 0, 1));
      const m = (key) => a[key] + (b[key] - a[key]) * f;
      return { s: m('s'), x: m('x'), y: m('y'), r: m('r') };
    }
  }
  return K[K.length - 1];
};
const star = (R) => Array.from({ length: 10 }, (_, i) => { const a = -Math.PI / 2 + i * Math.PI / 5; const q = i % 2 ? R * 0.45 : R; return `${(q * Math.cos(a)).toFixed(1)},${(q * Math.sin(a)).toFixed(1)}`; }).join(' ');

const scene = (T) => {
  const c = cam(T);
  return (
    <div style={{ position: 'absolute', left: ox, top: oy, width: 1080, height: 1080, overflow: 'hidden', transformOrigin: '0 0', transform: `scale(${k})` }}>
      <div style={{ position: 'absolute', left: 0, top: 0, width: 1080, height: 1080, transformOrigin: '540px 540px',
        transform: `translate(${c.x}px,${c.y}px) rotate(${c.r}deg) scale(${c.s})` }}>
        {C.stars.map((s, i) => {
          const e = EZ.o(clamp((T - s[3]) / 0.4, 0, 1));
          return e > 0 ? <svg key={'s' + i} width={s[2] * 2 + 20} height={s[2] * 2 + 20} style={{ position: 'absolute', left: s[0] - s[2] - 10, top: s[1] - s[2] - 10 }}>
            <polygon points={star(s[2])} transform={`translate(${s[2] + 10},${s[2] + 12}) scale(${e})`} fill={C.starColor} stroke={C.starColor} strokeWidth={10} strokeLinejoin="round" /></svg> : null;
        })}
        {C.items.map((it, i) => {
          const en = it.enter;
          if (en && T < en.at) return null;
          const p = en ? EZ.o(clamp((T - en.at) / (en.dur || 0.4), 0, 1)) : 1;
          const dist = en ? (en.dist ?? 1100) : 0;
          const d = en ? { drop: [0, -dist], up: [0, dist], left: [-dist, 0], right: [dist, 0] }[en.type] || [0, 0] : [0, 0];
          const a = assets && assets[it.asset];
          const h = it.h ?? (a ? it.w * a.height / a.width : it.w * 0.75);
          const sc = en && en.type === 'pop' ? 0.3 + 0.7 * p : 1;
          return (
            <div key={i} style={{ position: 'absolute', left: it.x + d[0] * (1 - p), top: it.y + d[1] * (1 - p), width: it.w, height: h,
              opacity: en && (en.type === 'fade' || en.type === 'pop') ? p : 1, transform: `rotate(${it.rot || 0}deg) scale(${sc})`, filter: it.filter }}>
              {a ? <img src={a.url} style={{ width: '100%', height: '100%', display: 'block' }} />
                : <div style={{ width: '100%', height: '100%', background: 'rgba(239,234,229,0.25)', border: '2px dashed #EFEAE5', color: '#EFEAE5', font: '600 22px Poppins, sans-serif', display: 'flex', alignItems: 'center', justifyContent: 'center' }}>{it.asset}</div>}
            </div>
          );
        })}
      </div>
    </div>
  );
};
const win = C.blur.find((b) => time >= b[0] && time <= b[1]);
const fade = C.fadeOut ? (C.fadeOut[1] > C.fadeOut[0] ? 1 - clamp((time - C.fadeOut[0]) / (C.fadeOut[1] - C.fadeOut[0]), 0, 1) : (time >= C.fadeOut[0] ? 0 : 1)) : 1;
return (
  <div style={{ position: 'absolute', left: 0, top: 0, width, height, overflow: 'hidden', opacity: fade }}>
    {win ? <MotionBlur time={time} render={scene} samples={win[2]} /> : scene(time)}
  </div>
);
}
