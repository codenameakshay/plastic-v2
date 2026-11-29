import { Axes, Create, Plot, Scene, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const axes = Axes({ x: 49, y: 34, width: width - 96, height: height - 72,
    xRange: [-4, 4], yRange: [-1.5, 1.5], xLabel: "x", yLabel: "f(x)", grid: true });
  const plot = Plot(x => Math.abs(x) < 0.23 ? NaN : Math.sin(x), { axes, stroke: "#78dce8", strokeWidth: 3 });
  const scene = timeline(t => {
    t.play(Create(axes), 1);
    t.play(Create(plot), 1);
  });
  return <Scene scene={scene} time={time} width={width} height={height} />;
}
