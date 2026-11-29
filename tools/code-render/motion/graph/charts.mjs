import { Create, FadeIn, GrowFrom } from "../animations.mjs";
import { clamp } from "../easing.mjs";
import { Dot, Path, Rect, Text } from "../shapes.mjs";
import { parallel, seq, stagger, step } from "../timeline.mjs";
import { animate, lerp, track, withCreate } from "./animate.mjs";
import { finite, inRange, lineData, positive, tickText } from "./geometry.mjs";
import { groupDigits, labelStyle, motionPalette, valueStyle } from "./style.mjs";
import { editorialPalette, editorialTiming, integerFigure } from "../editorial.mjs";

const charts = new WeakMap();
const mix = (a, b, u) => lerp(a, b, clamp(u));
const mixValues = (a, b, u) => Object.freeze(a.map((n, i) => mix(n, b[i], u)));

const numberLabel = value => groupDigits(tickText(Number(value.toFixed(1))));
const editorialLabels = { ...labelStyle, fill: editorialPalette.secondary };
const editorialValues = { ...valueStyle, fill: editorialPalette.ink };

function emphasizedIndex(emphasis, labels, count) {
  if (emphasis == null) return -1;
  const index = typeof emphasis === "string" ? labels?.indexOf(emphasis) : emphasis;
  if (!Number.isInteger(index) || index < 0 || index >= count) throw new RangeError("unknown chart emphasis");
  return index;
}

function part(make, data, select, pose, interpolate = mix) {
  const initial = select(data);
  const geometry = pose(initial);
  const shape = Object.freeze({ ...make(geometry), chartValue: initial });
  const keys = Object.keys(geometry);
  return { shape, to(values) {
    const dest = select(values);
    return animate(shape, state => {
      const valueAt = track(state.chartValue, dest, interpolate);
      return Object.fromEntries([
        ["chartValue", valueAt], ...keys.map(key => [key, (u, p) => pose(valueAt(u, p))[key]]),
      ]);
    });
  } };
}

function chart(parts, labels, read, reveal) {
  const shapes = Object.freeze([...parts.map(part => part.shape), ...labels]);
  const result = Object.freeze({ shapes });
  charts.set(result, { parts, read });
  return withCreate(result, reveal ?? (() => parallel(...shapes.map(Create))));
}

const out = (animation, duration) => step(animation, duration, { ease: "editorialOut" });
const revealLabels = (labels, duration) => parallel(...labels.map(label => out(FadeIn(label), duration)));

function revealPath(tags, trace, area, peak) {
  const cues = tags.length ? [revealLabels(tags, editorialTiming.stagger)] : [];
  cues.push(out(Create(trace), editorialTiming.trace));
  if (area) cues.push(out(FadeIn(area), editorialTiming.stagger));
  else if (peak.length) cues.push({ duration: editorialTiming.stagger, events: [] });
  if (peak.length) cues.push(revealLabels(peak, 0.18));
  return seq(...cues);
}

export function ChartTo(target, values, { ease = "linear" } = {}) {
  const model = charts.get(target);
  if (!model) throw new TypeError("ChartTo requires a chart");
  const data = model.read(values);
  return parallel(...model.parts.map(part => step(part.to(data), 1, { ease })));
}

function valueReader(count, bounds) {
  const [lo, hi] = bounds;
  return values => {
    if (!Array.isArray(values) || values.length !== count) throw new RangeError(`chart needs ${count} values`);
    return Object.freeze(Array.from(values, value => {
      if (finite(value, "chart value") < lo || value > hi) throw new RangeError("chart value is outside the yRange");
      return value;
    }));
  };
}

function cartesian({ axes, values, labels, labelSize = labelStyle.size }, bars = false, editorial = false) {
  if (typeof axes?.c2p !== "function" || !Array.isArray(values) || values.length < (bars ? 1 : 2)) {
    throw new TypeError(`chart requires Axes and at least ${bars ? 1 : 2} values`);
  }
  const count = values.length;
  if (labels !== undefined && (!Array.isArray(labels) || labels.length !== count)) {
    throw new RangeError("chart labels and values must have the same length");
  }
  const read = valueReader(count, axes.yRange);
  const data = read(values);
  const xs = values.map((_, i) => lerp(...axes.xRange, bars ? (i + 0.5) / count : i / (count - 1)));
  const baseline = inRange(0, axes.yRange);
  const tags = labels?.map((text, i) => Text({ ...(editorial ? editorialLabels : labelStyle), size: labelSize,
    x: axes.c2p(xs[i], baseline)[0], y: axes.y + axes.height + labelSize, text,
  })) ?? [];
  return { axes, data, read, xs, baseline, tags };
}

function paths(options, area, editorial) {
  const palette = editorial ? editorialPalette : motionPalette;
  const { axes, data, read, xs, baseline, tags } = cartesian(options, false, editorial);
  const { stroke = !editorial && area ? "none" : palette.accent,
    fill = area ? palette.accent + (editorial ? "24" : "80") : "none", strokeWidth = 3,
    peak = editorial, labelSize = labelStyle.size, labelFill = palette.ink,
    peakRadius = labelSize * 0.23 } = options;
  const pose = (values, closed) => {
    const points = values.map((value, i) => axes.c2p(xs[i], value));
    if (closed) points.push(axes.c2p(xs.at(-1), baseline), axes.c2p(xs[0], baseline));
    return { d: lineData(points) + (closed ? " Z" : "") };
  };
  const openOutline = editorial && area;
  const curve = part(geometry => {
    const path = Path({ stroke: openOutline ? "none" : stroke, fill, strokeWidth, ...geometry });
    return openOutline && axes.gridId ? { ...path, occludesGrid: axes.gridId } : path;
  },
    data, values => values, values => pose(values, area), mixValues);
  const parts = openOutline ? [curve, part(geometry => Path({ stroke, strokeWidth, ...geometry }),
    data, values => values, values => pose(values, false), mixValues)] : [curve];
  if (!editorial) return chart(parts, tags, read);
  const trace = parts.at(-1).shape;
  const areaFill = openOutline ? curve.shape : null;
  if (!peak) return chart(parts, tags, read, () => revealPath(tags, trace, areaFill, []));
  const position = ([i, value]) => {
    const [x, y] = axes.c2p(xs[i], value);
    return { x, y };
  };
  const highest = values => values.reduce((best, v, i) => v > best[1] ? [i, v] : best, [0, values[0]]);
  const point = part(p => Dot({ r: peakRadius, stroke: palette.canvas, strokeWidth, fill: palette.ink, ...p }),
    data, values => values, values => position(highest(values)), mixValues);
  const labelPose = values => {
    const highestPoint = highest(values);
    const { x, y } = position(highestPoint);
    return { x, y: y - labelSize * 0.62 - peakRadius - 12, text: integerFigure(highestPoint[1]) };
  };
  const label = part(p => Text({ ...editorialValues, size: labelSize * 1.12, fill: labelFill, ...p }),
    data, values => values, labelPose, mixValues);
  const backing = part(p => Rect({ fill: palette.canvas, stroke: "none", rx: 5, ...p }),
    data, values => values, values => {
      const { x, y, text } = labelPose(values);
      return { x, y, width: labelSize * 0.75 * text.length + 12, height: labelSize * 1.25 };
    }, mixValues);
  return chart([...parts, point, backing, label], tags, read,
    () => revealPath(tags, trace, areaFill, [point.shape, backing.shape, label.shape]));
}

export const LineChart = (options = {}) => paths(options, false, false);
export const AreaChart = (options = {}) => paths(options, true, false);
export const EditorialLineChart = (options = {}) => paths(options, false, true);
export const EditorialAreaChart = (options = {}) => paths(options, true, true);
export const BarChart = (options = {}) => bars(options, false);
export const EditorialBarChart = (options = {}) => bars(options, true);

function bars(options, editorial) {
  const palette = editorial ? editorialPalette : motionPalette;
  const { axes, data, read, xs, baseline, tags } = cartesian(options, true, editorial);
  const { fill = palette.accent, mutedFill = palette.muted, barRatio = 0.66,
    emphasis, valueLabels = false, labelSize = labelStyle.size } = options;
  const highlighted = emphasizedIndex(emphasis, options.labels, data.length);
  if (positive(barRatio, "barRatio") > 1) throw new RangeError("barRatio must not exceed 1");
  const width = axes.width / data.length * barRatio;
  const baseY = axes.c2p(xs[0], baseline)[1];
  const parts = xs.flatMap((x, i) => {
    const color = highlighted < 0 ? options.fill ?? mutedFill : i === highlighted ? fill : mutedFill;
    const select = values => values[i];
    const bar = part(geometry => Rect({ fill: color, stroke: "none", ...geometry }),
      data, select, value => {
        const [px, py] = axes.c2p(x, value);
        return { x: px, y: (baseY + py) / 2, width, height: Math.abs(baseY - py) };
      });
    if (!valueLabels) return [bar];
    const label = part(geometry => Object.freeze({
      ...Text({ ...(editorial ? editorialValues : valueStyle), size: labelSize * valueStyle.size / labelStyle.size, ...geometry }),
      labelledGrid: axes.gridId,
    }), data, select, value => {
      const [px, py] = axes.c2p(x, value);
      return { x: px, y: py + (value < baseline ? labelSize : -labelSize), text: (editorial ? integerFigure : numberLabel)(value) };
    });
    return [bar, label];
  });
  if (!editorial) return chart(parts, tags, read);
  return chart(parts, tags, read, () => {
    const rows = xs.map((_, i) => {
      const bar = parts[i * (valueLabels ? 2 : 1)].shape;
      const motion = out(GrowFrom(bar, [bar.x, baseY]), editorialTiming.enter);
      return valueLabels ? seq(motion, out(FadeIn(parts[i * 2 + 1].shape), 0.18)) : motion;
    });
    const plot = stagger(editorialTiming.stagger, ...rows);
    return tags.length ? seq(revealLabels(tags, editorialTiming.stagger), plot) : plot;
  });
}

export function BarRace({
  data, max, x = 110, y = 20, width = 280, height = 150, labelSize = labelStyle.size,
  fill, mutedFill = motionPalette.muted, emphasis,
} = {}) {
  finite(x, "x");
  finite(y, "y");
  positive(width, "width");
  positive(height, "height");
  positive(max, "max");
  if (!Array.isArray(data) || !data.length) throw new TypeError("BarRace requires a nonempty dataset");
  const names = Array.from(data, row => row?.label);
  if (names.some(name => typeof name !== "string" || name.length === 0) || new Set(names).size !== names.length) {
    throw new TypeError("bar race labels must be unique, nonempty strings");
  }
  const highlighted = emphasizedIndex(emphasis, names, names.length);
  const read = rows => {
    if (!Array.isArray(rows) || rows.length !== names.length) throw new RangeError("bar race labels must stay the same");
    const values = new Map(Array.from(rows, row => [row.label, row.value]));
    const sorted = names.map((label, i) => {
      if (!values.has(label)) throw new RangeError("bar race labels must stay the same");
      const value = finite(values.get(label), "bar race value");
      if (value < 0 || value > max) throw new RangeError("bar race value must be between 0 and max");
      return { i, value };
    }).sort((a, b) => b.value - a.value || a.i - b.i);
    const ranked = [];
    sorted.forEach(({ i, value }, rank) => { ranked[i] = Object.freeze([value, rank]); });
    return ranked;
  };
  const ranked = read(data);
  const rowHeight = height / names.length;
  const parts = names.flatMap((text, i) => {
    const select = dataset => dataset[i];
    const centerY = rank => y + (rank + 0.5) * rowHeight;
    const length = value => value / max * width;
    const color = highlighted < 0 ? fill ?? mutedFill : i === highlighted ? fill ?? motionPalette.accent : mutedFill;
    return [
      part(geometry => Rect({ stroke: "none", fill: color, ...geometry }), ranked, select,
        ([value, rank]) => ({ x: x + length(value) / 2, y: centerY(rank), width: length(value), height: rowHeight * 0.52 }), mixValues),
      part(geometry => Text({ ...labelStyle, size: labelSize, anchor: "end", text, ...geometry }), ranked, select,
        ([, rank]) => ({ x: x - labelSize, y: centerY(rank) }), mixValues),
      part(geometry => Text({ ...valueStyle, size: labelSize * valueStyle.size / labelStyle.size,
        anchor: "start", ...geometry }), ranked, select, ([value, rank]) =>
        ({ text: numberLabel(value), x: x + length(value) + labelSize * 0.7, y: centerY(rank) }), mixValues),
    ];
  });
  return chart(parts, [], read);
}
