import { Create } from "../animations.mjs";
import { Path, Text } from "../shapes.mjs";
import { parallel } from "../timeline.mjs";
import { withCreate } from "./animate.mjs";
import { inRange, lineData, plane, ticks, tickText } from "./geometry.mjs";
import { groupDigits, motionPalette, motionType } from "./style.mjs";
import { editorialPalette } from "../editorial.mjs";

function placeTicks(values, project, minSpacing) {
  const placed = [];
  for (const value of values) {
    const position = project(value);
    if (!placed.some(tick => Math.abs(tick.position - position) < minSpacing)) placed.push({ value, position });
  }
  return placed;
}

function tickLabelsFor(ticks) {
  for (let precision = 8; precision < 17; precision++) {
    const labels = ticks.map(({ value }) => groupDigits(tickText(value, precision)));
    if (new Set(labels).size === labels.length) return labels;
  }
  return ticks.map(({ value }) => String(value));
}

export const Axes = (options = {}) => makeAxes(options, false);
export const EditorialAxes = (options = {}) => makeAxes(options, true);

function makeAxes(options, editorial) {
  const palette = editorial ? editorialPalette : motionPalette;
  const {
    xTicks = 5, yTicks = 5, xLabel, yLabel, tickLabels = true, grid = false,
    stroke = palette.secondary, gridStroke = palette.rule, strokeWidth = 2, labelSize = motionType.axis,
    edgeLabels = false, formatTick, ...bounds
  } = options;
  const { x, y, width, height, xRange, yRange, c2p } = plane(bounds);
  const [originX, originY] = c2p(inRange(0, xRange), inRange(0, yRange));
  const right = x + width;
  const bottom = y + height;
  const spacing = Math.max(2, strokeWidth + 1);
  const xs = placeTicks(ticks(xTicks, xRange), v => c2p(v, 0)[0], spacing);
  const ys = placeTicks(ticks(yTicks, yRange), v => c2p(0, v)[1], spacing);
  const gridLines = [];
  const gridId = grid ? Symbol("axis grid") : undefined;
  const rules = [lineData([[x, originY], [right, originY]]), lineData([[originX, y], [originX, bottom]])];
  const labels = [];
  const label = (x, y, text, props) => Text({
    x, y, text, fill: stroke, size: labelSize, weight: motionType.regular, tabular: true, ...props,
  });
  const boxes = [];
  function fits({ x, y, text }, emPerChar) {
    // Reserve room without relying on browser font metrics.
    const width = Array.from(text).length * labelSize * emPerChar;
    if (boxes.some(box => Math.abs(x - box.x) < (width + box.width) / 2 + 2 &&
        Math.abs(y - box.y) < labelSize * 1.05 + 2)) return false;
    boxes.push({ x, y, width });
    return true;
  }
  const titles = editorial ? [
    ...(!xLabel ? [] : [label(x, bottom + 2 * labelSize + 20, xLabel, { anchor: "start", weight: motionType.strong })]),
    ...(!yLabel ? [] : [label(x, y - labelSize / 2 - (edgeLabels ? 20 : 14), yLabel, { anchor: "start", weight: motionType.strong })]),
  ] : [
    ...(xLabel == null ? [] : [label(right + labelSize, originY, xLabel, { weight: motionType.strong })]),
    ...(yLabel == null ? [] : [label(originX, y - labelSize, yLabel, { weight: motionType.strong })]),
  ].filter(title => fits(title, 1));
  const labelsFor = values => editorial && formatTick ? values.map(({ value }) => formatTick(value)) : tickLabelsFor(values);
  const xText = tickLabels ? labelsFor(xs) : [];
  const yText = tickLabels ? labelsFor(ys) : [];
  for (const [i, { position: px }] of xs.entries()) {
    if (grid && !editorial && px !== originX) gridLines.push(lineData([[px, y], [px, bottom]]));
    rules.push(lineData([[px, originY - 4], [px, originY + 4]]));
    if (tickLabels) labels.push(label(px, (editorial && edgeLabels ? bottom : originY) + (editorial ? 12 : 6) + labelSize / 2, xText[i]));
  }
  for (const [i, { position: py }] of ys.entries()) {
    if (grid && py !== originY) gridLines.push(lineData([[x, py], [right, py]]));
    rules.push(lineData([[originX - 4, py], [originX + 4, py]]));
    if (tickLabels) {
      const text = yText[i];
      labels.push(label((editorial && edgeLabels ? x : originX) - (editorial ? 12 : 7) - text.length * labelSize / 3, py, text));
    }
  }
  const shapes = Object.freeze([
    ...(gridLines.length ? [Object.freeze({
      ...Path({ d: gridLines.join(" "), stroke: gridStroke, strokeWidth: 1 }), gridId,
    })] : []),
    Path({ d: rules.join(" "), stroke, strokeWidth }), ...labels.filter(tick => fits(tick, 0.68)), ...titles,
  ]);
  const axes = Object.freeze({ x, y, width, height, xRange, yRange, c2p, shapes, gridId });
  return withCreate(axes, () => parallel(...shapes.map(Create)));
}
