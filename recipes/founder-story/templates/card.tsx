// size: 1080x1920
// Founder story reel: a full-frame yellow card with olive words for a number or a punch word. Words land hard (no easing)
// one under the other. An optional inset picture (screenshot, product, a phone call) sits below the words, no border, no shadow.
// Edit CONFIG. Times are seconds from the start of THIS clip (the card's own length). One card per punch moment.
// Hold every word at least 0.25 s. Use one card clip per punch.
export default function Graphic({ time, width, height, assets }) {
const CONFIG = {
  bg: '#F9FC8E', // r1/r2. r3 uses #FEFDA7 with #747400 text and bigger words.
  ink: '#646800',
  font: 'Helvetica Neue',
  weight: 700,
  tracking: '-0.04em',
  // Words stack top to bottom and are centred as a block. size in px of a 1080-wide frame:
  // r1/r2 words are 130-230 px, r3 words are 350-400 px. at = when the word lands.
  words: [
    { text: '14', size: 340, at: 0.0 },
    { text: 'hrs', size: 230, at: 0.25 },
  ],
  gap: 0.0, // extra px between words
  // Optional inset: asset name from the code item's assets map, w = width in px of 1080, y = centre as a fraction of the height.
  // r3 used a tall portrait about 25% of the width (270 px) centred at y 0.5 with the words above it.
  inset: null, // { asset: 'shot', w: 270, y: 0.5 }
  blockY: 0.5, // vertical centre of the words as a fraction of the height. Use 0.2 when there is an inset below.
};

const k = width / 1080;
const C = CONFIG;
const shown = C.words.filter((w) => time >= w.at);
const a = C.inset && assets && assets[C.inset.asset];
return (
  <div style={{ position: 'relative', width, height, background: C.bg, overflow: 'hidden' }}>
    <div style={{ position: 'absolute', left: 0, width, top: C.blockY * height, transform: 'translateY(-50%)', textAlign: 'center',
      color: C.ink, fontFamily: `${C.font}, Helvetica, Arial, sans-serif`, fontWeight: C.weight, letterSpacing: C.tracking }}>
      {C.words.map((w, i) => (
        <div key={i} style={{ fontSize: w.size * k, lineHeight: 0.95, marginTop: i ? C.gap * k : 0, visibility: time >= w.at ? 'visible' : 'hidden' }}>{w.text}</div>
      ))}
    </div>
    {C.inset && (C.words.length === 0 || shown.length > 0) ? (
      <div style={{ position: 'absolute', left: (width - C.inset.w * k) / 2, top: C.inset.y * height, transform: 'translateY(-50%)', width: C.inset.w * k, aspectRatio: '9 / 16', background: a ? undefined : '#d9d38a' }}>
        {a ? <img src={a.url} style={{ width: '100%', height: '100%', objectFit: 'cover', display: 'block' }} /> : null}
      </div>
    ) : null}
  </div>
);
}
