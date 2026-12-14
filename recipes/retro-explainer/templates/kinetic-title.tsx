// size: 1080x1920
// Retro history explainer: the kinetic sliding title over sky and field. A row of heavy display words slides in from the
// right, slows under the voice, then whips left and settles on the last words. Each word fades in with a short blur; the row carries a real
// MotionBlur. Sky and grass scroll sideways with the row (parallax), saturated cyan sky over sunny green grass.
// Edit CONFIG only. Times are seconds from the start of THIS clip. Put each word's `at` on its voice onset.
// Assets (optional): sky = a sky photo or video, field = a grass field photo or video. Without them a gradient stands in.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, width, height, assets }) {
const CONFIG = {
  font: 'Rammetto One',
  size: 72, // px in a 1080-wide frame, before the row scale below
  ink: '#2b303b',
  accent: '#e3262b', // crimson for the danger or hero word
  words: [
    { text: 'DISCOVERED', at: 1.3, accent: true },
    { text: 'A', at: 1.92 },
    { text: 'SIMPLE', at: 2.0 },
    { text: 'HABIT', at: 2.3 },
    { text: 'THAT', at: 2.65 },
    { text: 'COULD', at: 2.9 },
    { text: 'SAVE', at: 3.22 },
    { text: 'LIVES', at: 3.55, accent: true },
  ],
  fade: 0.3, // s each word takes to fade and unblur
  rowY: 780, // px from the top of a 1920-high frame
  // x of the row's left edge [time, px, ease]. ease 1 = linear, 2 = ease-out, none = ease-in-out.
  // The defaults fit these 8 words and settle on COULD SAVE LIVES. For other words, set the last key so the
  // final 2-3 words sit inside the frame, and check the sheet.
  rowX: [[1.3, 1100], [1.8, 497, 1], [2.2, 205, 1], [3.2, -1100, 1], [3.85, -1600, 2]],
  rowScale: [[1.3, 1.6], [2.2, 1.55, 1], [3.2, 1.08], [3.8, 1.0]],
  horizon: 1180, // px where grass meets sky
  pan: 22, // px per second the sky and grass drift
  skyFilter: 'saturate(2.1) brightness(0.92) contrast(1.15) hue-rotate(-6deg)',
  fieldFilter: 'saturate(1.6) brightness(1.08) contrast(1.05)',
  blurSamples: 24,
};

const C = CONFIG;
const A = { position: 'absolute' };
const io = (x) => x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
const oc = (x) => 1 - Math.pow(1 - x, 3);
const kf = (t, keys) => { if (t <= keys[0][0]) return keys[0][1]; for (let i = 1; i < keys.length; i++) { if (t <= keys[i][0]) { const u = (t - keys[i - 1][0]) / (keys[i][0] - keys[i - 1][0]); const e = keys[i][2] === 1 ? u : keys[i][2] === 2 ? oc(u) : io(u); return keys[i - 1][1] + (keys[i][1] - keys[i - 1][1]) * e; } } return keys[keys.length - 1][1]; };
const k = Math.max(width / 1080, height / 1920);
const sky = assets && assets.sky;
const field = assets && assets.field;
const drift = -time * C.pan;

const row = (t) => {
  const x = kf(t, C.rowX);
  const s = kf(t, C.rowScale);
  return (
    <div style={{ ...A, inset: 0, transformOrigin: `540px ${C.rowY + 20}px`, transform: `scale(${s})` }}>
      <div style={{ ...A, left: x, top: C.rowY, display: 'flex', whiteSpace: 'nowrap', fontFamily: `${C.font}, Inter, sans-serif`, fontSize: C.size, lineHeight: 1 }}>
        {C.words.map((w, i) => {
          const o = Math.max(0, Math.min(1, (t - w.at) / C.fade));
          return <span key={i} style={{ color: w.accent ? C.accent : C.ink, marginRight: C.size * 0.4, opacity: o, filter: o < 1 ? `blur(${(1 - o) * 10}px)` : 'none' }}>{w.text}</span>;
        })}
      </div>
    </div>
  );
};

return (
  <div style={{ ...A, left: 0, top: 0, width, height, overflow: 'hidden', background: '#8cc8f2' }}>
    <div style={{ ...A, left: (width - 1080 * k) / 2, top: (height - 1920 * k) / 2, width: 1080, height: 1920, transformOrigin: '0 0', transform: `scale(${k})`, overflow: 'hidden' }}>
      <div style={{ ...A, inset: 0, background: `linear-gradient(#2a86dc 0px, #8cc8f2 ${C.horizon - 160}px, #a8d6f2 ${C.horizon}px, #4f9a2e ${C.horizon + 2}px, #3f8a22 1920px)` }} />
      {sky ? (
        <div style={{ ...A, left: 0, top: 0, width: 1080, height: C.horizon + 40, overflow: 'hidden', maskImage: `linear-gradient(#000 ${C.horizon - 160}px, transparent ${C.horizon + 40}px)`, WebkitMaskImage: `linear-gradient(#000 ${C.horizon - 160}px, transparent ${C.horizon + 40}px)` }}>
          <img src={sky.url} style={{ ...A, left: -400 + drift, top: -60, width: 2200, height: C.horizon + 200, objectFit: 'cover', filter: C.skyFilter }} />
        </div>
      ) : null}
      {field ? (
        <div style={{ ...A, left: 0, top: C.horizon - 20, width: 1080, height: 1940 - C.horizon, overflow: 'hidden', maskImage: 'linear-gradient(transparent 0px, #000 24px)', WebkitMaskImage: 'linear-gradient(transparent 0px, #000 24px)' }}>
          <img src={field.url} style={{ ...A, left: -400 + drift * 1.6, top: 0, width: 2200, height: 1940 - C.horizon, objectFit: 'cover', filter: C.fieldFilter }} />
        </div>
      ) : null}
      <div style={{ ...A, inset: 0 }}><MotionBlur time={time} samples={C.blurSamples} render={row} /></div>
    </div>
  </div>
);
}
