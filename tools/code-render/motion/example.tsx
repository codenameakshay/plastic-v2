import {
  Arrow, Circle, Dot, Line, Path, Rect, Text, camera,
  Create, FadeIn, FadeOut, GrowFrom, Indicate, MoveTo, Rotate, Transform,
  Scene, parallel, step, timeline,
} from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const circle = Circle({ x: 58, y: 54, r: 31, stroke: "#7cdbeb", fill: "#235465", strokeWidth: 3 });
  const rect = Rect({ x: 158, y: 54, width: 68, height: 49, rx: 9, stroke: "#8de2c0", fill: "#264a47" });
  const line = Line({ x: 247, y: 42, dx: 43, dy: 7, stroke: "#f4f2e8", strokeWidth: 3 });
  const arrow = Arrow({ x: 38, y: 140, dx: 44, dy: -30, head: 10, stroke: "#ffd874", strokeWidth: 3 });
  const path = Path({ x: 118, y: 134, d: "M 0 0 C 12 -42 28 42 49 0 S 82 -35 92 -7", stroke: "#ac9afa", strokeWidth: 3 });
  const dot = Dot({ x: 232, y: 139, r: 6, fill: "#fa8a92" });
  const label = Text({ x: 272, y: 139, text: "Orbit", size: 23, weight: 500 });
  const view = camera({ x: 160, y: 90 });
  const scene = timeline(t => {
    t.add(line, arrow, path, dot, view);
    t.play(parallel(
      Create(circle),
      GrowFrom(rect, "left"),
      step(FadeIn(label, { shift: [0, 20] }), 1, { ease: "outCubic" }),
      Rotate(line, 45),
      Transform(arrow, Arrow({ x: 32, y: 133, dx: 64, dy: -9, head: 16, stroke: "#ef9a65", strokeWidth: 3 })),
      MoveTo(path, [110, 115]),
      Indicate(dot, { scale: 1.6 }),
    ));
    t.wait(0.25);
    t.play(FadeOut(label, { shift: [20, -8] }), 1);
    t.play(Transform(view, camera({ x: 133, y: 77, scale: 1.35 })), 1);
  });
  return (
    <svg width={width} height={height} viewBox="0 0 320 180">
      <Scene scene={scene} time={time} width={320} height={180} />
    </svg>
  );
}
