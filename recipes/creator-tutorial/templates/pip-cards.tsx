// size: 1080x1920
// Creator tutorial picture-in-picture cards: a PiP pair that pops in beside the host, and a tilted fan of cards.
// Edit CONFIG. Times are seconds from the start of THIS clip; place the clip at 0 over the whole reel so they are reel times.
// A card is { key, from, to, box: [x0, y0, x1, y1], radius, rot, delay, pop, content }.
//   box: fractions of the TV window (0..1). Keep a card OFF the host's eyes: put a location card at x 0.56-0.95, a sheet at x 0.05-0.37.
//   radius: px of a 1080-wide frame. 24 = soft corners (character sheet, location). 0 = sharp square corners ("good" / "sloppy" cards).
//   rot: tilt in degrees. The fan is -8, 0, +8 with a gap between the cards, over the dark studio. delay: seconds after `from`.
//   pop: 'back' scales up with a small overshoot (a PiP); 'fan' rises 120 px and rotates in (a fan card).
//   content: an asset key (the card shows that image or video frame), 'sheet' (4 poses of ONE person in ONE outfit from assets s1..s4),
//            or a CSS colour/gradient string when no asset is bound.
// Layering: put this clip on a track ABOVE the host for cards that sit in front of her (good / sloppy, the location card).
// Cards that sit behind her need a cutout. The CENTRE fan card pops first and sits on top; no head peeks over it.
// Every PiP must move. Bound photos are stills, and a still held over 0.3 s was judged a frozen picture. For a moving PiP, cut the
// stock video itself as a clip above the host, scaled and cropped to the same box (use this file for the frame, shadow and pop timing),
// or give the still a slow push and drift. Check each span with two `look` frames 0.25 s apart.
export default function Graphic({ time, width, height, assets }) {
const CONFIG = {
  cards: [
    { key: 'sheet', from: 0.2, to: 2.4, box: [0.05, 0.16, 0.37, 0.58], radius: 24, rot: 0, delay: 0, pop: 'back', content: 'sheet' },
    { key: 'loc', from: 1.0, to: 2.4, box: [0.58, 0.2, 0.94, 0.54], radius: 24, rot: 0, delay: 0, pop: 'back', content: 'linear-gradient(160deg,#7fb6e8,#3f8a4a)' },
    { key: 'good', from: 2.6, to: 4.0, box: [0.19, 0.14, 0.49, 0.66], radius: 0, rot: 0, delay: 0, pop: 'back', content: 'linear-gradient(160deg,#d9e3ee,#8fa5bd)' },
    { key: 'sloppy', from: 2.6, to: 4.0, box: [0.51, 0.14, 0.81, 0.66], radius: 0, rot: 0, delay: 0, pop: 'back', content: 'linear-gradient(160deg,#e8c9c2,#b5594a)' },
    { key: 'fan-l', from: 4.05, to: 5.0, box: [0.1, 0.1, 0.36, 0.9], radius: 6, rot: -8, delay: 0.06, pop: 'fan', content: 'linear-gradient(160deg,#c8b48a,#6e5a3a)' },
    { key: 'fan-r', from: 4.05, to: 5.0, box: [0.64, 0.1, 0.9, 0.9], radius: 6, rot: 8, delay: 0.12, pop: 'fan', content: 'linear-gradient(160deg,#a8c9a0,#456b44)' },
    { key: 'fan-c', from: 4.05, to: 5.0, box: [0.38, 0.06, 0.62, 0.94], radius: 6, rot: 0, delay: 0, pop: 'fan', content: 'linear-gradient(160deg,#9ab9d8,#3b5a7d)' },
  ],
  sheetKeys: ['s1', 's2', 's3', 's4'], // four poses, one person, one outfit
  shadow: '0 12px 30px rgba(0,0,0,0.45)',
};

const C = CONFIG;
const RW = width * (1032 / 1080); // the TV window: 95.6% of the width, centred
const RH = RW * (586 / 1032);
const RX = (width - RW) / 2;
const RY = (height - RH) / 2;
const k = RW / 1032;
const clamp = (v) => Math.max(0, Math.min(1, v));
const back = (v) => { const x = clamp(v); return 1 + 2.7 * Math.pow(x - 1, 3) + 1.7 * Math.pow(x - 1, 2); }; // overshoot ~10%
const out3 = (v) => 1 - Math.pow(1 - clamp(v), 3);
const src = (a) => (assets && assets[a] ? assets[a].url : '');

const sheet = (
  <div style={{ display: 'flex', width: '100%', height: '100%', background: '#f2f2ef' }}>
    {C.sheetKeys.map((a, i) => (
      <div key={a} style={{ flex: 1, minWidth: 0, background: src(a) ? undefined : `hsl(${20 + i * 12},25%,${72 - i * 6}%)`, overflow: 'hidden' }}>
        {src(a) ? <img src={src(a)} style={{ width: '100%', height: '100%', objectFit: 'cover', objectPosition: '50% 20%', transform: i === 3 ? 'scaleX(-1)' : 'none' }} /> : null}
      </div>
    ))}
  </div>
);

const body = (c) => {
  if (c.content === 'sheet') return sheet;
  if (src(c.content)) return <img src={src(c.content)} style={{ width: '100%', height: '100%', objectFit: 'cover' }} />;
  return <div style={{ width: '100%', height: '100%', background: c.content }} />;
};

const els = C.cards.filter((c) => time >= c.from && time < c.to).map((c) => {
  const u = (time - c.from - c.delay) / (c.pop === 'fan' ? 0.25 : 0.2);
  if (u <= 0) return null;
  const x0 = RX + c.box[0] * RW, y0 = RY + c.box[1] * RH;
  const w = (c.box[2] - c.box[0]) * RW, h = (c.box[3] - c.box[1]) * RH;
  const transform = c.pop === 'fan'
    ? `translateY(${(1 - out3(u)) * 120 * k}px) rotate(${c.rot * out3(u)}deg) scale(${0.8 + 0.2 * out3(u)})`
    : `rotate(${c.rot}deg) scale(${back(u)})`;
  return (
    <div key={c.key} style={{ position: 'absolute', left: x0, top: y0, width: w, height: h, borderRadius: c.radius * k, overflow: 'hidden', transform, boxShadow: C.shadow, opacity: c.pop === 'fan' ? Math.min(1, u * 3) : 1 }}>
      {body(c)}
    </div>
  );
});

return <div style={{ position: 'relative', width, height }}>{els}</div>;
}
