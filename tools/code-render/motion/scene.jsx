import { useId } from "react";
import { allowed } from "../runtime/core.js";
import { clamp } from "./easing.mjs";
import { arrowHead } from "./shapes.mjs";
import { pulsePaint } from "./animations.mjs";
import { motionPalette, motionType } from "./graph/style.mjs";
import { TexGlyphs } from "./tex/glyphs.jsx";
import { editorial } from "./editorial-layout.jsx";
import { editorialFonts } from "./editorial.mjs";
import { EditorialAxes } from "./graph/axes.mjs";
import { EditorialAreaChart, EditorialBarChart, EditorialLineChart } from "./graph/charts.mjs";

function dash(progress) {
  return progress >= 1 ? {} : {
    pathLength: 1, strokeDasharray: "1 1", strokeDashoffset: 1 - progress,
  };
}

function ArrowSvg({ s, paint, progress }) {
  const { dx, dy } = s;
  const [[ax, ay], [bx, by]] = arrowHead(s);
  const head = `M ${ax} ${ay} L ${dx} ${dy} L ${bx} ${by}`;
  const shaftLength = Math.hypot(dx, dy);
  if (shaftLength === 0) return null;
  const wingLength = Math.hypot(dx - ax, dy - ay);
  const drawn = (shaftLength + 2 * wingLength) * progress;
  return (
    <g>
      <line x1={0} y1={0} x2={dx} y2={dy} {...paint} fill="none"
        {...dash(clamp(drawn / shaftLength))} />
      {wingLength > 0 && drawn > shaftLength &&
        <path d={head} {...paint} {...dash(clamp((drawn - shaftLength) / (2 * wingLength)))} />}
    </g>
  );
}

function ShapeSvg({ s, family }) {
  const { draw = 1, fade = 1, shift, grow, pulse } = s;
  if (draw <= 0 || fade <= 0 || grow?.scale === 0 || s.opacity <= 0) return null;
  const stroke = pulsePaint(s.stroke, pulse);
  const fill = pulsePaint(s.fill, pulse);
  const hasStroke = stroke !== "none" && s.strokeWidth > 0;
  // Reserve the end of Create for fill. Stroke-only shapes draw for the whole cue.
  const strokeShare = fill !== "none" && s.kind !== "line" ? 0.75 : 1;
  const progress = hasStroke ? clamp(draw / strokeShare) : 1;
  const fillOpacity = hasStroke && strokeShare < 1 ? clamp((draw - strokeShare) / (1 - strokeShare)) : draw;
  const paint = { stroke, fill, strokeWidth: Math.max(0, s.strokeWidth), fillOpacity };
  const outline = { ...paint, ...dash(progress) };
  let svg;
  switch (s.kind) {
    case "circle":
    case "dot":
      svg = <circle r={Math.max(0, s.r)} {...outline} />;
      break;
    case "rect": {
      const width = Math.max(0, s.width);
      const height = Math.max(0, s.height);
      svg = <rect x={-width / 2} y={-height / 2} width={width} height={height} rx={Math.max(0, s.rx)} {...outline} />;
      break;
    }
    case "line":
      svg = <line x1={0} y1={0} x2={s.dx} y2={s.dy} {...outline} />;
      break;
    case "arrow":
      svg = <ArrowSvg s={s} family={family} paint={paint} progress={progress} />;
      break;
    case "path":
      svg = <path d={s.d} {...outline} />;
      break;
    case "tex":
      svg = <TexGlyphs s={s} fill={fill} stroke={stroke} />;
      break;
    case "text": {
      // SVG text has no pathLength. Reveal its outline with a left-to-right clip.
      const clipPath = progress < 1 ? `inset(-100% ${(1 - progress) * 100}% -100% -100%) fill-box` : undefined;
      svg = <text textAnchor={s.anchor ?? "middle"} dominantBaseline="central" fontFamily={family}
        fontSize={Math.max(0, s.size)} fontWeight={s.weight}
        style={{ clipPath, fontVariantNumeric: s.tabular ? "tabular-nums" : undefined }} {...paint}>{s.text}</text>;
      break;
    }
    default: throw new TypeError(`unknown motion shape: ${s.kind}`);
  }

  const x = s.x + (shift?.x ?? 0);
  const y = s.y + (shift?.y ?? 0);
  const scale = s.scale * (pulse?.scale ?? 1);
  // Keep the chosen local point fixed under growth, even on rotated shapes.
  const growTransform = grow
    ? ` translate(${grow.x * (1 - grow.scale)} ${grow.y * (1 - grow.scale)}) scale(${grow.scale})` : "";
  return <g opacity={clamp(s.opacity * fade)}
    transform={`translate(${x} ${y}) rotate(${s.angle}) scale(${scale})${growTransform}`}>{svg}</g>;
}

function SceneSvg({ scene, time, width, height, family }) {
  const scope = useId();
  const { objects, camera: view } = scene.at(time);
  const labelledGrids = new Set(objects.filter(s => s.visible && s.labelledGrid).map(s => s.labelledGrid));
  const gridMasks = new Map(objects.filter(s => s.visible && s.occludesGrid).map(s => [s.occludesGrid, s.d]));
  const transform = view
    ? `translate(${width / 2} ${height / 2}) scale(${Math.max(Number.EPSILON, view.scale)}) translate(${-view.x} ${-view.y})`
    : undefined;
  return (
    <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} xmlns="http://www.w3.org/2000/svg">
      <g transform={transform}>
        {objects.map((s, i) => {
          if (!s.visible || labelledGrids.has(s.gridId)) return null;
          const key = s.id == null ? `index:${i}` : `id:${s.id}`;
          const graphic = <ShapeSvg key={key} s={s} family={family} />;
          const mask = gridMasks.get(s.gridId);
          if (!mask) return graphic;
          const id = `editorial-area-grid-${scope}-${i}`;
          return <g key={key}>
            <mask id={id} maskUnits="userSpaceOnUse" x={0} y={0} width={width} height={height}>
              <rect width={width} height={height} fill="white" />
              <path d={mask} fill="black" />
            </mask>
            <g mask={`url(#${id})`}>{graphic}</g>
          </g>;
        })}
      </g>
    </svg>
  );
}

export function Scene(props) {
  return <SceneSvg {...props} family={motionType.family} />;
}

function EditorialScene(props) {
  return <SceneSvg {...props} family={editorialFonts.sans} />;
}

function renderEditorialScene(props) {
  return <EditorialScene {...props} />;
}

Object.defineProperties(Scene, {
  editorial: { value: Object.freeze({
    ...editorial, render: renderEditorialScene, Axes: EditorialAxes,
    AreaChart: EditorialAreaChart, BarChart: EditorialBarChart, LineChart: EditorialLineChart,
  }) },
  palette: { value: motionPalette },
  type: { value: motionType },
});
allowed.add(Scene);
allowed.add(EditorialScene);
