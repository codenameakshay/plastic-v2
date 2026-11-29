import { Create, Plot, Scene, Tex, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const { editorial: e } = Scene;
  const { duration, params } = __MOTION_DATA__;
  const f = e.frame(width, height), color = e.palette;
  const y = f.top + (f.portrait ? e.space.xs : e.space.sm);
  const x = f.left + (f.portrait ? 100 : 128);
  const expression = params.expression.trim() || ({ linear: "x", square: "x^2", cube: "x^3",
    sin: "sin(x)", cos: "cos(x)", exp: "exp(x)" })[params.preset];
  const latex = e.formulaLabel(expression);
  let size = f.type.title.fontSize;
  const natural = Tex(latex, { size });
  size *= Math.min(1, (f.right - x) / (2 * natural.bounds[2]));
  const halfWidth = natural.bounds[2] * size / f.type.title.fontSize;
  const halfHeight = natural.bounds[3] * size / f.type.title.fontSize;
  const title = Tex(latex, { size, x: x + halfWidth, y: y + halfHeight, fill: color.ink });
  const curve = x => __MOTION_CURVE__;
  const labelSize = f.type.axis.fontSize;
  const chartY = y + 2 * halfHeight + (f.portrait ? 142 : 116);
  const chartBottom = f.bottom - (f.portrait ? 124 : 92);
  const axes = e.Axes({
    x, y: chartY, width: f.right - x - 43, height: Math.max(120, chartBottom - chartY),
    xRange: params.domain, yRange: params.range, xLabel: params.xLabel, yLabel: params.yLabel,
    xTicks: e.ticks(params.domain), yTicks: e.ticks(params.range), labelSize, grid: true,
    edgeLabels: true, formatTick: e.decimal,
  });
  const point = params.tangentPoint;
  const plot = Plot(curve, { axes, stroke: point === null ? color.accent : color.muted, strokeWidth: 5 });
  const draw = Math.min(e.timing.enter, duration * 0.25);
  const hasTangent = point !== null && plot.at(point);
  const stages = hasTangent ? 3 : 2;
  const stageHold = Math.min(e.timing.hold, Math.max(0, (duration - e.timing.exit) / stages - draw));
  const annotationsAt = 2 * (draw + stageHold);
  const scene = timeline(t => {
    t.add(title, ...axes.shapes);
    t.wait(draw + stageHold);
    t.play(Create(plot), draw, { ease: "editorialOut" });
  });
  const cue = e.cue(time, duration);
  return <svg width={width} height={height} viewBox={`0 0 ${f.w} ${f.h}`}>
    <rect width={f.w} height={f.h} fill={color.canvas} opacity={e.backdrop(time, duration)} />
    <g {...cue}>
      {e.render({ scene, time, width: f.w, height: f.h })}
      {hasTangent && e.plotAnnotations(f, plot, { tangent: point, opacity: e.timing.easeOut((time - annotationsAt) / draw) })}
    </g>
  </svg>;
}
