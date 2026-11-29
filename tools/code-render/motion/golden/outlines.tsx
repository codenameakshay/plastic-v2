import { Arrow, Create, Dot, Line, Path, Rect, Scene, Text, parallel, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const fill = "#173e54";
  const stroke = "#78dce8";
  const scene = timeline(t => t.play(parallel(
    Create(Rect({ x: 60, y: 52, width: 76, height: 42, rx: 11, stroke, fill })),
    Create(Line({ x: 124, y: 37, dx: 82, dy: 28, stroke })),
    Create(Arrow({ x: 229, y: 65, dx: 69, dy: -26, head: 15, stroke })),
    Create(Path({ x: 31, y: 134, d: "M 0 0 Q 40 -65 80 0 Z", stroke, fill })),
    Create(Dot({ x: 152, y: 125, r: 10, fill: "#8de2c0" })),
    Create(Text({ x: 237, y: 125, text: "Outline", size: 32, stroke, fill, strokeWidth: 1 })),
  )));
  return <Scene scene={scene} time={time} width={width} height={height} />;
}
