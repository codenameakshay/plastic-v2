// size: 1920x1280 (responsive to 16:9 and 9:16)
// Dark Orbit — Scenes 9 & 10: Tilted green X-ray tagline sweeps flat into calm centered white
// tagline with a small glowing accent square badge, then hard-cuts on the final beat to the
// bold centered wordmark on pure black.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, fps, width, height }) {
const CONFIG = {
  accent: '#1CF572',
  xray: '', // optional override; defaults to shade of accent
  fontSans: 'Inter',
  fontWordmark: 'Plus Jakarta Sans',
  taglinePrefix: 'Edit video by chat on',
  taglinePlatform: 'macOS',
  wordmark: 'plastic',
  xrayEnd: 0.60,
  wordmarkStart: 1.50,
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
const xrayCol = C.xray || mixHex(C.accent, '#000000', 0.92);
const xrayBright = mixHex(xrayCol, '#ffffff', 0.72);
const xrayFill = rgba(mixHex(xrayCol, '#000000', 0.15), 0.22);
const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -9 * x));

const base = Math.min(width, height);
const isPortrait = height > width;
const scale = (base / 1280) * (isPortrait ? 0.90 : 1.42);

const orbs = [
  [-0.32, -0.22, 16], [0.28, -0.26, 20], [-0.18, 0.24, 12], [0.34, 0.18, 14],
  [-0.42, 0.06, 10], [0.12, -0.34, 18], [0.40, -0.06, 12], [-0.08, 0.34, 16],
];

const renderScene = (t) => {
  const cx = width * 0.5;
  const cy = height * 0.5;

  // === PART A: GREEN X-RAY TAGLINE SWEEP (0.00 - 0.60s) ===
  if (t < C.xrayEnd) {
    const u = clamp(t / C.xrayEnd);
    const e = Math.pow(u, 2.5);
    const rotZ = -34 * (1 - e);
    const rotX = 32 * (1 - e);
    const shiftX = (1 - e) * 160 * scale;
    const sc = 1.32 - 0.32 * e;
    const fullLine = `${C.taglinePrefix} ${C.taglinePlatform}`;
    const xrayFs = Math.min(54, Math.round(1120 / Math.max(1, fullLine.length * 0.58)));
    const svgW = 1240 * scale;
    const svgH = 200 * scale;

    return (
      <div style={{ ...A, inset: 0, background: '#000000', overflow: 'hidden' }}>
        {orbs.map(([ox, oy, r], idx) => (
          <div
            key={`ob-${idx}`}
            style={{
              ...A,
              left: cx + ox * width - (1 - e) * 110 * scale,
              top: cy + oy * height + (1 - e) * 60 * scale,
              width: r * scale,
              height: r * scale,
              borderRadius: '50%',
              background: xrayCol,
              opacity: 0.11 * (1 - e * 0.7),
            }}
          />
        ))}
        <div
          style={{
            ...A,
            left: cx + shiftX,
            top: cy,
            transform: `translate(-50%, -50%) perspective(${1000 * scale}px) scale(${sc}) rotateX(${rotX}deg) rotateZ(${rotZ}deg)`,
          }}
        >
          <svg width={svgW} height={svgH} viewBox="0 0 1240 200" style={{ overflow: 'visible' }}>
            <text
              x="620"
              y="118"
              fill="none"
              stroke={xrayCol}
              opacity={0.15}
              style={{
                fontFamily: `${C.fontSans}, sans-serif`,
                fontWeight: 600,
                fontSize: xrayFs,
                textAnchor: 'middle',
                letterSpacing: '-0.02em',
                strokeWidth: 5.0,
              }}
            >
              {fullLine}
            </text>
            <text
              x="620"
              y="118"
              fill={xrayFill}
              stroke={xrayBright}
              style={{
                fontFamily: `${C.fontSans}, sans-serif`,
                fontWeight: 600,
                fontSize: xrayFs,
                textAnchor: 'middle',
                letterSpacing: '-0.02em',
                strokeWidth: 2.3,
              }}
            >
              {fullLine}
            </text>
          </svg>
        </div>
      </div>
    );
  }

  // === PART B: CALM CENTRED TAGLINE (0.60 - 1.50s) ===
  if (t < C.wordmarkStart) {
    const holdU = clamp((t - C.xrayEnd) / (C.wordmarkStart - C.xrayEnd));
    const sc = 0.99 + 0.02 * holdU;
    const fullLine = `${C.taglinePrefix} ${C.taglinePlatform}`;
    const fontSize = Math.min(52 * scale, (width * 0.86 - 50 * scale) / Math.max(1, fullLine.length * 0.56));

    return (
      <div style={{ ...A, inset: 0, background: '#000000', overflow: 'hidden' }}>
        <div
          style={{
            ...A,
            left: cx,
            top: cy,
            transform: `translate(-50%, -50%) scale(${sc})`,
            display: 'inline-flex',
            alignItems: 'center',
            gap: 12 * scale,
            fontFamily: `${C.fontSans}, sans-serif`,
            fontWeight: 500,
            fontSize,
            letterSpacing: '-0.02em',
            color: '#FFFFFF',
            whiteSpace: 'nowrap',
          }}
        >
          <span>{C.taglinePrefix}</span>
          <span
            style={{
              display: 'inline-block',
              width: Math.round(fontSize * 0.46),
              height: Math.round(fontSize * 0.46),
              borderRadius: Math.round(fontSize * 0.12),
              background: C.accent,
              boxShadow: `0 0 ${8 * scale}px ${rgba(C.accent, 0.34)}`,
              marginLeft: 2 * scale,
            }}
          />
          <span style={{ fontWeight: 600 }}>{C.taglinePlatform}</span>
        </div>
      </div>
    );
  }

  // === PART C: FINAL WORDMARK (1.50 - 2.50s) ===
  const wmU = clamp((t - C.wordmarkStart) / 0.18);
  const wmE = easeOutExpo(wmU);
  const wmScale = 0.96 + 0.04 * wmE;
  const wordSize = Math.min(138 * scale, (width * 0.86) / Math.max(1, String(C.wordmark || '').length * 0.60));

  return (
    <div style={{ ...A, inset: 0, background: '#000000', overflow: 'hidden' }}>
      <div
        style={{
          ...A,
          left: cx,
          top: cy,
          transform: `translate(-50%, -50%) scale(${wmScale})`,
          fontFamily: `${C.fontWordmark}, Inter, sans-serif`,
          fontWeight: 800,
          fontSize: wordSize,
          letterSpacing: '-0.045em',
          color: '#FFFFFF',
          lineHeight: 1,
          whiteSpace: 'nowrap',
        }}
      >
        {C.wordmark}
      </div>
    </div>
  );
};

const useBlur = time < C.xrayEnd;
return (
  <div style={{ ...A, left: 0, top: 0, width, height, overflow: 'hidden', background: '#000000' }}>
    {useBlur ? (
      <MotionBlur time={time} fps={fps || 60} samples={8} shutter={180} render={renderScene} />
    ) : (
      renderScene(time)
    )}
  </div>
);
}
