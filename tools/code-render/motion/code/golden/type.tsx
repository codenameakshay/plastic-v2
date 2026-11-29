import { CodeBlock, codeBlock, timeline, parallel, step, TypeOn } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const chars = codeBlock("const role = '👩‍💻';\n\treturn role;\n\n// End", {
    x: 14, y: 12, lineNumbers: true, fontSize: 15, padding: 12,
  });
  const lines = codeBlock("fn greet() {\n    println!(\"Offline\");\n}", {
    x: 14, y: 138, lang: "rust", theme: "github-light", fontSize: 15, padding: 12,
  });
  const scene = timeline(t => t.play(parallel(step(TypeOn(chars), 2), step(TypeOn(lines, { by: "line" }), 2))));
  return <svg width={width} height={height}>
    <CodeBlock block={chars} scene={scene} time={time} />
    <CodeBlock block={lines} scene={scene} time={time} />
  </svg>;
}
