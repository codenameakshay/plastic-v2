// size: 1080x1920
// Retro history explainer: the fine halftone dot screen and the soft vignette that sit over the whole reel.
// Static, so Plastic renders it once. Place one clip on the TOP track from 0 to the end of the reel.
// Edit CONFIG only. Keep the dots fine and faint: coarse dark dots muddy skies and walls (round-2 judge).
export default function Graphic({ width, height }) {
const CONFIG = {
  dotSpacing: 6.4, // px between dot centres in a 1080-wide frame
  dotRadius: 1.7, // px
  dotOpacity: 0.11, // darkness at the dot centre. 0.08-0.14; above 0.18 it reads as dirt.
  vignette: 0.32, // corner darkness, 0 turns it off
  vignetteStart: 0.55, // fraction of the radius that stays clear
};

const C = CONFIG;
const k = width / 1080;
const s = C.dotSpacing * k;
const r = C.dotRadius * k;
return (
  <div style={{ position: 'absolute', left: 0, top: 0, width, height, overflow: 'hidden' }}>
    <svg width={width} height={height} style={{ position: 'absolute', left: 0, top: 0 }}>
      <defs>
        <radialGradient id="dot">
          <stop offset="0" stopColor="#000" stopOpacity={C.dotOpacity} />
          <stop offset="0.55" stopColor="#000" stopOpacity={C.dotOpacity * 0.55} />
          <stop offset="1" stopColor="#000" stopOpacity="0" />
        </radialGradient>
        <pattern id="screen" width={s} height={s} patternUnits="userSpaceOnUse">
          <circle cx={0} cy={0} r={r} fill="url(#dot)" />
          <circle cx={s} cy={0} r={r} fill="url(#dot)" />
          <circle cx={0} cy={s} r={r} fill="url(#dot)" />
          <circle cx={s} cy={s} r={r} fill="url(#dot)" />
          <circle cx={s / 2} cy={s / 2} r={r} fill="url(#dot)" />
        </pattern>
      </defs>
      <rect x={0} y={0} width={width} height={height} fill="url(#screen)" />
    </svg>
    <div style={{ position: 'absolute', inset: 0,
      background: `radial-gradient(ellipse at 50% 48%, rgba(0,0,0,0) ${C.vignetteStart * 100}%, rgba(0,0,0,${C.vignette}) 100%)` }} />
  </div>
);
}
