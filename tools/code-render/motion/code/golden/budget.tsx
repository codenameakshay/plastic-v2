import { CodeBlock, codeBlock, timeline, MorphCode } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const lines = Array.from({ length: 29 }, (_, i) => `const value${i} = transform(entry${i}, "report");`);
  const a = codeBlock([...lines, "publish(report);"].join("\n"), {
    x: 384, y: 48, width: 1152, fontSize: 20, padding: 24, visibleLines: 30, lineNumbers: true,
  });
  const b = ["const report = createReport();", ...lines].join("\n");
  const scene = timeline(t => t.play(MorphCode(a, b), 1));
  return <svg width={width} height={height}><CodeBlock block={a} scene={scene} time={time} /></svg>;
}
