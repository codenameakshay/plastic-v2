// size: any (match the reference)
// Recreate a reference: an onion-skin guide. Draws the reference video over your rebuild, either half see-through or as
// a difference (matching areas go black, so every offset glows), plus a frame counter and thirds lines.
// Place it on a TOP track named "Guide" at 0 for the whole length, with the reference as the `ref` asset:
// `plastic graphic <project> work/onion-skin.tsx --at 0 --duration <D> --track Guide --asset ref=<reference media>`.
// Hide or delete the Guide track before `verify` and export. Edit CONFIG only.
export default function Graphic({ time, width, height, assets }) {
const CONFIG = {
  mode: 'difference', // 'difference' shows every offset; 'overlay' shows the reference at `opacity`; 'off' only the counter
  opacity: 0.5,
  fps: 30, // the reference frame rate, for the counter
  counter: true,
  thirds: true,
};

const C = CONFIG;
const ref = assets && assets.ref;
const frame = Math.round(time * C.fps);
const line = 'rgba(255,60,200,0.7)';
const s = height / 1920;
return (
  <div style={{ position: 'absolute', left: 0, top: 0, width, height, overflow: 'hidden' }}>
    {ref && C.mode !== 'off' ? (
      <img src={ref.url} style={{ position: 'absolute', left: 0, top: 0, width, height, objectFit: 'fill',
        mixBlendMode: C.mode === 'difference' ? 'difference' : 'normal', opacity: C.mode === 'difference' ? 1 : C.opacity }} />
    ) : null}
    {C.thirds ? [1, 2].map((i) => (
      <div key={i}>
        <div style={{ position: 'absolute', left: (width * i) / 3, top: 0, width: 2, height, background: line }} />
        <div style={{ position: 'absolute', left: 0, top: (height * i) / 3, width, height: 2, background: line }} />
      </div>
    )) : null}
    {C.counter ? (
      <div style={{ position: 'absolute', right: 24 * s, bottom: 24 * s, padding: `${8 * s}px ${16 * s}px`, borderRadius: 8 * s,
        background: 'rgba(0,0,0,0.7)', color: '#fff', fontFamily: 'Menlo, monospace', fontSize: 48 * s, whiteSpace: 'nowrap' }}>
        {`f${String(frame).padStart(4, '0')}  ${time.toFixed(2)}s`}
      </div>
    ) : null}
  </div>
);
}
