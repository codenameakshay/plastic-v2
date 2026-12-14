// size: 1080x1920
// Founder story reel: the whole caption track in one transparent graphic. Yellow Helvetica Neue Bold, hard cut on and off
// (no animation), centred at about 50% from the top, 1-3 words at a time, key words big.
// Edit CONFIG. Times are seconds from the start of THIS clip. Place the clip at 0 over the whole reel so they are reel times.
// A caption whose `at` is set draws at that vertical position (0..1) instead of the default, and `dx` shifts it sideways.
export default function Graphic({ time, width, height }) {
const CONFIG = {
  color: '#FCFC54', // r1/r2 yellow. For the sentence-case, one-word-at-a-time style use #FCFCA4.
  font: 'Helvetica Neue',
  weight: 700,
  tracking: '-0.03em',
  shadow: '0px 3px 10px rgba(0,0,0,0.3)', // soft and faint
  y: 0.5, // default vertical centre, fraction of the height
  maxWidth: 0.9, // fraction of the width before wrapping
  // Size tiers in px of a 1080-wide frame. s = filler, m = normal, l = key word, h = hero number.
  tiers: { s: 86, m: 130, l: 175, h: 250 },
  // One row per caption. tier defaults to m. Lowercase, no punctuation for the r1/r2 look.
  captions: [
    { text: 'last', start: 0.0, end: 0.3, tier: 'm' },
    { text: 'last month', start: 0.3, end: 0.8, tier: 'm' },
    { text: 'we went', start: 0.8, end: 1.2, tier: 's' },
    { text: 'viral', start: 1.2, end: 1.8, tier: 'l' },
    { text: '10,000', start: 1.8, end: 2.6, tier: 'h' },
    { text: 'on the waitlist', start: 2.6, end: 3.4, tier: 's' },
    { text: 'and counting', start: 3.4, end: 5.0, tier: 'm' },
  ],
};

const k = width / 1080;
const C = CONFIG;
const cap = C.captions.find((c) => time >= c.start && time < c.end);
if (!cap) return <div style={{ width, height }} />;
const size = (C.tiers[cap.tier || 'm'] || C.tiers.m) * k;
return (
  <div style={{ position: 'relative', width, height }}>
    <div style={{ position: 'absolute', left: (width - C.maxWidth * width) / 2 + (cap.dx || 0) * k, top: (cap.at ?? C.y) * height, width: C.maxWidth * width,
      transform: 'translateY(-50%)', textAlign: 'center', color: C.color, fontFamily: `${C.font}, Helvetica, Arial, sans-serif`,
      fontWeight: C.weight, fontSize: size, lineHeight: 1.05, letterSpacing: C.tracking, textShadow: C.shadow }}>{cap.text}</div>
  </div>
);
}
