import { Circle, Morph, Path, Rect, Scene, Transform, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const shape = Circle({ x: width * 0.24, y: height / 2, r: 40, fill: "#ff757f", stroke: "#ffe6b3" });
  const square = Rect({ x: width * 0.29, y: height / 2, width: 92, height: 92, rx: 6,
    fill: "#78dce8", stroke: "#fff" });
  const style = { x: width * 0.72, y: height / 2, fill: "#8770c9", stroke: "#ded6ff", strokeWidth: 3 };
  const ring = Path({ ...style, d: "M-46,0 A46,46 0 1 1 46,0 A46,46 0 1 1 -46,0 Z M-21,0 A21,21 0 1 0 21,0 A21,21 0 1 0 -21,0 Z M-35,60 Q0,88 35,60" });
  const kite = Path({ ...style, d: "M0,-58 L50,0 0,58 -50,0Z M0,-22 L-19,0 0,22 19,0Z M-48,66 C-18,91 18,49 48,66" });
  const scene = timeline(t => {
    t.play(Transform(shape, square));
    t.play(Morph(ring, kite));
    t.play(Morph(ring, Path({ ...style, d: "M-52,0 C-52,-65 52,-65 52,0 C52,58 -52,58 -52,0Z" })));
  });
  return <Scene scene={scene} time={time} width={width} height={height} />;
}
