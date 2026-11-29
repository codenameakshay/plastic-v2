import { Scene, Tex, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const { editorial: e } = Scene;
  const { duration, params } = __MOTION_DATA__;
  const f = e.frame(width, height), color = e.palette;
  const { steps, highlight } = params;
  const beat = (duration - Math.min(e.timing.exit, duration / 4)) / steps.length;
  const index = Math.max(0, Math.min(steps.length - 1, Math.floor(time / beat)));
  const nextIn = time - index * beat;
  const fade = Math.min(0.15, beat * 0.15);
  const state = (index ? e.timing.easeOut(nextIn / fade) : 1) *
    (index < steps.length - 1 ? e.timing.easeIn((beat - nextIn) / fade) : 1);
  const top = f.top + (f.portrait ? e.space.xs : e.space.lg);
  const title = e.text(f, "title", params.title, { y: top, width: f.inner });
  const label = e.text(f, "label", `Step ${index + 1} of ${steps.length}`,
    { y: top + title.height + 14, fill: color.secondary, strong: true });
  const formulaY = Math.max(f.h * 0.46, top + title.height + 14 + label.height + f.type.math.fontSize);
  const style = { x: f.w / 2, y: formulaY, size: f.type.math.fontSize, fill: highlight };
  let equation = Tex(steps[index].latex, style);
  const [, , halfWidth, halfHeight] = equation.bounds;
  const scale = Math.min(1, f.inner * 0.47 / halfWidth, (f.portrait ? 124 : 152) / halfHeight);
  if (scale < 1) equation = Tex(steps[index].latex, { ...style, size: style.size * scale });
  const scene = timeline(t => t.add(equation));
  const caption = e.text(f, "body", steps[index].caption ?? "", { x: f.w / 2,
    y: formulaY + equation.bounds[3] + (f.portrait ? 70 : 54), fill: color.ink,
    width: f.inner * 0.92, anchor: "middle", balance: true, strong: true });
  const cue = e.cue(time, duration);
  return <svg width={width} height={height} viewBox={`0 0 ${f.w} ${f.h}`}>
    <rect width={f.w} height={f.h} fill={color.canvas} opacity={e.backdrop(time, duration)} />
    <g {...cue}>
      {title.node}
      <g opacity={state}>
        {label.node}
        {e.render({ scene, time, width: f.w, height: f.h })}
        {caption.node}
      </g>
    </g>
  </svg>;
}
