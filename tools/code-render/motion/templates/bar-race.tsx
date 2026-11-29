import { BarRace, ChartTo, Scene, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const { palette: color, type } = Scene;
  const { duration, params } = __MOTION_DATA__;
  const steps = params.series[0].values.length;
  const dataAt = step => params.series.map(({ label, values }) => ({ label, value: values[step] }));
  const max = Math.max(1, ...params.series.flatMap(({ values }) => values));
  const race = BarRace({ x: 245, y: 119, width: 540, height: 348, max, data: dataAt(0),
    emphasis: params.emphasis });
  const beat = duration / steps;
  const scene = timeline(t => {
    t.add(...race.shapes);
    for (let step = 1; step < steps; step++) {
      t.wait(beat * 0.32);
      t.play(ChartTo(race, dataAt(step), { ease: "smooth" }), beat * 0.68);
    }
  });
  return <svg width={width} height={height} viewBox="0 0 960 540" fontFamily={type.family}>
    <rect width={960} height={540} fill={color.canvas} />
    <text x={48} y={79} fill={color.ink} fontSize={type.title} fontWeight={type.strong}>Rank over time</text>
    <text x={912} y={78} textAnchor="end" fill={color.secondary} fontSize={type.label}
      style={{ fontVariantNumeric: "tabular-nums" }}>
      Step {Math.min(steps, 1 + Math.floor(time / beat))} of {steps}
    </text>
    <Scene scene={scene} time={time} width={960} height={540} />
  </svg>;
}
