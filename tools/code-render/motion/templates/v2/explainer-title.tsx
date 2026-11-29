import { Scene } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const { editorial: e } = Scene;
  const { duration, params } = __MOTION_DATA__;
  const f = e.frame(width, height);
  const color = e.palette;
  const title = e.text(f, "headline", params.title, { y: 0, width: f.inner, balance: true });
  const deck = e.text(f, "deck", params.subtitle, { y: 0, width: f.inner, fill: color.secondary });
  const gap = e.space.sm;
  const total = title.height + gap + deck.height;
  const y = Math.max(f.top + 30, (f.h - total) * 0.53);
  const intro = e.cue(time, duration);
  const supporting = e.cue(time, duration, e.timing.stagger);
  return <svg width={width} height={height} viewBox={`0 0 ${f.w} ${f.h}`}>
    <rect width={f.w} height={f.h} fill={color.canvas} opacity={e.backdrop(time, duration)} />
    <g {...intro}>
      <path d={`M${f.left} ${y - 30}h68`} fill="none" stroke={params.accent} strokeWidth={5} />
      <g transform={`translate(0 ${y})`}>{title.node}</g>
    </g>
    <g {...supporting}>
      <g transform={`translate(0 ${y + title.height + gap})`}>{deck.node}</g>
    </g>
  </svg>;
}
