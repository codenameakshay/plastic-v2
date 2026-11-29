import { Scene } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const { editorial: e } = Scene;
  const { duration, params } = __MOTION_DATA__;
  const f = e.frame(width, height);
  const color = e.palette;
  const count = params.code.split("\n").length;
  const steps = params.steps.length ? params.steps : [
    { lines: [1], caption: "Start here" },
    ...(count > 1 ? [{ lines: [count], caption: "Read through to the end" }] : []),
  ];
  const beat = (duration - Math.min(e.timing.exit, duration / 4)) / steps.length;
  const index = Math.max(0, Math.min(steps.length - 1, Math.floor(time / beat)));
  const active = steps[index];
  const y = f.top + (f.portrait ? e.space.xs : e.space.lg);
  const title = e.text(f, "title", params.title, { y, balance: true });
  const labelY = y + title.height + 14;
  const step = e.text(f, "label", `Step ${index + 1} of ${steps.length}`, { y: labelY, fill: color.accent, strong: true });
  const panelY = labelY + step.height + 28;
  const panel = e.code(f, e.codeWindow(f, params, active.lines), { y: panelY, maxHeight: f.bottom - panelY - 218 });
  const caption = e.text(f, "body", active.caption, { y: panelY + panel.height + 30, fill: color.secondary });
  const cue = e.cue(time, duration);
  return <svg width={width} height={height} viewBox={`0 0 ${f.w} ${f.h}`}>
    <rect width={f.w} height={f.h} fill={color.canvas} opacity={e.backdrop(time, duration)} />
    <g {...cue}>
      {title.node}
      {step.node}
      {panel.node}
      {caption.node}
    </g>
  </svg>;
}
