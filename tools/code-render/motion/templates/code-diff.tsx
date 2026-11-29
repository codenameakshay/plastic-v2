import { CodeBlock, codeBlock, MorphCode, Scene, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const { palette: color, type } = Scene;
  const { duration, params } = __MOTION_DATA__;
  const options = {
    x: 44, y: 110, width: 872, lang: params.language, fontSize: 27,
    visibleLines: 7, lineNumbers: true, padding: 24,
  };
  const before = codeBlock(params.before, options);
  const scene = timeline(t => {
    t.add(before);
    t.wait(duration * 0.2);
    t.play(MorphCode(before, params.after), duration * 0.55, { ease: "inOutCubic" });
  });
  const progress = Math.max(0, Math.min(1, (time / duration - 0.2) / 0.55));
  return <svg width={width} height={height} viewBox="0 0 960 540" fontFamily={type.family}>
    <rect width={960} height={540} fill={color.canvas} />
    <text x={44} y={77} fill={color.ink} fontSize={type.title} fontWeight={type.strong}>What changed</text>
    <svg x={44} y={110} width={872} height={310} viewBox="44 110 872 310" overflow="hidden">
      <CodeBlock block={before} scene={scene} time={time} />
    </svg>
    <text x={44} y={473} fill={color.secondary} fontSize={type.label}>Before</text>
    <text x={916} y={473} textAnchor="end" fill={color.secondary} fontSize={type.label}>After</text>
    <rect x={146} y={462} width={678} height={8} rx={4} fill={color.rule} />
    <rect x={146} y={462} width={678 * progress} height={8} rx={4} fill={color.accent} />
  </svg>;
}
