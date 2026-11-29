import { Scene } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const { editorial: e } = Scene;
  const { duration, params } = __MOTION_DATA__;
  const f = e.frame(width, height), color = e.palette;
  const { step, count, rows } = e.rankBeat(params.series, time, duration);
  const max = Math.max(1, ...params.series.flatMap(({ values }) => values));
  const top = f.portrait ? f.top + e.space.xs : Math.max(f.top + 64, f.h * 0.33 - rows.length * 44);
  const title = e.text(f, "title", params.title, { y: top });
  const labelY = top + title.height + 14;
  const phase = e.text(f, "deck", e.rankCaption(step, count, params.snapshots, params.unit), { y: labelY, fill: color.secondary });
  const start = labelY + phase.height + e.space.lg;
  const rowHeight = Math.min(f.portrait ? 206 : 158, (f.bottom - start) / rows.length);
  const cue = e.cue(time, duration);
  return <svg width={width} height={height} viewBox={`0 0 ${f.w} ${f.h}`}>
    <rect width={f.w} height={f.h} fill={color.canvas} opacity={e.backdrop(time, duration)} />
    <g {...cue}>
      {title.node}
      {phase.node}
      {e.barRows(f, rows.map((row, i) => ({ ...row,
        ...(step === 0 ? e.barEntrance(time, i, 0.08) : {}),
        focus: params.emphasis === row.i || params.emphasis === row.label })),
        { y: start, rowHeight, max, showRank: true, stacked: f.portrait && rowHeight >= 116 })}
    </g>
  </svg>;
}
