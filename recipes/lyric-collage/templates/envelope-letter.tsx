// size: 1080x1080
// Lyric collage reel: an open ivory V-fold envelope with a cream letter. The camera slides in, pushes in
// smoothly, a handwritten line writes on with a pen whose nib rides the ink (writeOnPen), then the camera
// zooms straight through the letter until warm cream fills the frame (hard-cut to the next scene on that frame).
// Edit CONFIG. Times are seconds from the start of THIS clip (place it at 0 for song times).
// Keyframe rows are [time, value..., ease?]; ease 'd' in-out (default), 'o' out, 'i' in, 'l' linear.
import { MotionBlur, WriteOn, writeOnPen } from 'plastic/motion';
export default function Graphic({ time, width, height }) {
const CONFIG = {
  text: 'a line of the song',
  words: [{ start: 1.0, end: 1.7 }, { start: 1.8, end: 2.0 }, { start: 2.1, end: 2.5 }, { start: 2.6, end: 3.5 }], // one per word
  hand: { font: 'Cedarville Cursive', size: 66, color: '#2b2723', letterSpacing: '3px', x: 330, base: 400 }, // base = baseline y in 1080 px
  // Camera: rows [time, scale, focusX, focusY, ease?]. The focus point is kept at the frame centre.
  // Keep the push smooth (no stall, no lurch), then a fast ease-in zoom that ends inside the letter.
  camera: [[0, 1.0, 560, 520], [1.0, 1.0, 560, 520], [2.6, 1.6, 640, 470, 'd'], [3.7, 1.7, 640, 480, 'l'], [4.0, 14, 560, 520, 'i']],
  slideIn: { dur: 0.6, from: 1000 }, // the camera enters from the right (whip), px. dur 0 turns it off
  penAway: 3.7, // the pen leaves the page from here
  letter: '#f5ecde', // warm cream. Stays fully opaque until the cut.
  blur: [[0, 0.7, 12], [3.7, 4.2, 20]], // [from, to, samples]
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
const H = C.hand;
const hasWords = Boolean(C.words?.length);
const line = { text: C.text, start: hasWords ? C.words[0].start : 0, end: hasWords ? C.words[C.words.length - 1].end : 0, words: C.words || [],
  style: { position: 'absolute', left: H.x, top: H.base - 0.8 * H.size, fontFamily: H.font, fontSize: H.size, color: H.color, lineHeight: 1, whiteSpace: 'pre', letterSpacing: H.letterSpacing } };

const pen = (x, y) => (
  <svg width={10} height={10} style={{ position: 'absolute', left: x, top: y, overflow: 'visible', filter: 'drop-shadow(5px 9px 7px rgba(0,0,0,0.25))' }}>
    <g transform="rotate(-48)">
      <polygon points="0,0 24,-6 34,-6 34,6 24,6" fill="#cfcfcf" /><polygon points="0,0 18,-3 18,3" fill="#3a3a3a" />
      <rect x={34} y={-7} width={40} height={14} rx={3} fill="#171717" /><rect x={74} y={-9} width={8} height={18} fill="#d4d4d4" />
      <rect x={82} y={-11} width={262} height={22} rx={11} fill="#111" /><rect x={92} y={-7} width={240} height={3} rx={1.5} fill="rgba(255,255,255,0.28)" />
    </g>
  </svg>
);

const scene = (T) => {
  const [s = 1, fx = 540, fy = 540] = kf(T, C.camera);
  const slide = C.slideIn.dur > 0 ? C.slideIn.from * (1 - EZ.o(clamp(T / C.slideIn.dur, 0, 1))) : 0;
  const dx = -s * (fx - 540) + slide, dy = -s * (fy - 540);
  const p = hasWords ? writeOnPen({ time: T, ...line }) : { x: 0, y: 0.8 * H.size, writing: false };
  const wob = T < C.penAway - 0.15 ? 1 : 0;
  const away = clamp((T - C.penAway) / 0.4, 0, 1);
  const px = H.x + p.x + 6 + 2.5 * Math.sin(T * 29) * wob + away * 520;
  const py = H.base - 0.8 * H.size + p.y - 4 - (p.writing ? 0 : 5) + 3 * Math.sin(T * 41 + 1) * wob - away * 330;
  return (
    <div style={{ position: 'absolute', left: (width - 1080 * k) / 2, top: (height - 1080 * k) / 2, width: 1080, height: 1080, overflow: 'hidden', transformOrigin: '0 0', transform: `scale(${k})` }}>
      <div style={{ position: 'absolute', left: 0, top: 0, width: 1080, height: 1080, transformOrigin: '540px 540px', transform: `translate(${dx}px,${dy}px) scale(${s})` }}>
        <div style={{ position: 'absolute', left: 120, top: 410, width: 896, height: 590, boxShadow: '0px 24px 40px rgba(60,0,0,0.35)' }} />
        <svg width={1080} height={1080} style={{ position: 'absolute', left: 0, top: 0, overflow: 'visible' }}>
          <defs>
            <linearGradient id="fl" x1="0" y1="1" x2="0" y2="0"><stop offset="0" stopColor="#d9d0c4" /><stop offset="1" stopColor="#e9e2d8" /></linearGradient>
            <radialGradient id="lt" cx="0.49" cy="0.45" r="0.7"><stop offset="0" stopColor={C.letter} /><stop offset="0.6" stopColor={C.letter} /><stop offset="1" stopColor="#e8d6bd" /></radialGradient>
          </defs>
          <rect x={120} y={410} width={896} height={590} fill="#dcd4c8" />
          <polygon points="120,410 1016,410 568,72" fill="url(#fl)" />
          <rect x={190} y={160} width={754} height={800} fill="url(#lt)" />
        </svg>
        {hasWords ? <WriteOn time={T} {...line} /> : null}
        <svg width={1080} height={1080} style={{ position: 'absolute', left: 0, top: 0, overflow: 'visible', filter: 'drop-shadow(0px -3px 5px rgba(80,40,0,0.15))' }}>
          <defs>
            <linearGradient id="pl" x1="0" y1="0" x2="1" y2="0.6"><stop offset="0" stopColor="#e0d8cd" /><stop offset="1" stopColor="#ebe5dc" /></linearGradient>
            <linearGradient id="pr" x1="1" y1="0" x2="0" y2="0.6"><stop offset="0" stopColor="#dcd4c9" /><stop offset="1" stopColor="#e8e1d8" /></linearGradient>
            <linearGradient id="pb" x1="0" y1="1" x2="0" y2="0"><stop offset="0" stopColor="#e6dfd5" /><stop offset="1" stopColor="#efe9e1" /></linearGradient>
          </defs>
          <polygon points="120,410 570,670 120,1000" fill="url(#pl)" />
          <polygon points="1016,410 570,670 1016,1000" fill="url(#pr)" />
          <polygon points="120,1000 570,670 1016,1000" fill="url(#pb)" />
          <polyline points="120,410 570,670 1016,410" fill="none" stroke="rgba(120,110,100,0.25)" strokeWidth={2} />
        </svg>
        {away < 1 ? pen(px, py) : null}
      </div>
    </div>
  );
};
const win = C.blur.find((b) => time >= b[0] && time <= b[1]);
return (
  <div style={{ position: 'absolute', left: 0, top: 0, width, height, overflow: 'hidden', background: 'transparent' }}>
    {win ? <MotionBlur time={time} render={scene} samples={win[2]} /> : scene(time)}
  </div>
);
}
