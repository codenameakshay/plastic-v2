import { Scene, Tex, TransformMatchingTex, Write, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const { palette: color, type } = Scene;
  const { duration, params } = __MOTION_DATA__;
  const { steps, highlight } = params;
  const beat = duration / steps.length;
  const elapsed = Math.max(0, Math.min(time, duration));
  const index = Math.min(steps.length - 1, Math.floor(elapsed / beat));
  const caption = steps[index].caption ?? "";
  const equations = steps.map(({ latex }) => {
    const style = { x: 480, y: 258, size: 82, fill: highlight };
    const equation = Tex(latex, style);
    const [, , halfWidth, halfHeight] = equation.bounds;
    const scale = Math.min(1, 405 / halfWidth, 144 / halfHeight);
    return scale < 1 ? Tex(latex, { ...style, size: style.size * scale }) : equation;
  });
  const scene = timeline(t => {
    const [first, ...rest] = equations;
    t.play(Write(first), beat * 0.48);
    t.wait(beat * 0.52);
    for (const next of rest) {
      t.play(TransformMatchingTex(first, next), beat * 0.48, { ease: "smooth" });
      t.wait(beat * 0.52);
    }
  });
  return <svg width={width} height={height} viewBox="0 0 960 540" fontFamily={type.family}>
    <rect width={960} height={540} fill={color.canvas} />
    <text x={44} y={77} fill={color.ink} fontSize={type.title} fontWeight={type.strong}>Work through the equation</text>
    <text x={916} y={77} textAnchor="end" fill={color.secondary} fontSize={type.label}>
      Step {index + 1} of {steps.length}
    </text>
    <Scene scene={scene} time={elapsed} width={960} height={540} />
    <text x={480} y={434} textAnchor="middle" fill={color.ink} fontSize={Math.min(24, 1360 / Math.max(1, caption.length))}>{caption}</text>
  </svg>;
}
