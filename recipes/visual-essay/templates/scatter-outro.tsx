// size: 1440x1080 (works at 4:3 and 9:16)
// Visual essay: closing scatter of the final word's letters onto textured off-white paper.
// Fast ink-whip burst -> letters tumble and scatter to the edges with tiny ink specks
// -> thin hand-drawn accent pen scribbles circle each letter -> sudden center scribble collapse callback.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
export default function Graphic({ time, frame, fps, width, height }) {
const CONFIG = {
  word: 'ECHO', // resolving word (matches letter-objects.tsx; adapts cleanly to any length)
  font: 'Inter Tight',
  paper: '#dad7db',
  ink: '#241812',
  accent: '#d83a28',
  whipEnd: 0.17,
  scribbleStart: 1.85,
  collapseStart: 2.94,
  duration: 3.125,
};

const C = CONFIG;
const F = typeof frame === 'number' ? frame : Math.round(time * (fps || 24));
const isPortrait = height > width;
const u = Math.min(width, height) / 1080;
const cx = width / 2;
const cy = height / 2;
const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
const eo3 = (x) => 1 - Math.pow(1 - clamp(x), 3);
const eio = (x) => { const t = clamp(x); return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2; };
const A = { position: 'absolute' };
const grainBg = 'radial-gradient(ellipse at 50% 48%, rgba(255,255,255,0.22) 0%, rgba(185,178,186,0.08) 58%, rgba(110,102,110,0.25) 100%)';

// Phase 1 (0..whipEnd): Fast ink-stroke whip burst
if (time < C.whipEnd) {
  const wp = clamp(time / Math.max(0.05, C.whipEnd));
  return (
    <div style={{ ...A, inset: 0, background: C.paper, overflow: 'hidden' }}>
      <div style={{ ...A, inset: 0, background: grainBg }} />
      <svg width={width} height={height} style={{ ...A, inset: 0 }}>
        <defs>
          <filter id="whipBlur" x="-20%" y="-20%" width="140%" height="140%">
            <feGaussianBlur stdDeviation={wp < 0.5 ? 10 : 3} />
          </filter>
        </defs>
        <g filter="url(#whipBlur)">
          <path d={`M ${cx - 520 * u} ${cy - 20 * u} C ${cx - 460 * u} ${cy - 360 * u}, ${cx - 210 * u} ${cy - 380 * u}, ${cx - 250 * u} ${cy - 140 * u} C ${cx - 290 * u} ${cy + 60 * u}, ${cx - 120 * u} ${cy + 140 * u}, ${cx - 190 * u} ${cy + 260 * u}`}
            fill="none" stroke={C.ink} style={{ strokeWidth: (24 - 8 * wp) * u, strokeLinecap: 'round' }} />
          <path d={`M ${cx + 50 * u} ${cy - 320 * u} C ${cx + 220 * u} ${cy - 140 * u}, ${cx + 390 * u} ${cy - 220 * u}, ${cx + 350 * u} ${cy - 60 * u}`}
            fill="none" stroke={C.ink} style={{ strokeWidth: (20 - 6 * wp) * u, strokeLinecap: 'round' }} />
          <path d={`M ${cx + 40 * u} ${cy + 140 * u} C ${cx + 180 * u} ${cy + 40 * u}, ${cx + 320 * u} ${cy + 280 * u}, ${cx + 460 * u} ${cy + 340 * u}`}
            fill="none" stroke={C.ink} style={{ strokeWidth: (22 - 6 * wp) * u, strokeLinecap: 'round' }} />
        </g>
      </svg>
    </div>
  );
}

// Phase 2 & 3: Letters scatter to outer positions, dance with thin accent scribbles, then collapse at center
const letters = C.word.split('');
const n = letters.length;
const scatterP = eo3(clamp((time - C.whipEnd) / 0.85));
const settleP = eio(clamp((time - 1.15) / 1.55));
const collapseP = eo3(clamp((time - C.collapseStart) / Math.max(0.08, C.duration - C.collapseStart)));

const defaultSpecs = isPortrait ? [
  { sx: 0.24, sy: 0.78, ex: 0.22, ey: 0.72, r0: -140, r1: -6 },
  { sx: 0.76, sy: 0.22, ex: 0.68, ey: 0.26, r0: 110, r1: 4 },
  { sx: 0.24, sy: 0.22, ex: 0.28, ey: 0.26, r0: -95, r1: -4 },
  { sx: 0.78, sy: 0.80, ex: 0.74, ey: 0.74, r0: 165, r1: 3 },
] : [
  { sx: 0.22, sy: 0.84, ex: 0.26, ey: 0.78, r0: -145, r1: -8 },
  { sx: 0.70, sy: 0.18, ex: 0.62, ey: 0.24, r0: 115, r1: 4 },
  { sx: 0.26, sy: 0.16, ex: 0.30, ey: 0.24, r0: -105, r1: -5 },
  { sx: 0.82, sy: 0.82, ex: 0.76, ey: 0.78, r0: 165, r1: 4 },
];

const specs = n === 4 ? defaultSpecs : letters.map((_, i) => {
  const a = (i / Math.max(1, n)) * Math.PI * 2 + 0.62;
  const rxOut = isPortrait ? 0.34 : 0.36;
  const ryOut = isPortrait ? 0.32 : 0.35;
  const rxIn = isPortrait ? 0.26 : 0.28;
  const ryIn = isPortrait ? 0.25 : 0.27;
  const jitter = ((i * 7) % 3 - 1) * 0.03;
  return {
    sx: clamp(0.5 + Math.cos(a) * (rxOut + jitter), 0.12, 0.88),
    sy: clamp(0.5 + Math.sin(a) * (ryOut - jitter), 0.14, 0.86),
    ex: clamp(0.5 + Math.cos(a + 0.12) * rxIn, 0.16, 0.84),
    ey: clamp(0.5 + Math.sin(a + 0.12) * ryIn, 0.18, 0.82),
    r0: (i % 2 === 0 ? -1 : 1) * (95 + (i * 23) % 75),
    r1: (i % 2 === 0 ? -1 : 1) * (3 + (i % 6)),
  };
});

// Tiny floating ink dots scattered around the page
const dots = [
  { x: 0.18, y: 0.62 }, { x: 0.48, y: 0.24 }, { x: 0.84, y: 0.36 },
  { x: 0.16, y: 0.32 }, { x: 0.56, y: 0.76 },
];

const scribActive = time >= C.scribbleStart;
const scribIntensity = clamp((time - C.scribbleStart) / 0.85);
const letterSize = (isPortrait ? 44 : 42) * u * (n <= 6 ? 1 : Math.max(0.68, 6 / n));

const positions = letters.map((ch, i) => {
  const sp = specs[i];
  const outX = cx + (sp.sx * width - cx) * scatterP;
  const outY = cy + (sp.sy * height - cy) * scatterP;
  const driftX = outX + (sp.ex * width - outX) * settleP * 0.55;
  const driftY = outY + (sp.ey * height - outY) * settleP * 0.55;
  const x = driftX + (cx - driftX) * collapseP;
  const y = driftY + (cy - driftY) * collapseP;
  const rot = (sp.r0 * (1 - scatterP) + sp.r1 * scatterP) * (1 - collapseP) + Math.sin(time * 2.2 + i) * 3;
  return { ch, i, x, y, rot };
});

return (
  <div style={{ ...A, inset: 0, background: C.paper, overflow: 'hidden' }}>
    <div style={{ ...A, inset: 0, background: grainBg }} />

    <svg width={width} height={height} style={{ ...A, inset: 0 }}>
      {dots.map((d, i) => {
        const dx = d.x * width + Math.sin(time * 1.4 + i * 2) * 14 * u;
        const dy = d.y * height + Math.cos(time * 1.2 + i * 1.7) * 10 * u;
        return <circle key={i} cx={dx} cy={dy} r={(2.5 + (i % 2) * 1.5) * u} fill={C.ink} style={{ opacity: 0.78 * (1 - collapseP) }} />;
      })}

      {/* Thin hand-drawn accent pen scribbles looping loosely around each scattered letter */}
      {scribActive ? positions.map((p) => {
        const step = Math.floor(F / 2);
        const rx = (18 + scribIntensity * 28 + ((step + p.i * 3) % 4) * 9) * u;
        const ry = (42 + scribIntensity * 74 + ((step * 2 + p.i) % 3) * 16) * u;
        const tilt = ((step * 27 + p.i * 53) % 48) - 24;
        const offY = -ry * 0.36 * (p.i % 2 === 0 ? 1 : -0.65);
        return (
          <g key={`sc-${p.i}`} transform={`translate(${p.x} ${p.y + offY}) rotate(${tilt})`}>
            <path
              d={`M ${-rx * 0.35} ${ry * 0.55} C ${-rx * 1.15} ${-ry * 0.52}, ${rx * 0.18} ${-ry * 1.38}, ${rx * 0.78} ${-ry * 0.36} C ${rx * 0.92} ${ry * 0.42}, ${-rx * 0.18} ${ry * 1.02}, ${-rx * 0.62} ${ry * 0.18} C ${-rx * 0.72} ${-ry * 0.65}, ${rx * 0.68} ${-ry * 0.92}, ${rx * 0.22} ${ry * 0.44}`}
              fill="none" stroke={C.accent}
              style={{ strokeWidth: (1.7 + scribIntensity * 0.8) * u, strokeLinecap: 'round', opacity: 0.76 + scribIntensity * 0.2 }}
            />
          </g>
        );
      }) : null}

      {/* Closing callback tangle at center: bold ink + accent hand-drawn scribble */}
      {collapseP > 0.35 ? (
        <g transform={`translate(${cx} ${cy}) scale(${0.75 + collapseP * 0.45})`}>
          <path d="M -140 40 C -190 -90, -70 -160, -20 -40 C 30 90, 110 -150, 150 -20 C 180 80, 40 130, -90 60"
            fill="none" stroke={C.ink} style={{ strokeWidth: 16 * u, strokeLinecap: 'round', strokeLinejoin: 'round' }} />
          <path d="M -180 -120 C -90 -240, 120 -220, 190 -80 C 240 40, 90 190, -110 140 C -220 90, -140 -100, 70 -170"
            fill="none" stroke={C.accent} style={{ strokeWidth: 3.5 * u, strokeLinecap: 'round', opacity: 0.92 }} />
          <path d="M -90 -220 C 60 -120, 210 60, 120 180 C 10 210, -160 60, -70 -160"
            fill="none" stroke={C.accent} style={{ strokeWidth: 2.8 * u, strokeLinecap: 'round', opacity: 0.85 }} />
        </g>
      ) : null}
    </svg>

    {/* Scattered letters */}
    {positions.map((p) => (
      <div key={`l-${p.i}`} style={{
        ...A, left: p.x, top: p.y,
        transform: `translate(-50%, -50%) rotate(${p.rot.toFixed(1)}deg) scale(${1 + collapseP * 1.15})`,
        fontFamily: `${C.font}, Inter, sans-serif`, fontWeight: 800,
        fontSize: letterSize, color: C.ink, letterSpacing: '-0.04em',
      }}>
        {p.ch}
      </div>
    ))}
  </div>
);
}
