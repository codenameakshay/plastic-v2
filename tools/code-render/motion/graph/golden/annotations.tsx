import {
  Axes, CountTo, Counter, CurveDot, MoveAlongPath, Plot, Scene,
  SecantLine, SecantToTangent, TangentLine, parallel, timeline,
} from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const axes = Axes({ x: 42, y: 35, width: 277, height: 148, xRange: [-2, 2], yRange: [0, 5],
    xTicks: [-2, -1, 0, 1, 2], yTicks: [1, 2, 3, 4, 5], grid: true, stroke: "#8b97aa" });
  const plot = Plot(x => 0.9 * x ** 2 + 0.55, { axes, stroke: "#78dce8", strokeWidth: 3 });
  const dot = CurveDot(plot, { x: 0.55, r: 5, fill: "#a9dc76" });
  const tangent = TangentLine(plot, { x: 0.55, length: 106, stroke: "#a9dc76", strokeWidth: 3 });
  const secant = SecantLine(plot, { x: -1.1, dx: -0.55, length: 106, stroke: "#ff6188", strokeWidth: 3 });
  const count = Counter({ x: width / 2, y: 221, value: 0.55, decimals: 2, prefix: "x = ", suffix: " m", fill: "#a9dc76" });
  const scene = timeline(t => {
    t.add(...axes.shapes, plot, secant, tangent, dot, count);
    t.play(parallel(SecantToTangent(secant), MoveAlongPath(dot, plot, { to: 1.6 }),
      MoveAlongPath(tangent, plot, { to: 1.6 }), CountTo(count, 1.6)), 1);
  });
  return <Scene scene={scene} time={time} width={width} height={height} />;
}
