// size: 1080x1920
// Retro history explainer: a circle (iris) wipe into the next picture. A crisp circle grows from `centre`, ringed by a
// bright white bloom, and shows the incoming picture inside it. With `spin`, the incoming picture turns into place while
// the circle opens (the spin-iris into a portrait). With `glow`, a white halo grows around the circle first (the clean
// white iris before a desk scene). After `end` the incoming picture fills the frame, so the clip can run on as that shot.
// Place it on a track ABOVE the outgoing shot, starting where the wipe starts. Edit CONFIG only; times are clip seconds.
// Assets: incoming = the next shot (photo or video; video plays at graphic time). Without it, `fill` stands in.
export default function Graphic({ time, width, height, assets }) {
const CONFIG = {
  centre: [540, -150], // px of a 1080x1920 frame. [540, -150] opens from above the top edge (the sky iris).
  start: 0.0,
  end: 0.65, // the circle covers the frame by here
  radius: [0, 2600], // px at start and end
  ease: 'in', // 'in' starts slow and accelerates (most irises), 'out' bursts open then slows, 'linear'
  edge: 5, // px of softness on the circle edge. Keep it crisp: a feathered edge was marked down.
  ring: { color: '255,255,255', width: 30, bloom: 140 }, // null for no ring
  glow: null, // { from: 160, to: 4000, at: 0.12 }: a white halo that floods out ahead of the circle
  spin: 0, // degrees the incoming picture starts turned by (e.g. -16), ending level at `end`
  zoom: 1.0, // incoming picture scale at start, ending at 1
  fill: '#2a86dc', // colour inside the circle when there is no asset
  filter: 'none', // CSS filter for the incoming picture, e.g. 'saturate(1.6) contrast(1.1)'
};

const C = CONFIG;
const A = { position: 'absolute' };
const k = Math.max(width / 1080, height / 1920);
const u = Math.max(0, Math.min(1, (time - C.start) / (C.end - C.start)));
const e = C.ease === 'out' ? 1 - Math.pow(1 - u, 3) : C.ease === 'linear' ? u : u * u;
const r = C.radius[0] + (C.radius[1] - C.radius[0]) * e;
const done = time >= C.end;
const [cx, cy] = C.centre;
const mask = done ? 'none' : `radial-gradient(circle at ${cx}px ${cy}px, #000 ${Math.max(0, r - C.edge)}px, transparent ${r}px)`;
const pic = assets && assets.incoming;
const rot = C.spin * (1 - e);
const sc = C.zoom + (1 - C.zoom) * e;
const ring = C.ring && !done && r > 1
  ? `radial-gradient(circle at ${cx}px ${cy}px, rgba(${C.ring.color},0) ${Math.max(0, r - 4)}px, rgba(${C.ring.color},1) ${r}px, rgba(${C.ring.color},0.85) ${r + C.ring.width}px, rgba(${C.ring.color},0) ${r + C.ring.bloom}px)`
  : null;
const g = C.glow ? Math.max(0, Math.min(1, (time - C.start) / C.glow.at)) : 0;
const halo = C.glow && time >= C.start && !done
  ? `radial-gradient(circle at ${cx}px ${cy}px, rgba(255,255,255,1) ${r}px, rgba(255,255,255,0.97) ${r + 60}px, rgba(255,255,255,0) ${r + C.glow.from + (C.glow.to - C.glow.from) * g * g}px)`
  : null;

return (
  <div style={{ ...A, left: 0, top: 0, width, height, overflow: 'hidden' }}>
    <div style={{ ...A, left: (width - 1080 * k) / 2, top: (height - 1920 * k) / 2, width: 1080, height: 1920, transformOrigin: '0 0', transform: `scale(${k})`, overflow: 'hidden' }}>
      {halo ? <div style={{ ...A, inset: 0, background: halo }} /> : null}
      <div style={{ ...A, inset: 0, overflow: 'hidden', maskImage: mask, WebkitMaskImage: mask }}>
        <div style={{ ...A, inset: 0, background: C.fill, transformOrigin: `${cx}px ${Math.max(0, cy)}px`, transform: `rotate(${rot}deg) scale(${sc})` }}>
          {pic ? <img src={pic.url} style={{ ...A, left: -120, top: -120, width: 1320, height: 2160, objectFit: 'cover', filter: C.filter }} /> : null}
        </div>
      </div>
      {ring ? <div style={{ ...A, inset: 0, background: ring }} /> : null}
    </div>
  </div>
);
}
