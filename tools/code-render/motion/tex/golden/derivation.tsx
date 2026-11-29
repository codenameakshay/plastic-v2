import { Scene, Tex, TransformMatchingTex, Write, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const title = Tex(String.raw`\lim_{n\to\infty}\left(\frac{1}{n}\right)=0`, {
    x: width / 2, y: height * 0.28, size: height * 0.102, fill: "#78dce8",
  });
  const options = { x: width / 2, y: height * 0.69, size: height * 0.17, fill: "#ffe6b3" };
  const a = Tex("{{2x}} + {{3}} = {{11}}", options);
  const b = Tex("2x = 11 - 3", { ...options, isolate: ["2x", "3", "11"], fill: "#ffd1a3" });
  const c = Tex(String.raw`{{2x}} = {{8}}\quad\Rightarrow\quad x = 4`, options);
  const scene = timeline(t => {
    t.add(title);
    t.play(Write(a));
    t.wait(0.25);
    t.play(TransformMatchingTex(a, b));
    t.wait(0.25);
    t.play(TransformMatchingTex(a, c));
  });
  return <Scene scene={scene} time={time} width={width} height={height} />;
}
