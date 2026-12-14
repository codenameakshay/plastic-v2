// size: 1080x1920
// Retro history explainer: the clipboard beat. A clipboard sweeps in from the lower right onto dark walnut planks with a
// diagonal motion blur, settles, then turns slowly counter-clockwise while the title lands one word at a time, each word
// its own reveal on its voice onset. Optional exit: a vertical whip-pan up with motion blur into the next scene.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets (optional): wood = a walnut plank photo, clip = a photographic metal clipboard cut-out (PNG with transparency,
// the board fills the image). Without them, drawn planks and a drawn board stand in.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, width, height, assets }) {
const CONFIG = {
  font: 'Rammetto One',
  size: 80,
  // One row per line, words in order. at = voice onset. Danger word in crimson.
  lines: [
    [{ text: 'DOCTORS', at: 0.75, color: '#3c3c3e' }],
    [{ text: 'REJECTED', at: 0.99, color: '#e1262c' }],
    [{ text: 'HIS', at: 1.19, color: '#2b2b2d' }, { text: 'IDEA.', at: 1.32, color: '#2b2b2d' }],
  ],
  reveal: 0.22, // s each word takes to fade and unblur
  // Clipboard pose keys [time, x, y, rotate deg, scale]. Enters from lower right, lands at 0.89, then drifts CCW.
  pose: [[0.34, 1150, 1750, 30, 0.87], [0.75, 720, 1050, 8, 0.87], [0.89, 600, 1000, -3, 0.87], [1.52, 560, 1000, -5, 0.87], [1.82, 560, 1030, -8, 0.85], [2.02, 575, 1115, -11, 0.83]],
  entryBlur: [0.34, 0.6], // MotionBlur window for the sweep in
  exit: [2.05, 2.75], // vertical whip-pan up; null to hold
  woodAngle: -30, // walnut planks run at this angle
  woodTint: '#5a2c12', // multiply tint over a grey plank photo: dark walnut, not orange
};

const C = CONFIG;
const A = { position: 'absolute' };
const io = (x) => x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
const oc = (x) => 1 - Math.pow(1 - x, 3);
const kf = (t, keys) => { if (t <= keys[0][0]) return keys[0][1]; for (let i = 1; i < keys.length; i++) { if (t <= keys[i][0]) { const u = (t - keys[i - 1][0]) / (keys[i][0] - keys[i - 1][0]); const e = keys[i][2] === 1 ? u : keys[i][2] === 2 ? oc(u) : io(u); return keys[i - 1][1] + (keys[i][1] - keys[i - 1][1]) * e; } } return keys[keys.length - 1][1]; };
const pose = (t, j) => kf(t, C.pose.map((p, i) => [p[0], p[j], i < 3 ? 2 : 0]));
const k = Math.max(width / 1080, height / 1920);
const wood = assets && assets.wood;
const clip = assets && assets.clip;
const lineH = C.size * 1.05;

const scene = (t) => {
  const ed = C.exit ? C.exit[1] - C.exit[0] : 0;
  const camY = C.exit && ed > 0 ? kf(t, [[C.exit[0], 0], [C.exit[0] + ed * (0.17 / 0.7), 380, 1], [C.exit[0] + ed * (0.32 / 0.7), 1380, 1], [C.exit[1], 1925, 2]]) : 0;
  const cx = pose(t, 1);
  const cy = pose(t, 2);
  return (
    <div style={{ ...A, inset: 0, transform: `translateY(${camY}px)` }}>
      <div style={{ ...A, inset: 0, overflow: 'hidden', isolation: 'isolate', background: '#3b1d0c' }}>
        <div style={{ ...A, left: -500, top: -500, width: 2080, height: 2920, transform: `rotate(${C.woodAngle}deg)` }}>
          {wood
            ? <img src={wood.url} style={{ ...A, left: 0, top: 0, width: 2080, height: 2920, objectFit: 'cover', filter: 'grayscale(1) contrast(1.5) brightness(0.9)' }} />
            : <div style={{ ...A, inset: 0, background: 'repeating-linear-gradient(90deg, #7a5a40 0px, #8c6a4c 40px, #6a4a32 90px, #806048 150px, #5a3c26 178px, #2a1a10 180px, #7a5a40 182px)' }} />}
        </div>
        <div style={{ ...A, inset: 0, background: C.woodTint, mixBlendMode: 'multiply' }} />
        <div style={{ ...A, inset: 0, background: 'linear-gradient(125deg, rgba(255,200,140,0.18) 10%, rgba(255,200,140,0) 50%)' }} />
        <div style={{ ...A, inset: 0, background: 'radial-gradient(ellipse at 45% 40%, rgba(0,0,0,0) 45%, rgba(20,5,0,0.55))' }} />
      </div>
      {t > C.pose[0][0] ? (
        <div style={{ ...A, left: cx, top: cy, width: 0, height: 0, transform: `rotate(${pose(t, 3)}deg) scale(${pose(t, 4)})` }}>
          {clip
            ? <img src={clip.url} style={{ ...A, left: -470, top: -690, width: 940, height: 1380, objectFit: 'fill', filter: 'drop-shadow(0px 18px 22px rgba(0,0,0,0.6))' }} />
            : <div style={{ ...A, left: -430, top: -640, width: 860, height: 1300, borderRadius: 26, background: 'linear-gradient(135deg, #3a2a1e, #1c140e)', boxShadow: '0 18px 40px rgba(0,0,0,0.6)' }} />}
          <div style={{ ...A, left: -372, top: -552, width: 744, height: 1150, background: '#f6f5f1', boxShadow: 'inset 0 0 30px rgba(0,0,0,0.12)' }} />
          {clip ? null : <div style={{ ...A, left: -125, top: -612, width: 250, height: 74, borderRadius: 12, background: 'linear-gradient(#e9eaec, #9ea2a8 55%, #d7d9dc)', boxShadow: '0 4px 8px rgba(0,0,0,0.45)' }} />}
          <div style={{ ...A, left: -372, top: -250, width: 744, display: 'flex', flexDirection: 'column', alignItems: 'center', fontFamily: `${C.font}, Inter, sans-serif`, fontSize: C.size, lineHeight: 1 }}>
            {C.lines.map((row, i) => (
              <div key={i} style={{ height: lineH, display: 'flex', gap: C.size * 0.3, whiteSpace: 'nowrap' }}>
                {row.map((w, j) => {
                  const o = Math.max(0, Math.min(1, (t - w.at) / C.reveal));
                  return <span key={j} style={{ color: w.color, opacity: o, filter: o < 1 ? `blur(${(1 - o) * 8}px)` : 'none' }}>{w.text}</span>;
                })}
              </div>
            ))}
          </div>
        </div>
      ) : null}
    </div>
  );
};

const moving = (time > C.entryBlur[0] - 0.05 && time < C.entryBlur[1]) || (C.exit && time > C.exit[0] - 0.05 && time < C.exit[1] + 0.05);
return (
  <div style={{ ...A, left: 0, top: 0, width, height, overflow: 'hidden', background: '#2a1408' }}>
    <div style={{ ...A, left: (width - 1080 * k) / 2, top: (height - 1920 * k) / 2, width: 1080, height: 1920, transformOrigin: '0 0', transform: `scale(${k})`, overflow: 'hidden' }}>
      {moving ? <MotionBlur time={time} samples={32} render={scene} /> : scene(time)}
    </div>
  </div>
);
}
