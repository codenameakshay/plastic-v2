import { Scene } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const { editorial: e } = Scene;
  const { duration, params } = __MOTION_DATA__;
  const f = e.frame(width, height);
  const color = e.palette;
  const y = f.top + (f.portrait ? e.space.xs : e.space.lg);
  const title = e.text(f, "title", params.title, { y, balance: true });
  const edit = e.codeDiffPhase(time, duration);
  const labelY = y + title.height + 14;
  const phase = e.text(f, "label", edit.after ? "After" : "Before", { y: labelY, fill: color.accent, strong: true });
  const panelY = labelY + phase.height + 28;
  const panel = e.code(f, e.codeDiff(f, params, edit), { y: panelY, maxHeight: f.bottom - panelY });
  return <svg width={width} height={height} viewBox={`0 0 ${f.w} ${f.h}`}>
    <rect width={f.w} height={f.h} fill={color.canvas} opacity={e.backdrop(time, duration)} />
    <g {...e.cue(time, duration)}>
      {title.node}
      {phase.node}
      {panel.node}
    </g>
  </svg>;
}
