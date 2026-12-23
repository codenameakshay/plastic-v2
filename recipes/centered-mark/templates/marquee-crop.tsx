// size: 1920x1080 or 1080x1920
// Centered mark: giant display word cropped by the top and bottom edges, scrolling horizontally in opposite directions.
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }) {
const CONFIG = {
  accent: '#0F52C7',
  bg: '', // optional override; defaults to accent when empty
  word: 'PLASTIC',
  textColor: '', // optional override; defaults to dark shade of accent/bg when empty
  markFill: '#ffffff',
  markPath: 'M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z',
  font: 'Plus Jakarta Sans',
  rules: false, // subtle horizontal hairlines (Bright S23)
  ruleColor: 'rgba(0,0,0,0.08)',
  speedPxPerSec: 360,
  fontScale: 0.38, // share of min(width, height)
  cropFactor: 0.42, // how far the giant words push off the top & bottom edge
  duration: 0.43,
};

const C = CONFIG;
const A = { position: 'absolute' };
const hexToRgb = (hex) => {
  const h = String(hex || '#000000').replace('#', '');
  const f = h.length === 3 ? h.split('').map((c) => c + c).join('') : h.slice(0, 6);
  const n = parseInt(f, 16) || 0;
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};
const mixHex = (hexA, hexB, weightA) => {
  const [r1, g1, b1] = hexToRgb(hexA);
  const [r2, g2, b2] = hexToRgb(hexB);
  const w = Math.max(0, Math.min(1, weightA));
  const c = (a, b) => Math.round(a * w + b * (1 - w)).toString(16).padStart(2, '0');
  return `#${c(r1, r2)}${c(g1, g2)}${c(b1, b2)}`;
};
const bgCol = C.bg || C.accent;
const textCol = C.textColor || mixHex(bgCol, '#000000', 0.26);
const cx = width / 2;
const cy = height / 2;
const unit = Math.min(width, height);
const markSize = Math.round((unit * 0.118) / 2) * 2;
const fs = Math.round(unit * C.fontScale);
const drift = time * C.speedPxPerSec;
const copies = Math.max(4, Math.ceil(24 / Math.max(1, String(C.word || '').length)));
const repeatText = Array.from({ length: copies }, () => C.word).join('   ');

const renderMark = (size, fill) => (
  <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block' }}>
    <path d={C.markPath} fill={fill} fillRule="evenodd" />
  </svg>
);

return (
  <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: bgCol, fontFamily: `${C.font}, Inter, sans-serif` }}>
    {C.rules ? (
      <div style={{ ...A, inset: 0 }}>
        <div style={{ ...A, left: 0, right: 0, top: cy - markSize * 1.15, height: 2, background: C.ruleColor }} />
        <div style={{ ...A, left: 0, right: 0, top: cy + markSize * 1.15, height: 2, background: C.ruleColor }} />
      </div>
    ) : null}

    {/* Top cropped marquee scrolling left */}
    <div style={{
      ...A,
      left: -width * 0.35 - drift,
      top: -fs * C.cropFactor,
      fontSize: fs,
      fontWeight: 800,
      lineHeight: 0.92,
      letterSpacing: '-0.04em',
      color: textCol,
      whiteSpace: 'nowrap',
    }}>{repeatText}</div>

    {/* Bottom cropped marquee scrolling right */}
    <div style={{
      ...A,
      left: -width * 0.85 + drift,
      bottom: -fs * C.cropFactor,
      fontSize: fs,
      fontWeight: 800,
      lineHeight: 0.92,
      letterSpacing: '-0.04em',
      color: textCol,
      whiteSpace: 'nowrap',
    }}>{repeatText}</div>

    {/* Exact pixel-centered mark */}
    <div style={{
      ...A,
      left: cx - markSize / 2,
      top: cy - markSize / 2,
      width: markSize,
      height: markSize,
      zIndex: 10,
    }}>
      {renderMark(markSize, C.markFill)}
    </div>
  </div>
);
}
