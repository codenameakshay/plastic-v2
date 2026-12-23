import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile, readdir } from "node:fs/promises";
import { test } from "node:test";
import { Create } from "./animate.mjs";
import { Axes, EditorialAxes } from "./axes.mjs";
import { Plot } from "./plot.mjs";
import { AreaChart, BarChart, BarRace, ChartTo, EditorialAreaChart, EditorialBarChart, EditorialLineChart, LineChart } from "./charts.mjs";
import { Counter, CountTo } from "./counter.mjs";
import { motionPalette, motionType } from "./style.mjs";
import { CurveDot, MoveAlongPath, SecantLine, SecantToTangent, TangentLine } from "./annotations.mjs";
import { Dot } from "../shapes.mjs";
import { parallel, timeline } from "../timeline.mjs";

test("templates use shared motion tokens instead of hard-coded colors", async () => {
  const dir = new URL("../templates/v2/", import.meta.url);
  // The kinetic templates take their colors as parameters instead.
  const fixtures = ["bar-race", "code-diff", "code-walkthrough", "equation-derivation", "explainer-title", "function-plot"].map(name => name + ".tsx");
  for (const file of fixtures) {
    const source = await readFile(new URL(file, dir), "utf8");
    assert.match(source, /const \{ editorial: e \} = Scene/);
    assert.doesNotMatch(source, /["']#[\da-f]{3,8}["']/i);
    assert.doesNotMatch(source, /font(?:Family|Size)(?:\s*[:=])\s*\{?(?:["']|\d)/);
  }
  assert.doesNotMatch(await readFile(new URL("../catalog-v2.json", dir), "utf8"), /#(?:78dce8|7aa7ff)/i);
  const counter = Counter({ value: -1250.75, decimals: 2 });
  assert.equal(counter.text, "-1,250.75");
  assert.equal(counter.weight, motionType.strong);
  assert.equal(counter.fill, motionPalette.ink);
  assert.equal(counter.tabular, true);
});

test("the renderer entry point invalidates cached frames when graph sources change", async () => {
  const dir = new URL("./", import.meta.url);
  const files = (await readdir(dir)).filter(name => name.endsWith(".mjs") && !name.endsWith(".test.mjs")).sort();
  const hash = createHash("sha256");
  for (const name of files) hash.update(name + "\0").update(await readFile(new URL(name, dir))).update("\0");
  const entry = await readFile(new URL("../index.jsx", dir), "utf8");
  const digest = hash.digest("hex");
  assert.equal(entry.match(/^\/\/ Graph source digest: ([a-f0-9]{64})$/m)?.[1], digest,
    `Set the graph source digest in motion/index.jsx to ${digest} so cached frames are invalidated.`);
});

test("axes map graph coordinates to SVG and reveal their ticks and labels", () => {
  const axes = Axes({ x: 40, y: 10, width: 240, height: 120, xRange: [-2, 4], yRange: [-1, 3],
    xTicks: [-2, 0, 3], yTicks: [0, 2], xLabel: "time", yLabel: "speed", grid: true });
  assert.deepEqual(axes.c2p(-2, 3), [40, 10]);
  assert.deepEqual(axes.c2p(4, -1), [280, 130]);
  assert.deepEqual(axes.c2p(0, 0), [120, 100]);
  const scene = timeline(t => { t.wait(1); t.play(Create(axes), 2); });
  assert(scene.at(0).objects.every(s => !s.visible));
  const mid = scene.at(2).objects;
  assert(mid.every(s => s.visible && s.draw === 0.5));
  assert.deepEqual(mid.filter(s => s.kind === "text").map(s => s.text), ["-2", "0", "3", "0", "2", "time", "speed"]);
  assert.match(mid[0].d, /M40 10 L40 130/);
  assert.match(mid[1].d, /M40 100 L280 100 M120 10 L120 130/);
  const bare = Axes({ tickLabels: false });
  assert.deepEqual(timeline(t => t.add(...bare.shapes)).at(0).objects.map(s => s.kind), ["path"]);
});

test("editorial axis titles have a lane above the grid", () => {
  const y = 120;
  for (const labelSize of [32, 38]) {
    const axes = EditorialAxes({ y, labelSize, grid: true, edgeLabels: true, yLabel: "Passengers aboard" });
    const title = axes.shapes.find(shape => shape.text === "Passengers aboard");
    assert.equal(y - (title.y + title.size / 2), 20);
  }
});

test("editorial charts reveal data geometry before its exact values", () => {
  const axes = EditorialAxes({ xRange: [0, 2], yRange: [0, 10] });
  for (const make of [EditorialLineChart, EditorialAreaChart]) {
    const chart = make({ axes, values: [3, 8, 5], labels: ["Mon", "Tue", "Wed"] });
    const scene = timeline(t => t.play(Create(chart)));
    const trace = time => scene.at(time).objects.find(s => s.kind === "path" && s.stroke !== "none");
    const peak = time => scene.at(time).objects.find(s => s.text === "8");
    assert(trace(0.40).draw > 0 && trace(0.40).draw < 1);
    assert.equal(trace(0.70).draw, 1);
    assert.equal(peak(0.77).visible, false);
    assert(peak(0.82).visible && peak(0.82).fade > 0);
    assert.equal(peak(1).fade, 1);
  }
  const bars = EditorialBarChart({ axes, values: [3, 8], valueLabels: true });
  const scene = timeline(t => t.play(Create(bars)));
  const visibleValues = time => scene.at(time).objects.filter(s => s.kind === "text" && s.visible).map(s => s.text);
  assert.deepEqual(visibleValues(0.40), []);
  assert.deepEqual(visibleValues(0.48), ["3"]);
  assert.deepEqual(visibleValues(0.56), ["3", "8"]);
});

test("compact linear axes keep ticks and labels legible", () => {
  const axes = Axes({ x: 50, y: 20, width: 48, height: 36, xRange: [-0.3, 0.1], yRange: [-1.25, 0.25],
    xTicks: 33, yTicks: 25, xLabel: "x", yLabel: "y" });
  const [x, y] = axes.c2p(-0.1, -0.5);
  near(x, 74);
  near(y, 38);
  const [rules, ...labels] = axes.shapes;
  assert(labels.length >= 4, "keep both axis titles and some tick labels");
  const boxes = labels.map(({ x, y, text, size }) => ({ x, y, width: text.length * size * 0.6, height: size }));
  for (const [i, a] of boxes.entries()) for (const b of boxes.slice(i + 1)) {
    assert(Math.abs(a.x - b.x) >= (a.width + b.width) / 2 ||
      Math.abs(a.y - b.y) >= (a.height + b.height) / 2, "label boxes must not overlap");
  }
  const marks = runs(rules).slice(2);
  for (const axis of [0, 1]) {
    const positions = marks.filter(([a, b]) => a[axis] === b[axis]).map(([a]) => a[axis]).sort((a, b) => a - b);
    assert(positions.every((v, i) => i === 0 || v - positions[i - 1] >= rules.strokeWidth));
  }
});

test("tick numbers round away interpolation noise without merging distinct values", () => {
  const fractional = Axes({ xRange: [-0.3, 0.1], xTicks: 5, yTicks: 0 });
  assert.deepEqual(fractional.shapes.filter(s => s.kind === "text").map(s => s.text), ["-0.3", "-0.2", "-0.1", "0", "0.1"]);
  const offset = Axes({ xRange: [1e8, 1e8 + 0.2], xTicks: 3, yTicks: 0 });
  assert.deepEqual(offset.shapes.filter(s => s.kind === "text").map(s => s.text), ["100,000,000", "100,000,000.1", "100,000,000.2"]);
});

function runs(plot) {
  return plot.d.split("M").slice(1).map(run => run.trim().split("L").map(point => point.trim().split(" ").map(Number)));
}

test("Plot refines curvature and draws in order across separate runs", () => {
  const standalone = Plot(x => x / 8, { domain: [-8, 8], samples: 2 });
  assert.deepEqual(standalone.at(0), [160, 90]);
  assert.deepEqual(runs(standalone), [[[0, 180], [320, 0]]]);
  const axes = Axes({ width: 200, height: 200 });
  const curve = Plot(x => x ** 3, { axes, samples: 2 });
  const [points] = runs(curve);
  assert.equal(runs(curve).length, 1);
  assert(points.length > 5, "an inflection must not look like a straight line");
  for (const [a, b] of points.slice(1).map((point, i) => [points[i], point])) {
    const middle = ((a[0] + b[0]) / 2 - 100) / 100;
    assert(Math.abs((a[1] + b[1]) / 2 - axes.c2p(middle, middle ** 3)[1]) <= 0.5);
  }

  const split = Plot(x => Math.abs(x) < 0.2 ? NaN : 0, { axes });
  assert.equal(runs(split).length, 2);
  const scene = timeline(t => t.play(Create(split), 2));
  const mid = scene.at(0.5).objects[0];
  assert.equal(runs(mid).length, 1);
  assert(mid.d.endsWith(" 100"));
  assert(runs(mid)[0].at(-1)[0] < 45);
  assert.equal(scene.at(2).objects[0].d, split.d);
  assert.deepEqual(scene.at(0.5).objects[0], mid);
  assert.equal(split.at(0), null);
  assert.deepEqual(split.at(-0.5), [50, 100]);
});

test("Plot clips to the axes and does not join poles or finite jumps", () => {
  const axes = Axes({ width: 200, height: 100 });
  for (const [fn, jump] of [[x => 0.1 / (x - 0.013), 0.013], [x => x < -0.123 ? -0.75 : 0.75, -0.123]]) {
    const plot = Plot(fn, { axes, samples: 8 });
    const segments = runs(plot);
    assert.equal(segments.length, 2);
    const [border] = axes.c2p(jump, 0);
    assert(segments[0].at(-1)[0] < border);
    assert(segments[1][0][0] > border);
    assert(segments.flat().every(([x, y]) => x >= 0 && x <= 200 && y >= 0 && y <= 100));
    assert.equal(Plot(fn, { axes, samples: 8 }).d, plot.d);
  }
  const steep = runs(Plot(x => x * 10, { axes, samples: 2 }));
  assert.deepEqual(steep.map(run => run.map(([x, y]) => [Math.round(x), y])), [[[90, 100], [110, 0]]]);
  assert.equal(Plot(() => Infinity, { axes }).d, "");
});

test("Plot follows oscillations that align with its initial samples", () => {
  const axes = Axes({ width: 512, height: 180, xRange: [0, 1] });
  const fn = x => 0.9 * Math.sin(16 * Math.PI * x);
  const plot = Plot(fn, { axes, samples: 3 });
  const [points] = runs(plot);
  assert.equal(runs(plot).length, 1);
  for (let i = 0; i < 16; i++) {
    const x = (i * 2 + 1) / 32;
    const [px, py] = axes.c2p(x, fn(x));
    const next = points.findIndex(([x]) => x >= px);
    assert(next > 0);
    const [a, b] = [points[next - 1], points[next]];
    const projected = a[1] + (b[1] - a[1]) * (px - a[0]) / (b[0] - a[0]);
    assert(Math.abs(projected - py) <= 0.5, `missing oscillation at x=${x}`);
  }
  assert.equal(Plot(fn, { axes, samples: 3 }).d, plot.d);
});

test("Plot clips very steep linear crossings rather than treating them as gaps", () => {
  const axes = Axes({ width: 200, height: 100 });
  const linear = runs(Plot(x => 1e9 * x, { axes, samples: 2 }));
  assert.deepEqual(linear.map(run => run.map(([x, y]) => [Math.round(x), y])), [[[100, 100], [100, 0]]]);
});

test("Plot resolves steep continuous bends without connecting discontinuities", () => {
  const axes = Axes({ width: 200, height: 100 });
  const crossing = runs(Plot(x => Math.tanh(1e5 * (x - 0.013)), { axes, samples: 8 }));
  assert.equal(crossing.length, 1);
  assert.deepEqual(crossing[0][0], [0, 100]);
  assert.deepEqual(crossing[0].at(-1), [200, 0]);
  for (const missing of [NaN, Infinity, -Infinity]) {
    const plot = Plot(x => Math.abs(x - 0.013) < 0.01 ? missing : 0, { axes });
    const [before, after] = runs(plot);
    assert(before.at(-1)[0] < 101.3 && after[0][0] > 101.3);
    assert.equal(plot.at(0.013), null);
  }
  for (const domain of [[1, -1], [1, 1]]) {
    assert.throws(() => Plot(x => x, { domain }), { name: "RangeError", message: /domain span/ });
  }
});

test("line, bar and area charts interpolate data in place and hold between cues", () => {
  const axes = Axes({ width: 120, height: 100, yRange: [-5, 5] });
  const options = { axes, values: [0, -4, 0], labels: ["A", "B", "C"] };
  const line = LineChart(options);
  const area = AreaChart(options);
  const bars = BarChart(options);
  const scene = timeline(t => {
    t.add(...line.shapes, ...area.shapes, ...bars.shapes);
    for (const chart of [line, area, bars]) t.play(ChartTo(chart, [4, 4, 2]), 2);
    t.play(ChartTo(line, [0, 0, 0], { ease: "inQuad" }), 2);
  });
  const objects = t => scene.at(t).objects;
  assert.equal(objects(1)[0].d, "M0 30 L60 50 L120 40");
  assert.equal(objects(3)[4].d, "M0 30 L60 50 L120 40 L120 50 L0 50 Z");
  const rects = t => objects(t).filter(s => s.kind === "rect").map(s => [s.y, s.height]);
  const mixed = objects(5);
  assert.deepEqual(rects(4), [[50, 0], [70, 40], [50, 0]]);
  assert.deepEqual(rects(5), [[40, 20], [50, 0], [45, 10]]);
  assert.deepEqual(rects(6), [[30, 40], [30, 40], [40, 20]]);
  assert.equal(objects(7)[0].d, "M0 20 L60 20 L120 35");
  assert.equal(objects(10)[0].d, "M0 50 L60 50 L120 50");
  assert.deepEqual(objects(7).filter(s => s.kind === "text").slice(0, 3).map(s => s.text), ["A", "B", "C"]);
  assert.throws(() => ChartTo(line, [0, 1]), RangeError);
  assert.throws(() => ChartTo(line, [0, 1, 6]), RangeError);
  for (const chart of [line, area, bars]) {
    assert.throws(() => ChartTo(chart, [0, 1, 2, 3]), RangeError);
    assert.throws(() => ChartTo(chart, [0]), RangeError);
  }
  assert.deepEqual(objects(5), mixed);
});

test("bar race keeps identity and moves bars and labels through fractional ranks", () => {
  const race = BarRace({ x: 60, y: 30, width: 100, height: 80, max: 10,
    data: [{ label: "One", value: 8 }, { label: "Two", value: 2 }] });
  const scene = timeline(t => {
    t.add(...race.shapes);
    t.play(ChartTo(race, [{ label: "Two", value: 10 }, { label: "One", value: 4 }]), 2);
    t.play(ChartTo(race, [{ label: "Two", value: 6 }, { label: "One", value: 6 }]), 2);
  });
  const at = time => scene.at(time).objects.map(s => s.kind === "rect" ? [s.y, s.width] : [s.y, s.text]);
  assert.deepEqual(at(0), [[50, 80], [50, "One"], [50, "8"], [90, 20], [90, "Two"], [90, "2"]]);
  assert.deepEqual(at(0.5), [[60, 70], [60, "One"], [60, "7"], [80, 40], [80, "Two"], [80, "4"]]);
  assert.deepEqual(at(2), [[90, 40], [90, "One"], [90, "4"], [50, 100], [50, "Two"], [50, "10"]]);
  assert.deepEqual(at(4), [[50, 60], [50, "One"], [50, "6"], [90, 60], [90, "Two"], [90, "6"]]);
  assert.deepEqual(at(0.5), [[60, 70], [60, "One"], [60, "7"], [80, 40], [80, "Two"], [80, "4"]]);
  assert.throws(() => ChartTo(race, [{ label: "Two", value: 5 }, { label: "Three", value: 10 }]), RangeError);
  assert.throws(() => ChartTo(race, [{ label: "One", value: 0 }]), RangeError);
});

test("counter keeps decimals and affixes across eased and consecutive cues", () => {
  const counter = Counter({ value: -0.5, decimals: 2, prefix: "$", suffix: " USD" });
  const scene = timeline(t => {
    t.play(CountTo(counter, 1.5), 1, { ease: "inQuad" });
    t.play(CountTo(counter, 6.5), 2);
  });
  const text = t => scene.at(t).objects[0].text;
  assert.deepEqual([text(0), text(0.5), text(0.75), text(1), text(2), text(3), text(4)],
    ["$-0.50 USD", "$0.00 USD", "$0.63 USD", "$1.50 USD", "$4.00 USD", "$6.50 USD", "$6.50 USD"]);
  assert.equal(Counter({ value: -0.001, decimals: 2 }).text, "0.00");
  assert.equal(text(0.75), "$0.63 USD");
  assert.throws(() => CountTo(counter, Infinity), RangeError);
});

const slope = ({ dx, dy }) => dy / dx;
const near = (a, b) => assert(Math.abs(a - b) < 1e-6, `${a} != ${b}`);

test("moving dots and tangent lines share the plotted point and use SVG scale", () => {
  const axes = Axes({ width: 200, height: 200, xRange: [0, 2], yRange: [0, 8] });
  const plot = Plot(x => x ** 2, { axes });
  const dot = CurveDot(plot, { x: 0.5 });
  const tangent = TangentLine(plot, { x: 0.5, length: 60 });
  const scene = timeline(t => {
    t.play(parallel(MoveAlongPath(dot, plot, { to: 1.5 }), MoveAlongPath(tangent, plot, { to: 1.5 })), 2);
    t.play(parallel(MoveAlongPath(dot, plot, { to: 2 }), MoveAlongPath(tangent, plot, { to: 2 })), 1);
  });
  for (const [time, x] of [[2.5, 1.75], [1, 1], [0, 0.5], [2, 1.5]]) {
    const [p, line] = scene.at(time).objects;
    assert.deepEqual([p.x, p.y], axes.c2p(x, x ** 2));
    near(line.x + line.dx / 2, p.x);
    near(line.y + line.dy / 2, p.y);
    near(slope(line), -x / 2);
    near(Math.hypot(line.dx, line.dy), 60);
  }
  const [, end] = scene.at(3).objects;
  assert(Math.abs(slope(end) + 1) < 1e-5, "use a one-sided tangent at the domain edge");
});

test("secants approach the tangent and dots disappear only in gaps", () => {
  const axes = Axes({ width: 200, height: 200, xRange: [0, 2], yRange: [0, 8] });
  const plot = Plot(x => x ** 2, { axes });
  const secant = SecantLine(plot, { x: 0.5, dx: 1, length: 60 });
  const scene = timeline(t => t.play(SecantToTangent(secant), 2));
  const at = time => scene.at(time).objects[0];
  near(slope(at(0)), -0.5);
  near(slope(at(1)), -0.375);
  near(slope(at(2)), -0.25);
  near(at(2).x + at(2).dx / 2, 50);

  const hole = Plot(x => x > 0.8 && x < 1.2 ? NaN : 2, { axes });
  const move = timeline(t => t.play(MoveAlongPath(Dot({ opacity: 0.7 }), hole), 2));
  const point = time => move.at(time).objects.map(s => [s.x, s.y, s.opacity]);
  assert.deepEqual(point(1), [[0, 0, 0]]);
  assert.deepEqual(point(1.5), [[150, 150, 0.7]]);
  assert.deepEqual(point(0.5), [[50, 150, 0.7]]);
});

test("tangents use in-domain samples even at the edge of the visible y range", () => {
  const axes = Axes({ width: 200, height: 120, xRange: [0, 2], yRange: [0, 1] });
  const plot = Plot(x => 1 + x ** 2, { axes, domain: [0, 0.125] });
  const dot = CurveDot(plot);
  assert.deepEqual([dot.x, dot.y, dot.opacity], [0, 0, 1]);
  const tangent = TangentLine(plot, { length: 20 });
  assert.equal(tangent.opacity, 1);
  near(Math.hypot(tangent.dx, tangent.dy), 20);
  assert(Math.abs(slope(tangent)) < 1e-5);
});

test("secants converge to a one-sided tangent at either end of a narrow domain", () => {
  const axes = Axes({ width: 200, height: 120, xRange: [0, 2], yRange: [0, 1] });
  const line = Plot(x => x, { axes, domain: [0.25, 0.5] });
  for (const [x, dx] of [[0.25, 0.25], [0.5, -0.25]]) {
    const secant = SecantLine(line, { x, dx, epsilon: 1 });
    const scene = timeline(t => t.play(SecantToTangent(secant), 1));
    const [end] = scene.at(1).objects;
    assert.equal(end.opacity, 1);
    near(slope(end), -1.2);
    near(end.x + end.dx / 2, axes.c2p(x, x)[0]);
    assert.equal(scene.at(0).objects[0].opacity, 1);
    assert.deepEqual(scene.at(1).objects[0], end);
  }
});

test("kinetic templates hold geometry and stay finite at their parameter limits", async () => {
  const { transform } = await import("../../node_modules/esbuild/lib/main.js");
  const { FRAG } = await import("../../vdom-decompose.mjs");
  const catalog = JSON.parse(await readFile(new URL("../templates/catalog-v2.json", import.meta.url), "utf8"));
  const motionDoc = await readFile(new URL("../../../../skills/plastic/commands/motion.md", import.meta.url), "utf8");
  const kineticIds = [
    "bounce-ball-v2", "type-slam-v2", "shape-morph-v2", "split-cube-v2", "halftone-pulse-v2",
    "ribbons-v2", "toggle-dashboard-v2", "rhythm-shapes-v2", "title-lockup-v2",
  ];

  // Check motion.md range for halftone-pulse-v2 matches catalog-v2.json.
  const halftoneSchema = catalog.find(t => t.id === "halftone-pulse-v2").schema.properties.columns;
  assert.match(motionDoc, new RegExp(`\`columns\` \\(${halftoneSchema.minimum}[–-]${halftoneSchema.maximum}\\)`));

  const runtimeJsx = (t, p, k) => ({ t, p: p ?? {}, k });
  const MotionBlur = ({ time, samples = 2, shutter = 0, fps = 60, render }) => {
    const n = shutter > 0 ? Math.min(samples, 4) : 1;
    const step = shutter > 0 ? (shutter / 360) / fps / Math.max(1, n - 1) : 0;
    return runtimeJsx(FRAG, { children: Array.from({ length: n }, (_, i) => render(time - i * step)) });
  };
  const compileTemplate = async (id, params, duration) => {
    const raw = await readFile(new URL(`../templates/v2/${id.replace(/-v2$/, "")}.tsx`, import.meta.url), "utf8");
    const injected = raw
      .replace(/import\s+\{[^}]*\}\s+from\s+"plastic\/motion";\n?/, "")
      .replace("__MOTION_DATA__", JSON.stringify({ template: id, duration, params }));
    const { code } = await transform(injected, { loader: "tsx", jsx: "automatic", format: "cjs" });
    const mod = { exports: {} };
    new Function("require", "exports", "module", "MotionBlur", code)(
      (spec) => (spec === "react/jsx-runtime" ? { jsx: runtimeJsx, jsxs: runtimeJsx, Fragment: FRAG } : {}),
      mod.exports, mod, MotionBlur,
    );
    return mod.exports.default;
  };
  const walk = (node, visit) => {
    if (!node || typeof node !== "object") return;
    if (Array.isArray(node)) { for (const c of node) walk(c, visit); return; }
    if (typeof node.t === "function") { walk(node.t(node.p ?? {}), visit); return; }
    visit(node);
    if (node.p?.children !== undefined) walk(node.p.children, visit);
  };
  const assertFiniteTree = (tree, label) => {
    walk(tree, (n) => {
      for (const [k, v] of Object.entries(n.p ?? {})) {
        if (k === "children") continue;
        if (typeof v === "number") assert.ok(Number.isFinite(v), `${label}: ${n.t}.${k}=${v}`);
        if (typeof v === "string") assert.doesNotMatch(v, /\b(?:NaN|Infinity)\b/, `${label}: ${n.t}.${k}=${v}`);
        if (k === "style" && v && typeof v === "object") {
          for (const [sk, sv] of Object.entries(v)) {
            if (typeof sv === "number") assert.ok(Number.isFinite(sv), `${label}: style.${sk}=${sv}`);
            if (typeof sv === "string") assert.doesNotMatch(sv, /\b(?:NaN|Infinity)\b/, `${label}: style.${sk}=${sv}`);
          }
        }
      }
    });
  };
  const defaultsOf = (entry) => Object.fromEntries(
    Object.entries(entry.schema.properties).map(([k, s]) => [k, s.default]),
  );
  const limitsOf = (entry, pickMax) => Object.fromEntries(
    Object.entries(entry.schema.properties).map(([k, s]) => {
      if (s.type === "integer") return [k, pickMax ? s.maximum : s.minimum];
      if (s.type === "boolean") return [k, pickMax];
      if (s.type === "string" && !s.pattern) {
        if (pickMax) return [k, (k === "punctuation" ? "?!" : "W".repeat(s.maxLength ?? 4))];
        return [k, s.minLength ? "A".repeat(s.minLength) : ""];
      }
      return [k, s.default];
    }),
  );

  for (const id of kineticIds) {
    const entry = catalog.find(t => t.id === id);
    for (const [tag, params] of [["min", limitsOf(entry, false)], ["max", limitsOf(entry, true)]]) {
      const fn = await compileTemplate(id, params, entry.defaultDuration);
      for (const [w, h] of [[1920, 1080], [1080, 1920], [1080, 1080]]) {
        for (const t of [0, entry.defaultDuration * 0.5, entry.defaultDuration * 0.96, entry.defaultDuration]) {
          assertFiniteTree(fn({ time: t, width: w, height: h, fps: 60 }), `${id}[${tag}]@${w}x${h}@${t}`);
        }
      }
    }
  }

  // bounce-ball-v2: bounces=6 advances strictly right instead of bouncing in place at endX.
  const bounceEntry = catalog.find(t => t.id === "bounce-ball-v2");
  const bounce6 = await compileTemplate("bounce-ball-v2", { ...defaultsOf(bounceEntry), bounces: 6 }, 2.5);
  const xs = [];
  walk(bounce6({ time: 2.1, width: 1920, height: 1080, fps: 60 }), (n) => {
    if (n.t === "circle" && String(n.k ?? "").startsWith("td-")) xs.push(n.p.cx);
  });
  assert.ok(xs.length > 5 && xs.at(-1) > xs[xs.length - 5], "late bounces must keep advancing horizontally");

  // type-slam-v2: transparent + zoomDotExit keeps rendering at u=0.996; non-dot punctuation aligns on textTopShift.
  const slamEntry = catalog.find(t => t.id === "type-slam-v2");
  const slamTrans = await compileTemplate("type-slam-v2", { ...defaultsOf(slamEntry), transparent: true, zoomDotExit: true }, 2.5);
  const transTree = slamTrans({ time: 2.49, width: 1920, height: 1080, fps: 60 });
  let sawSpan = false;
  walk(transTree, (n) => { if (n.t === "span") sawSpan = true; });
  assert.ok(sawSpan, "transparent zoomDotExit must not drop the graphic on the final frames");

  const slamBang = await compileTemplate("type-slam-v2", {
    ...defaultsOf(slamEntry), line1: "HELLO", accentWord: "WWWWWWWWWW", punctuation: "?!",
  }, 2.5);
  const bangTree = slamBang({ time: 2.0, width: 1920, height: 1080, fps: 60 });
  let punctNode = null;
  let line1Style = null;
  let accStyle = null;
  walk(bangTree, (n) => {
    if (n.p?.children === "?!") punctNode = n;
    if (n.p?.children === "HELLO") line1Style = n.p.style;
    if (n.p?.children === "WWWWWWWWWW") accStyle = n.p.style;
  });
  assert.ok(punctNode && punctNode.p.style.top < 0, "multi-char punctuation must sit on the text baseline, not inside the small dot box");
  assert.ok(line1Style && accStyle);
  const scaleMatch = /scale\(([\d.]+),/.exec(line1Style.transform);
  assert.ok(scaleMatch && Number(scaleMatch[1]) * line1Style.fontSize * 3.7 <= accStyle.left, "line1 must not overlap a 10-char accentWord");

  // toggle-dashboard-v2: 4-char unit stays inside card c2; clipPath IDs stay unique across MotionBlur samples.
  const dashEntry = catalog.find(t => t.id === "toggle-dashboard-v2");
  const dash = await compileTemplate("toggle-dashboard-v2", {
    ...defaultsOf(dashEntry), targetValue: 999, unit: "Mbps", toggleLabel: "A".repeat(24),
  }, 3);
  const dashTree = dash({ time: 1.9, width: 1080, height: 1080, fps: 60 });
  const clipIds = new Set();
  let unitSize = 0;
  let toggleSize = 0;
  walk(dashTree, (n) => {
    if (n.t === "clipPath") clipIds.add(n.p.id);
    if (n.t === "text" && n.p?.children === "Mbps") unitSize = n.p.style.fontSize;
    if (n.t === "text" && n.p?.children === "A".repeat(24)) toggleSize = n.p.style.fontSize;
  });
  assert.ok(clipIds.size > 1, "MotionBlur samples must not duplicate clipPath ids");
  assert.ok(unitSize > 0 && unitSize * 4 * 0.95 <= 674 * 0.21, `unit overflows c2 at 1080x1080: fontSize=${unitSize}`);
  assert.ok(toggleSize > 0 && toggleSize * 24 * 0.68 <= 320 - 56, `toggleLabel collides with ON: fontSize=${toggleSize}`);

  // rhythm-shapes-v2: 6-char finalWord on beat 8 stays inside the left half of 1080x1080.
  const rhythmEntry = catalog.find(t => t.id === "rhythm-shapes-v2");
  const rhythm = await compileTemplate("rhythm-shapes-v2", { ...defaultsOf(rhythmEntry), beats: 8, finalWord: "LAUNCH" }, 2);
  let goSize = 0;
  walk(rhythm({ time: 1.95, width: 1080, height: 1080, fps: 60 }), (n) => {
    if (n.t === "text" && n.p?.children === "LAUNCH") goSize = n.p.style.fontSize;
  });
  assert.ok(goSize > 0 && goSize * 6 * 0.85 <= 540 - 99.4 * 1.15, `finalWord clips off left edge: fontSize=${goSize}`);

  // title-lockup-v2: three 48-char credits fit inside 1080x1080 without overflowing.
  const lockupEntry = catalog.find(t => t.id === "title-lockup-v2");
  const c48 = "X".repeat(48);
  const lockup = await compileTemplate("title-lockup-v2", {
    ...defaultsOf(lockupEntry), creditLeft: c48, creditCenter: c48, creditRight: c48,
  }, 3);
  let creditFontSize = 0;
  walk(lockup({ time: 2.5, width: 1080, height: 1080, fps: 60 }), (n) => {
    if (n.t === "div" && n.p?.style?.justifyContent === "space-between") creditFontSize = n.p.style.fontSize;
  });
  assert.ok(creditFontSize > 0 && creditFontSize * 144 * 0.70 <= 1080, `credits overflow square frame: fontSize=${creditFontSize}`);
});
