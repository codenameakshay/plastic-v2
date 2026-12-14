// size: 1080x1080
// Lyric collage reel: the deep crimson backdrop. Static, so Plastic renders it once.
// Edit the CONFIG, then place this clip on the bottom track for the whole reel.
export default function Graphic({ width, height }) {
const CONFIG = {
  centre: '#b33337', // radial centre (48% down)
  edge: '#9f2d2e', // corners
  grain: 0.12, // 0 turns the grain off. Keeps the gradient from banding.
};

  const C = CONFIG;
  return (
    <div style={{ position: 'absolute', left: 0, top: 0, width, height, overflow: 'hidden',
      background: `radial-gradient(circle at 50% 48%, ${C.centre} 0%, ${C.edge} 100%)` }}>
      <svg width={width} height={height} style={{ position: 'absolute', left: 0, top: 0, opacity: C.grain, mixBlendMode: 'overlay' }}>
        <filter id="n"><feTurbulence type="fractalNoise" baseFrequency="0.85" numOctaves={2} seed={3} stitchTiles="stitch" /><feColorMatrix type="saturate" values="0" /></filter>
        <rect width={width} height={height} filter="url(#n)" />
      </svg>
    </div>
  );
}
