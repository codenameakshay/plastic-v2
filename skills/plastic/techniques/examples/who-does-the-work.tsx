import { Scene } from "plastic/motion";

export default function Graphic({ time, width, height }: { time: number; width: number; height: number }) {
  const { editorial: e } = Scene;
  const f = e.frame(width, height), color = e.palette;
  const data = [
    { label: "GPT-6.1 Sol", value: 762 }, { label: "Sonnet 5.5", value: 744 },
    { label: "Haiku 5.5", value: 715 }, { label: "GPT-6 Luna", value: 606 },
    { label: "Opus 5.5", value: 353 }, { label: "Grok 4.6", value: 203 },
    { label: "GPT-6 Astra", value: 148 },
  ];
  const narrow = f.portrait;
  const y = f.top + (narrow ? e.space.xs : e.space.sm);
  const title = e.text(f, "title", "Who does the work", { y });
  const subtitleY = y + title.height + 9;
  const subtitle = e.text(f, "deck", "Child threads by model · Sep 18 to Nov 17",
    { y: subtitleY, fill: color.secondary });
  const start = subtitleY + subtitle.height + e.space.lg;
  const rowHeight = narrow ? 100 : 76;
  const camera = { r: narrow ? 82 : 144, x: f.right - (narrow ? 82 : 144), y: f.bottom - (narrow ? 82 : 151) };
  const phase = time < 4 ? [] : time < 8.5 ? [1, 2] : time < 17.1 ? [4] : [0];
  const takeaway = time >= 20.4
    ? { text: "Claude writes it. Codex reviews it.", from: 20.4, until: 24 }
    : time >= 14.1 && time < 17.35
      ? { text: "You don't pay the head chef to chop onions.", from: 14.1, until: 17.35 }
      : time >= 6.15 && time < 8.6
        ? { text: "≈ 1,500 threads, mostly the cheap tiers", from: 6.15, until: 8.6 }
        : null;
  const takeawayY = start + rowHeight * data.length + e.space.lg;
  const intro = e.cue(time, 24);
  return <svg width={width} height={height} viewBox={`0 0 ${f.w} ${f.h}`}>
    <rect width={f.w} height={f.h} fill={color.canvas} opacity={e.backdrop(time, 24)} />
    <g {...intro}>
      {title.node}
      {subtitle.node}
      {e.barRows(f, data.map((row, i) => {
        return { ...row, ...e.barEntrance(time, i, 0.15), focus: phase.includes(i) };
      }), { y: start, rowHeight, max: 800, right: narrow ? f.right : f.right - 350 })}
      <circle cx={camera.x} cy={camera.y} r={camera.r} fill={color.surface} stroke={color.rule} strokeWidth={2}
        data-camera-slot="speaker" />
      {takeaway && <g {...e.cue(time - takeaway.from, takeaway.until - takeaway.from)}>
        <path d={`M${f.left} ${takeawayY - 19}h64`} stroke={color.secondary} strokeWidth={4} />
        {e.text(f, "body", takeaway.text, { y: takeawayY, balance: true,
          width: narrow ? f.inner : camera.x - camera.r - f.left - 42, strong: true }).node}
      </g>}
    </g>
  </svg>;
}
