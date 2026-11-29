import { FadeIn, GrowFrom, Rect, Scene, Text,
  parallel, step, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const { palette: color, type } = Scene;
  const { duration, params } = __MOTION_DATA__;
  const accent = Rect({ x: 480, y: 166, width: 100, height: 6, rx: 3, fill: params.accent });
  const title = Text({
    x: 480, y: 252, text: params.title, fill: color.ink, weight: type.strong,
    size: Math.min(68, 1180 / params.title.length),
  });
  const subtitle = Text({
    x: 480, y: 336, text: params.subtitle, fill: color.secondary, weight: type.regular,
    size: Math.min(30, 1100 / Math.max(1, params.subtitle.length)),
  });
  const scene = timeline(t => {
    t.play(GrowFrom(accent, "left"), duration * 0.17, { ease: "outCubic" });
    t.play(parallel(
      step(FadeIn(title, { shift: [0, 25] }), duration * 0.26, { ease: "outCubic" }),
      step(FadeIn(subtitle, { shift: [0, 14] }), duration * 0.26, { ease: "outCubic" }),
    ));
  });
  return <svg width={width} height={height} viewBox="0 0 960 540">
    <rect width={960} height={540} fill={color.canvas} />
    <Scene scene={scene} time={time} width={960} height={540} />
  </svg>;
}
