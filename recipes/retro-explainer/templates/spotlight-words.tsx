// size: 1080x1920
// Retro history explainer: the moral. One italic serif word at a time on tilted graph paper, each word replacing the last
// on its voice onset, while the camera rolls from a steep tilt to level and a triangular spotlight (sharp apex at the top)
// darkens the sides. Soft diagonal window shadows drift across. A hand rises from the bottom edge, and the shot racks out
// of focus before the hard cut.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets (optional): hand = a rising open hand, palm up (stock video or photo with matte: true; warm natural skin, whole
// thumb and forearm). Without it, no hand is drawn. The graph paper is drawn, so it has no tile seams.
export default function Graphic({ time, width, height, assets }) {
const CONFIG = {
  font: 'Playfair Display',
  size: 92,
  ink: '#151515',
  words: [
    { text: 'he', at: 0.0 }, { text: 'discovered', at: 0.17 }, { text: 'that', at: 0.67 }, { text: 'clean', at: 1.0 },
    { text: 'hands', at: 1.23 }, { text: 'could', at: 1.83 }, { text: 'save', at: 2.0 }, { text: 'lives.', at: 2.5 },
  ],
  pop: 0.07, // s of blur as each word lands
  // Word position keys [time, x, y, rotate deg, scale]: the camera rolls from 22 deg to level.
  path: [[0, 620, 852, 22, 0.9], [0.2, 620, 800, 18, 1.05], [0.7, 620, 713, 8, 0.85], [1.25, 594, 675, 3, 0.78], [1.9, 578, 664, 1, 0.75], [2.2, 567, 648, -2, 0.74], [3.06, 567, 646, -2, 0.72]],
  spotlight: [0.65, 1.3, 0.85], // [start, full at, strength]
  hand: { at: 1.33, w: 900, from: 2000, to: 830 }, // rises from y `from` to y `to` (px of the hand's top)
  rack: [2.8, 2.97], // focus racks out over this window; cut at its end
};

const C = CONFIG;
const A = { position: 'absolute' };
const io = (x) => x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
const oc = (x) => 1 - Math.pow(1 - x, 3);
const kf = (t, keys) => { if (t <= keys[0][0]) return keys[0][1]; for (let i = 1; i < keys.length; i++) { if (t <= keys[i][0]) { const u = (t - keys[i - 1][0]) / (keys[i][0] - keys[i - 1][0]); const e = keys[i][2] === 1 ? u : keys[i][2] === 2 ? oc(u) : io(u); return keys[i - 1][1] + (keys[i][1] - keys[i - 1][1]) * e; } } return keys[keys.length - 1][1]; };
const at = (j) => kf(time, C.path.map((p) => [p[0], p[j]]));
const k = Math.max(width / 1080, height / 1920);
const hand = assets && assets.hand;
let w = C.words[0];
for (const x of C.words) if (time >= x.at) w = x;
const wb = Math.max(kf(time, [[0, 6], [0.12, 4], [0.2, 0]]), Math.max(0, 1 - (time - w.at) / C.pop) * 5);
const dk = kf(time, [[C.spotlight[0], 0], [C.spotlight[1], C.spotlight[2]]]);
const lens = kf(time, [[C.rack[0], 0], [C.rack[1], 9]]);
const hy = kf(time, [[C.hand.at, C.hand.from], [C.hand.at + 1.4, C.hand.to, 2]]);
const drift = time * 28;
const grid = 'linear-gradient(rgba(70,95,115,0.45) 2px, transparent 2px), linear-gradient(90deg, rgba(70,95,115,0.45) 2px, transparent 2px), linear-gradient(rgba(70,95,115,0.2) 1px, transparent 1px), linear-gradient(90deg, rgba(70,95,115,0.2) 1px, transparent 1px)';

return (
  <div style={{ ...A, left: 0, top: 0, width, height, overflow: 'hidden', background: '#dfe5ea' }}>
    <div style={{ ...A, left: (width - 1080 * k) / 2, top: (height - 1920 * k) / 2, width: 1080, height: 1920, transformOrigin: '0 0', transform: `scale(${k})`, overflow: 'hidden', filter: lens > 0.05 ? `blur(${lens}px)` : 'none' }}>
      <div style={{ ...A, left: -400, top: -400, width: 1880, height: 2720, transform: `rotate(${at(3) * 0.3 - 8}deg)`, background: '#e9edef', backgroundImage: grid, backgroundSize: '180px 180px, 180px 180px, 36px 36px, 36px 36px' }} />
      <div style={{ ...A, inset: 0, background: 'rgba(185,205,220,0.25)', mixBlendMode: 'multiply' }} />
      <div style={{ ...A, left: at(1) - 500, top: at(2) - 60, width: 1000, height: 120, display: 'flex', alignItems: 'center', justifyContent: 'center', transform: `rotate(${at(3)}deg) scale(${at(4)})`, fontFamily: `${C.font}, Georgia, serif`, fontStyle: 'italic', fontWeight: 700, fontSize: C.size, color: C.ink, whiteSpace: 'nowrap', filter: wb > 0.05 ? `blur(${wb}px)` : 'none', opacity: time < 0.1 ? 0.55 : 1 }}>{w.text}</div>
      <svg width={1080} height={1920} style={{ ...A, left: 0, top: 0, opacity: dk }}>
        <defs>
          <linearGradient id="side" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stopColor="#2a3c4c" stopOpacity="1" /><stop offset="0.45" stopColor="#2a3c4c" stopOpacity="0.75" /><stop offset="0.8" stopColor="#2a3c4c" stopOpacity="0.25" /><stop offset="1" stopColor="#2a3c4c" stopOpacity="0.1" /></linearGradient>
          <filter id="soft" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="3" /></filter>
          <filter id="window" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="22" /></filter>
        </defs>
        <polygon points="-200,-100 540,-100 540,-60 -200,1500" fill="url(#side)" filter="url(#soft)" />
        <polygon points="540,-100 1280,-100 1280,1500 540,-60" fill="url(#side)" filter="url(#soft)" />
        <g opacity={0.35} filter="url(#window)" transform={`translate(${drift},${drift * -0.3})`}>
          <polygon points="-300,1290 1300,900 1300,1010 -300,1420" fill="#3a4d60" />
          <polygon points="-300,1640 1300,1250 1300,1330 -300,1740" fill="#3a4d60" />
        </g>
      </svg>
      <div style={{ ...A, inset: 0, background: `radial-gradient(ellipse 700px 500px at 540px 0px, rgba(255,255,255,${0.35 * dk}), rgba(255,255,255,0))` }} />
      {hand && time > C.hand.at ? <img src={hand.url} style={{ ...A, left: 540 - C.hand.w / 2, top: hy, width: C.hand.w, filter: 'drop-shadow(0px 8px 10px rgba(20,30,40,0.25))' }} /> : null}
    </div>
  </div>
);
}
