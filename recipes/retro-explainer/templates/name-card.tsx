// size: 1080x1920
// Retro history explainer: the name card. The camera rolls level onto a three-quarter-length portrait in a moody, warm
// period room, a torn black paper banner with the name in crimson unfurls across the chest, and the shot exits with a
// counter-clockwise zoom-blur pull-out.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets: room = a dim period interior (library, study), portrait = the person (use matte: true on a photo or video so
// only the person shows), desk = optional out-of-focus antique desk for the foreground. Without assets, warm gradients
// and a dark silhouette stand in.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, width, height, assets }) {
const CONFIG = {
  name: 'Ignaz Semmelweis',
  nameColor: '#e0262b',
  font: 'Old Standard TT',
  nameSize: 46, // px. Long names: lower it so the name keeps 30 px of black paper each side.
  banner: { x: 630, y: 1060, w: 480, h: 116, tilt: -2, at: 1.08, unroll: 0.27 }, // centre px; chest height, not the belly
  roll: [18, 0, 0.1, 0.98], // [start deg, end deg, start s, end s]: the camera rolls level
  push: [[0.05, 1.7], [0.55, 1.35], [0.98, 1.06], [1.28, 1.0, 2]], // camera scale keys [s, scale, ease]
  exit: [2.28, 2.52], // [start, end] of the pull-out; null to hold
  exitSpin: -8, // degrees during the pull-out (counter-clockwise)
  pivot: [620, 640], // px the camera turns around: the person's face
  portrait: { x: 130, y: 330, w: 1000 }, // px; three-quarter length, head in the upper third
  roomFilter: 'blur(5px) brightness(0.72) saturate(1.7) sepia(0.55) contrast(1.15) hue-rotate(-10deg)',
  portraitFilter: 'brightness(0.98) contrast(1.12) sepia(0.12)',
  seed: 7, // changes the torn edge
};

const C = CONFIG;
const A = { position: 'absolute' };
const io = (x) => x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
const oc = (x) => 1 - Math.pow(1 - x, 3);
const kf = (t, keys) => { if (t <= keys[0][0]) return keys[0][1]; for (let i = 1; i < keys.length; i++) { if (t <= keys[i][0]) { const u = (t - keys[i - 1][0]) / (keys[i][0] - keys[i - 1][0]); const e = keys[i][2] === 1 ? u : keys[i][2] === 2 ? oc(u) : io(u); return keys[i - 1][1] + (keys[i][1] - keys[i - 1][1]) * e; } } return keys[keys.length - 1][1]; };
const k = Math.max(width / 1080, height / 1920);
const room = assets && assets.room;
const person = assets && assets.portrait;
const desk = assets && assets.desk;
const B = C.banner;

// An irregular torn edge: jittered points along the top and bottom of the strip, in percent.
const hash = (i) => { const s = Math.sin(i * 127.1 + C.seed * 311.7) * 43758.5453; return s - Math.floor(s); };
const torn = (inset, salt) => {
  const n = 28;
  const top = [];
  const bottom = [];
  for (let i = 0; i <= n; i++) {
    const x = (i / n) * 100;
    top.push(`${x.toFixed(1)}% ${(inset + hash(i + salt) * 14).toFixed(1)}%`);
    bottom.push(`${(100 - x).toFixed(1)}% ${(100 - inset - hash(i + salt + 50) * 14).toFixed(1)}%`);
  }
  return `polygon(${top.join(', ')}, ${bottom.join(', ')})`;
};
const paper = torn(0, 0);
const ink = torn(8, 100);

const scene = (t) => {
  const rot = kf(t, [[C.roll[2], C.roll[0]], [C.roll[3], C.roll[1]]]);
  let sc = kf(t, C.push);
  let spin = 0;
  let blur = 0;
  if (C.exit) {
    const x = Math.max(0, Math.min(1, (t - C.exit[0]) / (C.exit[1] - C.exit[0])));
    sc *= 1 + 0.4 * x * x;
    spin = C.exitSpin * x * x;
    blur = 14 * x * x;
  }
  const lab = kf(t, [[B.at, 0], [B.at + B.unroll, 1, 2]]);
  const deskY = kf(t, [[0.75, 260], [1.15, 0, 2]]);
  return (
    <div style={{ ...A, inset: 0, overflow: 'hidden', background: '#2a1a10' }}>
      <div style={{ ...A, inset: 0, transformOrigin: `${C.pivot[0]}px ${C.pivot[1]}px`, transform: `rotate(${rot + spin}deg) scale(${sc})`, filter: blur > 0.05 ? `blur(${blur}px)` : 'none' }}>
        {room
          ? <img src={room.url} style={{ ...A, left: -200, top: -150, width: 1480, height: 2220, objectFit: 'cover', filter: C.roomFilter }} />
          : <div style={{ ...A, left: -200, top: -150, width: 1480, height: 2220, background: 'radial-gradient(ellipse at 55% 35%, #8a5a30, #3a2212 55%, #1a0e06)' }} />}
        <div style={{ ...A, left: -200, top: -150, width: 1480, height: 2220, background: 'radial-gradient(ellipse at 60% 40%, transparent 40%, rgba(20,8,0,0.55))' }} />
        {person
          ? <img src={person.url} style={{ ...A, left: C.portrait.x, top: C.portrait.y, width: C.portrait.w, filter: C.portraitFilter && C.portraitFilter !== 'none' ? `${C.portraitFilter} drop-shadow(0px 20px 30px rgba(10,4,0,0.5))` : 'drop-shadow(0px 20px 30px rgba(10,4,0,0.5))' }} />
          : <div style={{ ...A, left: C.portrait.x + 230, top: C.portrait.y + 60, width: 540, height: 1500, borderRadius: '270px 270px 40px 40px', background: 'linear-gradient(#1b1512, #0b0807)' }} />}
        {desk ? <img src={desk.url} style={{ ...A, left: -120, top: 1380 + deskY, width: 760, height: 620, objectFit: 'cover', filter: 'blur(9px) brightness(0.8) sepia(0.3)' }} /> : null}
        {lab > 0 ? (
          <div style={{ ...A, left: B.x - B.w / 2, top: B.y - B.h / 2, width: B.w, height: B.h, transform: `rotate(${B.tilt}deg)`, clipPath: `inset(0px ${(1 - lab) * 100}% 0px 0px)` }}>
            <div style={{ ...A, inset: 0, background: '#f1ede4', clipPath: paper }} />
            <div style={{ ...A, left: 8, top: 9, right: 8, bottom: 9, background: '#141414', clipPath: ink }} />
            <div style={{ ...A, inset: 0, display: 'flex', alignItems: 'center', justifyContent: 'center', whiteSpace: 'nowrap', fontFamily: `${C.font}, Georgia, serif`, fontWeight: 700, fontSize: C.nameSize, color: C.nameColor, letterSpacing: 0.5 }}>{C.name}</div>
          </div>
        ) : null}
      </div>
    </div>
  );
};

return (
  <div style={{ ...A, left: 0, top: 0, width, height, overflow: 'hidden' }}>
    <div style={{ ...A, left: (width - 1080 * k) / 2, top: (height - 1920 * k) / 2, width: 1080, height: 1920, transformOrigin: '0 0', transform: `scale(${k})`, overflow: 'hidden' }}>
      {C.exit && time > C.exit[0] - 0.05 && time < C.exit[1] + 0.05 ? <MotionBlur time={time} samples={16} render={scene} /> : scene(time)}
    </div>
  </div>
);
}
