import { CodeBlock, codeBlock, timeline, MorphCode } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const a = codeBlock("const total = x + x;\nlog(total);", {
    x: 12, y: 14, lineNumbers: true, padding: 15, width: 420, fontSize: 21, visibleLines: 4,
  });
  const b = "const x = 10;\nconst total = x * x;\nlog(total);";
  const scene = timeline(t => {
    t.add(a);
    t.wait(0.25);
    t.play(MorphCode(a, b), 1, { ease: "inOutCubic" });
    t.wait(0.25);
    t.play(MorphCode(a, "log(total);"), 1);
  });
  return <svg width={width} height={height}><CodeBlock block={a} scene={scene} time={time} /></svg>;
}
