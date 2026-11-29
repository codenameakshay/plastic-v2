import { AreaChart, Axes, BarChart, BarRace, ChartTo, LineChart, Scene, Text, parallel, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const charts = [LineChart, BarChart, AreaChart].map((make, i) => {
    const x = 25 + 155 * i;
    const axes = Axes({ x, y: 39, width: 122, height: 79, yRange: [0, 10],
      xTicks: 0, yTicks: 3, tickLabels: false, grid: true, stroke: "#949eaf" });
    const chart = make({ axes, values: [1, 4, 2], labels: ["A", "B", "C"] });
    const title = Text({ x: x + 61, y: 23, text: ["Line", "Bars", "Area"][i], size: 14 });
    return { axes, chart, title };
  });
  const race = BarRace({ x: 92, y: 172, width: 322, height: 107, max: 10,
    data: [{ label: "Indigo", value: 9 }, { label: "Gold", value: 6 }, { label: "Jade", value: 2 }] });
  const scene = timeline(t => {
    for (const { axes, chart, title } of charts) t.add(...axes.shapes, ...chart.shapes, title);
    t.add(...race.shapes);
    t.play(parallel(...charts.map(({ chart }) => ChartTo(chart, [7, 3, 9])),
      ChartTo(race, [{ label: "Jade", value: 9 }, { label: "Gold", value: 8 }, { label: "Indigo", value: 3 }])), 1);
  });
  return <Scene scene={scene} time={time} width={width} height={height} />;
}
