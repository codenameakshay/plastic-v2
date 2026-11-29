import { editorialCurves } from "./easing.mjs";

export const editorialPalette = Object.freeze({
  canvas: "#191a1d",
  surface: "#24292e",
  rule: "#515963",
  muted: "#929ba5",
  secondary: "#c4cad2",
  ink: "#f7f4ef",
  accent: "#efb268",
});

export const editorialFonts = Object.freeze({
  sans: "Inter, sans-serif",
  mono: "Plastic Editorial Mono, monospace",
});

export const editorialWeights = Object.freeze({ regular: 400, strong: 600 });

const roles = {
  display: [224, 180, 1.03, -0.034],
  title: [80, 76, 1.15, -0.026],
  headline: [144, 106, 1.15, -0.032],
  body: [44, 46, 1.36, -0.012],
  deck: [39, 46, 1.32, -0.012],
  label: [34, 46, 1.2, 0],
  axis: [34, 44, 1.15, 0],
  value: [42, 48, 1.16, -0.02],
  code: [46, 45, 1.34, 0],
  math: [146, 102, 1.12, 0],
};

export function editorialFrame(width, height) {
  const portrait = height > width;
  const w = portrait ? 1080 : 1920;
  const h = w * height / width;
  const left = portrait ? 60 : 108;
  const safe = portrait ? h * 0.18 : h * 0.09;
  const type = Object.fromEntries(Object.entries(roles).map(([name, [wide, tall, lineHeight, tracking]]) => {
    const size = portrait ? tall : wide;
    return [name, Object.freeze({
      fontFamily: name === "code" ? editorialFonts.mono : editorialFonts.sans,
      fontSize: size,
      fontWeight: ["display", "title", "headline", "value"].includes(name) ? editorialWeights.strong
        : name === "deck" ? 500 : editorialWeights.regular,
      fontVariantNumeric: "tabular-nums",
      letterSpacing: `${tracking}em`,
      lineHeight,
    })];
  }));
  return { w, h, portrait, left, right: w - left, top: safe, bottom: h - safe,
    inner: w - 2 * left, type };
}

export const editorialTiming = Object.freeze({
  enter: 0.42,
  exit: 0.3,
  stagger: 0.09,
  trace: 0.60,
  count: 0.80,
  highlight: 0.45,
  hold: 1,
  easeOut: editorialCurves.editorialOut,
  easeIn: editorialCurves.editorialIn,
});

export const editorialSpace = Object.freeze({ xs: 12, sm: 24, lg: 48, xl: 80 });

export function editorialExit(time, duration) {
  const { exit, easeIn } = editorialTiming;
  const leave = Math.min(exit, duration * 0.25);
  return time >= duration ? 1 : easeIn((time - (duration - leave)) / leave);
}

export function editorialCue(time, duration, delay = 0, shift = 8) {
  const { enter, easeOut } = editorialTiming;
  const entry = Math.min(enter, duration * 0.3);
  const inProgress = easeOut((time - delay) / entry);
  const outProgress = editorialExit(time, duration);
  return {
    opacity: inProgress * (1 - outProgress),
    transform: `translate(0 ${(1 - inProgress + outProgress * 0.75) * shift})`,
  };
}

const integers = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 });
const decimals = new Intl.NumberFormat("en-US", { maximumFractionDigits: 1 });
export const integerFigure = value => integers.format(Object.is(value, -0) ? 0 : value);
export const decimalFigure = value => decimals.format(Math.abs(value) < 0.05 ? 0 : value);

// The template compiler has already validated the restricted expression.
// Keep display notation separate from the expression that evaluates the plot.
export function formulaLabel(expression) {
  const tokens = expression.match(/(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?|[a-z]+|[()+*/^-]/g) ?? [];
  let i = 0;
  const operators = { sin: "\\sin", cos: "\\cos", tan: "\\tan", log: "\\log", exp: "\\exp",
    abs: "\\operatorname{abs}", sqrt: "\\sqrt" };
  const atom = () => {
    const token = tokens[i++];
    if (token === "(") {
      const group = groupUntilEnd();
      i++;
      return `\\left(${group}\\right)`;
    }
    if (token === "sqrt") {
      i++; // opening delimiter
      const radicand = groupUntilEnd();
      i++;
      return `\\sqrt{${radicand}}`;
    }
    if (token === "pi") return "\\pi";
    if (Object.hasOwn(operators, token)) return operators[token];
    const scientific = token?.match(/^(.+?)[eE]([+-]?\d+)$/);
    return scientific ? `${scientific[1]}\\times10^{${Number(scientific[2])}}` : token ?? "";
  };
  const power = () => {
    if (tokens[i] === "+" || tokens[i] === "-") return tokens[i++] + power();
    const start = i;
    let base = atom();
    if (Object.hasOwn(operators, tokens[start]) && tokens[i] === "(") base += atom();
    if (tokens[i] === "^") {
      i++;
      base += `^{${power()}}`;
    }
    return base;
  };
  function groupUntilEnd() {
    let out = power();
    while (i < tokens.length && tokens[i] !== ")") {
      const op = tokens[i++];
      const next = tokens[i];
      const previous = tokens[i - 2];
      const conventional = op === "*" && /^[\d.]/.test(previous ?? "") &&
        (/^[a-z]/.test(next ?? "") || next === "(");
      out += (op === "*" ? conventional ? "\\," : "\\times " : op) + power();
    }
    return out;
  }
  return `f(x) = ${groupUntilEnd()}`;
}

export function rankBeat(series, time, duration) {
  const { exit, easeIn } = editorialTiming;
  const count = series[0].values.length;
  const beat = (duration - Math.min(exit, duration / 4)) / count;
  const step = Math.max(0, Math.min(count - 1, Math.floor(time / beat + Number.EPSILON * count)));
  const elapsed = Math.max(0, time - step * beat);
  const order = at => series.map((_, i) => i).sort((a, b) => series[b].values[at] - series[a].values[at] || a - b);
  const previous = step > 0 ? order(step - 1) : null;
  // One snapshot per beat: rank, bar length, numeric label, and step update together.
  const tail = editorialTiming.highlight / 3;
  const highlight = step > 0 && elapsed + Number.EPSILON * count < editorialTiming.highlight
    ? 1 - easeIn((elapsed - (editorialTiming.highlight - tail)) / tail)
    : 0;
  return { step, count, rows: order(step).map((i, slot) => {
    const change = previous ? previous.indexOf(i) - slot : 0;
    return { i, label: series[i].label, value: series[i].values[step],
      change, highlight: change ? highlight : 0 };
  }) };
}

export function rankCaption(step, count, labels = [], unit = "") {
  return [labels[step] ?? `Step ${step + 1} of ${count}`, unit].filter(Boolean).join(" · ");
}

export function barEntrance(time, index, start = 0) {
  const elapsed = time - start - index * editorialTiming.stagger;
  return {
    reveal: editorialTiming.easeOut(elapsed / editorialTiming.enter),
    valueOpacity: editorialTiming.easeOut((elapsed - editorialTiming.enter) / 0.18),
  };
}

export function niceTicks([lo, hi], count = 5) {
  const raw = (hi - lo) / Math.max(1, count - 1);
  const order = 10 ** Math.floor(Math.log10(raw));
  const step = Math.max(0.1, ([1, 2, 2.5, 5, 10].find(n => n >= raw / order) ?? 10) * order);
  const ticks = [];
  for (let i = Math.ceil(lo / step - 1e-9); i <= Math.floor(hi / step + 1e-9); i++) {
    const value = i * step;
    if (value >= lo && value <= hi) ticks.push(value);
  }
  return ticks;
}
