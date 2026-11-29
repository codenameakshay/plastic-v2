import { editorialFrame, editorialPalette as color, editorialCue, editorialExit, editorialTiming, editorialWeights,
  editorialSpace, formulaLabel, integerFigure, decimalFigure, niceTicks, rankBeat, rankCaption, barEntrance } from "./editorial.mjs";
import { registerFont } from "./code/register-font.mjs";
import { codeDiffPhase, codeFill, codeInk, codeLine, codeWindow, codeWrap, diffRows, sourceRows } from "./code/editorial.mjs";
import { SecantLine, TangentLine } from "./graph/annotations.mjs";

let measurer;
function measure(text, style) {
  measurer ??= document.createElement("canvas").getContext("2d");
  measurer.font = `${style.fontWeight} ${style.fontSize}px ${style.fontFamily}`;
  measurer.letterSpacing = `${parseFloat(style.letterSpacing) * style.fontSize}px`;
  return measurer.measureText(text).width;
}

function wrap(text, style, width) {
  const lines = [];
  let line = "";
  for (const word of String(text).split(/\s+/).filter(Boolean)) {
    if (line && measure(`${line} ${word}`, style) > width) {
      lines.push(line);
      line = "";
    }
    if (measure(word, style) <= width) {
      line = line ? `${line} ${word}` : word;
      continue;
    }
    for (const char of word) {
      if (line && measure(line + char, style) > width) {
        lines.push(line);
        line = "";
      }
      line += char;
    }
  }
  if (line) lines.push(line);
  return lines;
}

function text(frame, role, content, { x = frame.left, y, width = frame.inner, fill = color.ink,
  anchor = "start", strong = false, balance = false } = {}) {
  const style = strong ? { ...frame.type[role], fontWeight: editorialWeights.strong } : frame.type[role];
  const lines = wrap(content, style, width);
  if (balance && lines.length === 2) {
    const words = lines.join(" ").split(" ");
    let best = Infinity;
    for (let i = 1; i < words.length; i++) {
      const a = words.slice(0, i).join(" "), b = words.slice(i).join(" ");
      const w1 = measure(a, style), w2 = measure(b, style);
      if (Math.max(w1, w2) <= width && Math.abs(w1 - w2) < best) {
        best = Math.abs(w1 - w2);
        lines[0] = a;
        lines[1] = b;
      }
    }
  }
  const lineHeight = style.fontSize * style.lineHeight;
  return {
    height: lines.length * lineHeight,
    node: <text x={x} y={y} dominantBaseline="hanging" textAnchor={anchor} fill={fill} style={style}>
      {lines.map((line, i) => <tspan key={i} x={x} y={y + i * lineHeight}>{line}</tspan>)}
    </text>,
  };
}

function codeWindowFor(frame, params, lines) {
  const rows = sourceRows(params.code, params.language);
  const focused = new Set(lines);
  const limit = frame.portrait ? 5 : 7;
  const first = Math.min(...lines), last = Math.max(...lines);
  const entries = rows.map((row, i) => ({ row, number: i + 1, focus: focused.has(i + 1) }));
  if (last - first >= limit || focused.size > limit) {
    return entries.filter(entry => entry.focus).slice(0, limit).map((entry, i, selected) => ({
      ...entry, gap: i > 0 && entry.number > selected[i - 1].number + 1,
    }));
  }
  return codeWindow(entries, first, last, limit);
}

function codeDiffFor(frame, params, edit, opacity) {
  // Saved v2 templates pass the phase and a numeric opacity separately.
  const { after, showChanges } = typeof edit === "boolean"
    ? { after: edit, showChanges: opacity > 0 } : edit;
  const from = sourceRows(params.before, params.language);
  const to = sourceRows(params.after, params.language);
  const slots = diffRows(from, to);
  const limit = frame.portrait ? 6 : 7;
  const first = Math.max(1, slots.findIndex(slot => !slot.fixed) + 1);
  const window = codeWindow(slots, first, first, limit);
  const groups = [];
  for (const slot of window) {
    if (slot.fixed) {
      groups.push(after ? { row: slot.afterRow, number: slot.afterNumber } : slot.fixed);
    } else {
      if (!groups.at(-1)?.pairs) groups.push({ pairs: [], after, showChanges });
      groups.at(-1).pairs.push(slot);
    }
  }
  return groups;
}

function code(frame, entries, { x = frame.left, y, width = frame.inner, maxHeight = Infinity, compact = false } = {}) {
  registerFont();
  const type = frame.type.code;
  const cell = type.fontSize * 0.6, line = type.fontSize * type.lineHeight;
  const padding = line * 0.38;
  const hasCue = entries.some(entry => entry.pairs);
  const digits = Math.max(1, ...entries.flatMap(entry => [entry.number,
    ...(entry.pairs ?? []).flatMap(pair => [pair.before?.number, pair.after?.number])]
    .map(value => String(value ?? "").length)));
  const gutter = cell * (digits + (hasCue ? 3 : 1));
  if (compact) {
    const longest = Math.max(0, ...entries.flatMap(({ row, pairs }) =>
      [row, ...(pairs ?? []).flatMap(pair => [pair.before?.row, pair.after?.row])].map(candidate => candidate?.columns ?? 0)));
    width = Math.min(width, Math.max(width * 0.43, 2 * padding + gutter + (longest + 0.3) * cell));
  }
  const columns = Math.max(6, Math.floor((width - 2 * padding - gutter) / cell));
  const wrapped = row => row ? codeWrap(row, columns, 2) : [];
  const capacity = Math.max(1, Math.floor((maxHeight - 2 * padding) / line));
  let used = 0;
  const measured = entries.flatMap(entry => {
    if (!entry.pairs) return [{ ...entry, wraps: wrapped(entry.row) }];
    const side = key => entry.pairs.flatMap(pair => pair[key] ? [{ ...pair[key],
      wraps: wrapped(pair[key].row), hidden: !entry.showChanges }] : []);
    const before = side("before"), after = side("after");
    const lines = group => group.reduce((sum, item) => sum + item.wraps.length, 0);
    const chosen = entry.after ? after : before;
    const gap = Math.max(lines(before), lines(after)) - lines(chosen);
    return [...chosen, ...(gap ? [{ wraps: [], spacer: gap }] : [])];
  });
  const laidOut = measured.flatMap(entry => {
    if (used >= capacity) return [];
    const { wraps } = entry;
    const reserved = entry.spacer ?? wraps.length;
    const shown = Math.min(capacity - used, reserved);
    used += shown;
    return [{ ...entry, wraps: wraps.slice(0, shown), reserved: shown, clipped: wraps.length > shown }];
  });
  let top = padding;
  const rows = laidOut.map(({ row, number, cue, focus, hidden, wraps, reserved, spacer, gap, clipped }, i) => {
    const start = top;
    top += reserved * line;
    if (spacer || hidden) return null;
    if (!row) return <text key={i} x={padding + gutter} y={start + reserved * line / 2} fill={codeInk.gutter}>···</text>;
    const fill = cue ? (cue === "+" ? codeFill.added : codeFill.removed) : focus ? codeFill.focus : null;
    return <g key={i} transform={`translate(0 ${start})`}>
      {fill && <rect x={padding / 2} width={width - padding} height={reserved * line} rx={8} fill={fill} />}
      <text x={padding} y={line / 2} fill={codeInk.gutter}>{gap ? "…" : number}</text>
      {cue && <text x={padding + (digits + 1) * cell} y={line / 2} fill={codeInk.marker}>{cue}</text>}
      {wraps.map(([from, to], index) => {
        const { leading, runs } = codeLine(row, from, to, clipped && index === wraps.length - 1);
        return <text key={index} xmlSpace="preserve" x={padding + gutter + (leading + (index ? 2 : 0)) * cell}
          y={(index + 0.5) * line}>{runs.map(({ role, text }, i) =>
            <tspan key={i} fill={codeInk[role]}>{text}</tspan>)}</text>;
      })}
    </g>;
  });
  const height = top + padding;
  return { height, node: <g transform={`translate(${x} ${y})`} style={{ ...type, whiteSpace: "pre", fontVariantLigatures: "none" }}
    dominantBaseline="central">
    <rect width={width} height={height} rx={16} fill={codeFill.panel} />
    {rows}
  </g> };
}

function barRows(frame, rows, { y, rowHeight, max, maxLabel = max, showRank = false, stacked = false,
  left = frame.left, right = frame.right, thickness = frame.portrait ? 28 : 34 } = {}) {
  const valueGap = frame.portrait ? 20 : 32;
  const valueWidth = Math.ceil(measure(integerFigure(maxLabel), frame.type.value)) + 4;
  const labelX = left + (showRank ? (frame.portrait ? 60 : 74) : 0);
  const tracksX = stacked ? labelX : left + (frame.portrait ? 335 : showRank ? 470 : 354);
  const span = Math.max(1, right - tracksX - valueGap - valueWidth);
  return rows.map(({ label, value, focus, change, highlight, opacity, rank, reveal = 1, valueOpacity = 1 }, i) => {
    const top = y + i * rowHeight;
    const center = top + (stacked ? 75 : frame.type.value.fontSize * 0.52);
    const length = span * value / max;
    const figure = integerFigure(value);
    const valueX = tracksX + length + valueGap;
    const rowMark = focus ? color.accent : color.muted;
    const badge = change ? `${change > 0 ? "↑" : "↓"}${Math.abs(change)}` : "";
    const badgeSize = frame.type.axis.fontSize;
    const badgeWidth = Math.ceil(measure(badge, { ...frame.type.axis, fontWeight: 600 })) + 26;
    const badgeX = stacked ? right - badgeWidth : tracksX - badgeWidth - 20;
    return <g key={label} opacity={opacity}>
      {showRank && text(frame, "axis", rank ?? i + 1, { x: left, y: top + 3, fill: color.secondary }).node}
      {text(frame, "label", label, { x: labelX, y: top + 2,
        width: stacked ? right - labelX - (showRank ? 95 : 0) : tracksX - labelX - (showRank ? 112 : 20),
        fill: focus ? color.ink : color.secondary, strong: focus }).node}
      {highlight > 0 && <g opacity={highlight}>
        <rect x={badgeX} y={top - 4} width={badgeWidth} height={badgeSize + 14}
          rx={8} fill={color.surface} stroke={color.muted} strokeWidth={2} />
        <text x={badgeX + badgeWidth / 2} y={top + badgeSize / 2 + 3} textAnchor="middle"
          dominantBaseline="central" fill={color.ink} style={{ ...frame.type.axis, fontWeight: 600 }}>{badge}</text>
      </g>}
      <rect x={tracksX} y={center - thickness / 2} width={length * reveal} height={thickness} rx={4} fill={rowMark} />
      <text x={valueX} y={center} dominantBaseline="central" fill={focus ? color.accent : color.ink}
        opacity={valueOpacity} style={frame.type.value}>{figure}</text>
    </g>;
  });
}

function plotAnnotations(frame, plot, { tangent, secant, opacity = 1 }) {
  const { axes } = plot;
  const right = axes.x + axes.width, bottom = axes.y + axes.height;
  const stroke = frame.portrait ? 6 : 5;
  const length = frame.portrait ? 310 : 380;
  const pointRadius = frame.portrait ? 10 : 9;
  const strokes = { strokeWidth: stroke, fill: "none", strokeLinecap: "round" };
  const clampTo = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const annotation = (shape, points, label, dashed) => {
    if (!shape.opacity || !points.every(Boolean)) return null;
    const tone = dashed ? color.secondary : color.accent;
    const px = shape.x + shape.dx * (dashed ? 0.75 : 0.27);
    const py = shape.y + shape.dy * (dashed ? 0.75 : 0.27);
    const tw = measure(label, { ...frame.type.label, fontWeight: editorialWeights.strong });
    const lx = clampTo(px + (dashed ? 24 : -tw - 24), axes.x + 20, right - tw - 20);
    const ly = clampTo(py + (dashed ? 92 : -112), axes.y + 18, bottom - 66);
    const leaderX = clampTo(px, lx, lx + tw);
    const leaderY = dashed ? ly - 7 : ly + frame.type.label.fontSize + 5;
    return <g>
      <line x1={shape.x} y1={shape.y} x2={shape.x + shape.dx} y2={shape.y + shape.dy}
        {...strokes} stroke={color.canvas} strokeWidth={stroke + 6} />
      <line x1={shape.x} y1={shape.y} x2={shape.x + shape.dx} y2={shape.y + shape.dy}
        {...strokes} stroke={tone} strokeDasharray={dashed ? "17 14" : undefined} />
      {points.map(([x, y]) => <circle key={x} cx={x} cy={y} r={pointRadius}
        fill={dashed ? color.canvas : tone} stroke={dashed ? tone : color.canvas} strokeWidth={4} />)}
      <path d={`M${px} ${py}L${leaderX} ${leaderY}`} fill="none" stroke={tone} strokeWidth={3} />
      <rect x={lx - 6} y={ly - 4} width={tw + 12} height={frame.type.label.fontSize + 13} rx={5} fill={color.canvas} />
      {text(frame, "label", label, { x: lx, y: ly, fill: dashed ? color.ink : tone, strong: true }).node}
    </g>;
  };
  return <g opacity={opacity}>
    {secant && annotation(SecantLine(plot, { x: secant[0], dx: secant[1] - secant[0], length }),
      secant.map(plot.at), "Secant", true)}
    {tangent != null && annotation(TangentLine(plot, { x: tangent, length }), [plot.at(tangent)], "Tangent", false)}
  </g>;
}

export const editorial = Object.freeze({
  frame: editorialFrame, palette: color, cue: editorialCue, timing: editorialTiming, space: editorialSpace,
  backdrop: (time, duration) => 1 - editorialExit(time, duration),
  integer: integerFigure, decimal: decimalFigure, text, code, codeWindow: codeWindowFor,
  codeDiff: codeDiffFor, codeDiffPhase, ticks: niceTicks, rankBeat, rankCaption, barEntrance, barRows, plotAnnotations, formulaLabel,
});
