import { CodeBlock, codeBlock, timeline, Focus, Dim, Callout, ScrollTo } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const block = codeBlock([
    'import { veryLongNameForTheReport } from "./report";',
    '',
    'const data = load("batch");',
    'const report = format(data);',
    'publish(report);',
    '// Retain a local copy',
  ].join("\n"), { x: 12, y: 14, lineNumbers: true, padding: 15, fontSize: 13, visibleLines: 4 });
  const scene = timeline(t => {
    t.add(block);
    t.play(Focus(block, [3]), 0.5, { ease: "outCubic" });
    t.play(Dim(block, [2, 3]), 0.5);
    t.play(ScrollTo(block, 3), 1, { ease: "inOutCubic" });
    t.play(Callout(block, 4, "Format before publishing"), 0.5);
    t.wait(0.5);
    t.play(Callout(block, 4, null), 0.5);
  });
  return <svg width={width} height={height}><CodeBlock block={block} scene={scene} time={time} /></svg>;
}
