import { Axes, Create, CurveDot, FadeIn, Plot, Scene, TangentLine,
  parallel, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const { palette: color, type } = Scene;
  const { duration, params } = __MOTION_DATA__;
  const curve = x => __MOTION_CURVE__;
  const axes = Axes({
    x: 92, y: 104, width: 770, height: 352, xRange: params.domain, yRange: params.range,
    xLabel: params.xLabel, yLabel: params.yLabel, xTicks: 7, yTicks: 5, labelSize: type.label, grid: true,
  });
  const point = params.tangentPoint;
  const plot = Plot(curve, { axes, stroke: point === null ? color.accent : color.secondary, strokeWidth: 4 });
  const scene = timeline(t => {
    t.play(Create(axes), duration * 0.16);
    t.play(Create(plot), duration * 0.55, { ease: "smooth" });
    if (point !== null && plot.at(point)) {
      const dot = CurveDot(plot, { x: point, r: 6, fill: color.accent });
      const tangent = TangentLine(plot, { x: point, length: 120, stroke: color.accent, strokeWidth: 2 });
      t.play(parallel(FadeIn(tangent), FadeIn(dot)), duration * 0.16);
    }
  });
  const formula = `f(x) = ${params.expression.trim() || params.preset}`;
  return <svg width={width} height={height} viewBox="0 0 960 540" fontFamily={type.family}>
    <rect width={960} height={540} fill={color.canvas} />
    <text x={48} y={70} fill={color.ink} fontWeight={type.strong}
      fontSize={Math.min(type.title, 1680 / formula.length)}>{formula}</text>
    <Scene scene={scene} time={time} width={960} height={540} />
  </svg>;
}
