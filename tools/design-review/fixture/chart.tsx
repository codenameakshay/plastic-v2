import { Create, Plot, Scene, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const kind = "__CHART__";
  const { editorial: e } = Scene;
  const f = e.frame(width, height), color = e.palette;
  const copy = {
    axes: ["Read the timetable", "Eastbound service", "Departures per hour", "Hours after 16:00"],
    "line-chart": ["The 18:00 peak", "Harbor Line", "Boardings per hour"],
    "bar-chart": ["Platform traffic", "Central Station · passengers per train"],
    "area-chart": ["Evening train load", "Westbound service", "Passengers aboard"],
    counter: ["The weekly count", "Harbor Line"],
    "plot-annotations": ["A change in pace", "Coasting distance over time", "Distance (m)", "Time (s)"],
  }[kind];
  const counter = kind === "counter";
  const directBars = kind === "bar-chart";
  const top = f.portrait ? f.top + (counter ? 70 : e.space.xs)
    : f.h * (counter ? 0.255 : directBars ? 0.165 : 0.10);
  const title = e.text(f, "title", copy[0], { y: top });
  const deckY = top + title.height + 12;
  const deck = e.text(f, "deck", copy[1], { y: deckY, fill: color.secondary });
  const plotExample = kind === "plot-annotations";
  const points = kind === "axes" || plotExample;
  const labelSize = f.type.axis.fontSize;
  const x = f.left + (directBars ? 0 : f.portrait ? 106 : 135);
  const right = f.right - (directBars ? 0 : 56);
  const y = deckY + deck.height + (directBars ? (f.portrait ? 75 : 62) : f.portrait ? 124 : 86);
  const bottom = f.bottom - (f.portrait ? 120 : points ? 99 : 44);
  const xs = [0, points ? 4 : 3], ys = plotExample ? [0, 6] : [0, 800];
  const axes = e.Axes({
    x, y, width: right - x, height: bottom - y,
    xRange: xs, yRange: ys, labelSize,
    xTicks: points ? e.ticks(xs) : 0, yTicks: directBars ? 0 : e.ticks(ys),
    grid: !directBars, yLabel: directBars ? undefined : copy[2], xLabel: points ? copy[3] : undefined,
    edgeLabels: true, formatTick: e.decimal,
  });
  const numberY = deckY + deck.height + (f.portrait ? 92 : 69);
  const total = 12480 * e.timing.easeOut((time - 0.12) / e.timing.count);
  const number = e.text(f, "display", e.integer(total), { y: numberY, fill: color.accent });
  const curve = plotExample ? Plot(x => 0.27 * x ** 2 + 0.6, { axes, stroke: color.muted, strokeWidth: 5 }) : null;
  const annotationProgress = e.timing.easeOut((time - 0.81) / e.timing.enter);
  const bars = [270, 390, 610, 430].map((value, i) => ({ label: `Platform 0${i + 1}`, value, focus: i === 2 }));
  const options = { axes, labels: ["16:00", "17:00", "18:00", "19:00"], labelSize,
    values: [270, 422, 731, 508], strokeWidth: kind === "area-chart" ? 3 : 5 };
  const series = kind === "area-chart" ? e.AreaChart(options) : kind === "line-chart" ? e.LineChart(options) : null;
  const scene = timeline(t => {
    if (counter || directBars) return;
    t.add(...axes.shapes);
    if (curve) {
      t.wait(0.12);
      t.play(Create(curve), e.timing.trace, { ease: "editorialOut" });
    }
    if (series) {
      t.wait(0.03);
      t.play(Create(series));
    }
  });
  const intro = e.cue(time, 4);
  return <svg width={width} height={height} viewBox={`0 0 ${f.w} ${f.h}`}>
    <rect width={f.w} height={f.h} fill={color.canvas} opacity={e.backdrop(time, 4)} />
    <g {...intro}>
      {title.node}
      {deck.node}
      {e.render({ scene, time, width: f.w, height: f.h })}
      {curve && e.plotAnnotations(f, curve, { tangent: 1.12, secant: [2.1, 3.56], opacity: annotationProgress })}
      {directBars && e.barRows(f, bars.map((row, i) => ({ ...row, ...e.barEntrance(time, i, 0.10) })),
        { y, max: 650, rowHeight: f.portrait ? 218 : 155, stacked: f.portrait })}
      {counter && <g>
        {number.node}
        {e.text(f, "body", "passenger journeys this week", {
          y: numberY + number.height + e.space.sm, fill: color.secondary,
        }).node}
      </g>}
    </g>
  </svg>;
}
