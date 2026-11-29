import { CodeBlock, codeBlock, Focus, Scene, ScrollTo,
  parallel, step, timeline, TypeOn } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const { palette: color, type } = Scene;
  const { duration, params } = __MOTION_DATA__;
  const lines = params.code.split("\n");
  const steps = params.steps.length ? params.steps : [
    { lines: [1], caption: "Start here" },
    ...(lines.length > 1 ? [{ lines: [lines.length], caption: "Read through to the end" }] : []),
  ];
  const reveal = duration * 0.22;
  const beat = duration * 0.78 / steps.length;
  const block = codeBlock(params.code, {
    x: 44, y: 110, width: 872, lang: params.language, fontSize: 27,
    visibleLines: 7, lineNumbers: true, padding: 24,
  });
  const scene = timeline(t => {
    t.play(TypeOn(block, { by: "line" }), reveal, { ease: "outCubic" });
    for (const { lines } of steps) {
      t.play(parallel(
        step(Focus(block, lines), beat * 0.24, { ease: "smooth" }),
        step(ScrollTo(block, Math.min(...lines)), beat * 0.24, { ease: "smooth" }),
      ));
      t.wait(beat * 0.76);
    }
  });
  const index = Math.min(steps.length - 1, Math.floor((time - reveal) / beat));
  const caption = index < 0 ? "Read the source" : steps[index].caption;
  return <svg width={width} height={height} viewBox="0 0 960 540" fontFamily={type.family}>
    <rect width={960} height={540} fill={color.canvas} />
    <text x={44} y={77} fill={color.ink} fontSize={type.title} fontWeight={type.strong}>Read the code</text>
    <text x={916} y={77} textAnchor="end" fill={color.secondary} fontSize={type.label}>
      Step {Math.max(0, index + 1)} of {steps.length}
    </text>
    <svg x={44} y={110} width={872} height={310} viewBox="44 110 872 310" overflow="hidden">
      <CodeBlock block={block} scene={scene} time={time} />
    </svg>
    <text x={44} y={469} fill={color.ink} fontSize={Math.min(27, 1360 / Math.max(1, caption.length))}>{caption}</text>
  </svg>;
}
