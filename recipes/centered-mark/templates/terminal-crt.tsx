// size: 1920x1080 or 1080x1920
// Centered mark: curved retro CRT terminal behind horizontal scanlines typing monospace boot lines around a pixel-exact centered mark.
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }) {
const CONFIG = {
  accent: '#0F52C7',
  bg: '', // optional override; defaults to deep dark shade of accent
  textColor: '', // optional override; defaults to bright tint of accent
  okColor: '', // optional override; defaults to pale tint of accent
  markFill: '#ffffff',
  markPath: 'M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z',
  lines: [
    'PLASTIC CORE : Metal GPU v0.3',
    'Checking TIMELINE ...  [OK]',
    'Mounting CODE-RENDER ...  [OK]',
  ],
  font: 'JetBrains Mono',
  duration: 0.2,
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
const rgba = (hex, a) => {
  const [r, g, b] = hexToRgb(hex);
  return `rgba(${r},${g},${b},${a})`;
};
const bgCol = C.bg || mixHex(C.accent, '#000000', 0.09);
const glowCol = C.accent;
const textCol = C.textColor || mixHex(C.accent, '#ffffff', 0.56);
const okCol = C.okColor || mixHex(C.accent, '#ffffff', 0.34);

const cx = width / 2;
const cy = height / 2;
const unit = Math.min(width, height);
const markSize = Math.round((unit * 0.118) / 2) * 2;
const dur = Math.max(0.05, C.duration);
const u = Math.max(0, Math.min(1, time / dur));

const totalChars = C.lines.reduce((acc, s) => acc + s.length, 0);
const shownChars = Math.floor(totalChars * (0.45 + 0.55 * u));

let rem = shownChars;
const visibleLines = C.lines.map((line) => {
  const take = Math.max(0, Math.min(line.length, rem));
  rem -= line.length;
  return line.slice(0, take);
});

const maxLineLen = C.lines.reduce((m, s) => Math.max(m, String(s || '').length), 1);
const baseFs = Math.round(unit * 0.04);
const availW = width * 0.78;
const crtFs = maxLineLen * baseFs * 0.64 > availW
  ? Math.max(16, Math.round(availW / (maxLineLen * 0.64)))
  : baseFs;

const renderMark = (size, fill) => (
  <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block' }}>
    <path d={C.markPath} fill={fill} fillRule="evenodd" />
  </svg>
);

return (
  <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: bgCol, fontFamily: `${C.font}, Inter, sans-serif` }}>
    {/* Curved CRT screen glow */}
    <div style={{
      ...A,
      left: cx - unit * 0.72,
      top: cy - unit * 0.56,
      width: unit * 1.44,
      height: unit * 1.12,
      borderRadius: '44%',
      background: `radial-gradient(ellipse at 45% 36%, ${rgba(mixHex(glowCol, '#ffffff', 0.85), 0.38)} 0%, ${rgba(mixHex(glowCol, '#000000', 0.42), 0.52)} 48%, ${rgba(bgCol, 0.96)} 86%)`,
      boxShadow: 'inset 0 0 120px rgba(0,0,0,0.85)',
    }} />

    {/* Tilted CRT monospace text block */}
    <div style={{
      ...A,
      left: width * 0.16,
      top: height * 0.08,
      transform: 'rotate(-7deg) skewX(-6deg)',
      transformOrigin: '0 0',
      fontSize: crtFs,
      lineHeight: 1.42,
      color: textCol,
      textShadow: `0 0 18px ${glowCol}`,
      letterSpacing: '0.04em',
      whiteSpace: 'pre',
    }}>
      {visibleLines.map((ln, idx) => (
        <div key={`cl-${idx}`}>
          {ln}
          {idx === visibleLines.findIndex((s, j) => s.length < C.lines[j].length) ? (
            <span style={{ display: 'inline-block', width: Math.round(crtFs * 0.55), height: Math.round(crtFs * 0.90), background: okCol, verticalAlign: 'middle', marginLeft: 4 }} />
          ) : null}
        </div>
      ))}
    </div>

    {/* Horizontal CRT scanlines */}
    <div style={{
      ...A, inset: 0,
      backgroundImage: 'repeating-linear-gradient(180deg, rgba(0,0,0,0.42) 0px, rgba(0,0,0,0.42) 2px, transparent 2px, transparent 5px)',
      opacity: 0.82,
    }} />

    {/* Edge vignette */}
    <div style={{
      ...A, inset: 0,
      background: 'radial-gradient(ellipse 68% 72% at 50% 50%, transparent 45%, rgba(0,0,0,0.88) 100%)',
    }} />

    {/* Exact pixel-centered mark */}
    <div style={{
      ...A,
      left: cx - markSize / 2,
      top: cy - markSize / 2,
      width: markSize,
      height: markSize,
      zIndex: 10,
      filter: `drop-shadow(0 0 16px ${rgba(textCol, 0.35)})`,
    }}>
      {renderMark(markSize, C.markFill)}
    </div>
  </div>
);
}
