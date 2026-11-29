import { clamp } from "../easing.mjs";

function Glyph({ glyph, transform = glyph.transform, opacity, progress, paint }) {
  const { art } = glyph;
  const matrix = `matrix(${transform.join(" ")})`;
  if (art.kind === "svg") {
    return <g transform={matrix} opacity={opacity}>
      <svg x={art.x} y={art.y} width={art.width} height={art.height} viewBox={art.viewBox} overflow="hidden">
        {art.children.map((child, i) => <Glyph key={i} glyph={child} progress={progress} paint={paint} />)}
      </svg>
    </g>;
  }
  const { fill, stroke, strokeWidth } = paint;
  const naturalStroke = stroke !== "none" && strokeWidth > 0 ? stroke : art.weight > 0 ? fill : "none";
  const naturalWidth = stroke !== "none" && strokeWidth > 0 ? strokeWidth : art.weight;
  const strokeEnd = 0.72;
  const draft = progress < 1;
  const ink = draft && naturalStroke === "none" ? fill : naturalStroke;
  const draw = clamp(progress / strokeEnd);
  const fillProgress = clamp((progress - strokeEnd) / (1 - strokeEnd));
  return <path d={art.d} transform={matrix} opacity={opacity}
    fill={art.weight ? "none" : fill} fillOpacity={fillProgress}
    stroke={ink} strokeWidth={naturalWidth || (draft ? 17 : 0)}
    strokeOpacity={naturalStroke === "none" ? 1 - fillProgress : 1}
    strokeLinejoin="round" strokeLinecap="round"
    {...(draft && draw < 1 && { pathLength: 1, strokeDasharray: "1 1", strokeDashoffset: 1 - draw })} />;
}

export function TexGlyphs({ s, fill, stroke }) {
  const scale = Math.max(Number.EPSILON, s.size / 1000);
  const poses = s.texMorph ?? s.model.glyphs.map(glyph => ({ glyph }));
  const paint = { fill, stroke, strokeWidth: Math.max(0, s.strokeWidth) / scale };
  const lag = 0.38;
  const playhead = (s.draw ?? 1) * (1 + Math.max(0, poses.length - 1) * lag);
  return <g transform={`scale(${scale})`}>
    {poses.map((pose, i) => {
      const progress = s.draw === undefined || s.draw >= 1 ? 1 : clamp(playhead - i * lag);
      return progress > 0 && <Glyph key={i} {...pose} progress={progress} paint={paint} />;
    })}
  </g>;
}
