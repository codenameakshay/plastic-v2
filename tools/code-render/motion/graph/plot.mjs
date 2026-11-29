import { clamp } from "../easing.mjs";
import { Path } from "../shapes.mjs";
import { animate, lerp, track, withCreate } from "./animate.mjs";
import { lineData, plane, range } from "./geometry.mjs";

// Non-dyadic probes help catch oscillations that repeat at every dyadic probe.
const offGrid = (1 - Math.sqrt(1 / 3)) / 2;
const maxDepth = 24;
const maxRefinementsPerInterval = 1024;

function sampleCurve(valueAt, [start, end], samples, tolerance, draw, gap) {
  let refinements;
  function refine(a, ya, b, yb, depth, ym = valueAt(lerp(a, b, 0.5))) {
    if (refinements-- <= 0) return gap();
    const mid = lerp(a, b, 0.5);
    const y1 = valueAt(lerp(a, mid, 0.5));
    const y3 = valueAt(lerp(mid, b, 0.5));
    const probes = [ya, y1, ym, y3, yb];
    const extra = u => valueAt(lerp(a, b, u));
    if (probes.every(y => y === null) && [offGrid, 1 - offGrid].every(u => extra(u) === null)) return gap();
    const rounding = 4 * Number.EPSILON * Math.max(Math.abs(ya), Math.abs(yb));
    const fits = (y, u) => y !== null && Math.abs(y - lerp(ya, yb, u)) <= tolerance + rounding;
    if (ya !== null && yb !== null && [y1, ym, y3].every((y, i) => fits(y, (i + 1) / 4)) &&
        [offGrid, 1 - offGrid].every(u => fits(extra(u), u))) {
      return draw(a, ya, b, yb);
    }
    // Unresolved edges include non-finite samples and jumps. Never join across them.
    if (depth === 0 || mid === a || mid === b) return gap();
    refine(a, ya, mid, ym, depth - 1, y1);
    refine(mid, ym, b, yb, depth - 1, y3);
  }
  let a = start;
  let ya = valueAt(a);
  for (let i = 1; i < samples; i++) {
    const b = lerp(start, end, i / (samples - 1));
    const yb = valueAt(b);
    refinements = maxRefinementsPerInterval;
    if (a < b) refine(a, ya, b, yb, maxDepth);
    a = b;
    ya = yb;
  }
}

function clippedSegment(x1, y1, x2, y2) {
  if ((y1 < 0 && y2 < 0) || (y1 > 1 && y2 > 1)) return null;
  const from = clamp(y1);
  const to = clamp(y2);
  const span = y2 - y1;
  const scale = Math.max(Math.abs(y1), Math.abs(y2));
  const at = y => lerp(x1, x2, Number.isFinite(span) ? (y - y1) / span
    : (y / scale - y1 / scale) / (y2 / scale - y1 / scale));
  return [
    [from === y1 ? x1 : at(from), from],
    [to === y2 ? x2 : at(to), to],
  ];
}

// SVG dashes restart at each M command. Measure the visible runs together so
// Create travels left-to-right without jumping the pen across a gap.
function trace(runs) {
  let length = 0;
  const strokes = runs.map(points => {
    const distances = points.map(([x, y], i) => {
      if (i) length += Math.hypot(x - points[i - 1][0], y - points[i - 1][1]);
      return length;
    });
    return { points, distances, d: lineData(points) };
  });
  return {
    d: strokes.map(stroke => stroke.d).join(" "),
    draw(u) {
      const max = length * clamp(u);
      const paths = [];
      for (const { points, distances, d } of strokes) {
        if (distances.at(-1) <= max) paths.push(d);
        else if (distances[0] < max) {
          const end = distances.findIndex(distance => distance > max);
          const ratio = (max - distances[end - 1]) / (distances[end] - distances[end - 1]);
          const last = points[end - 1].map((v, i) => lerp(v, points[end][i], ratio));
          paths.push(lineData([...points.slice(0, end), last]));
          break;
        } else break;
      }
      return paths.join(" ");
    },
  };
}

export function Plot(fn, { axes, domain, samples = 65, ...paint } = {}) {
  if (typeof fn !== "function") throw new TypeError("Plot requires a function");
  domain = range(domain ?? axes?.xRange ?? [-1, 1], "domain");
  if (axes === undefined) axes = Object.freeze(plane({ xRange: domain }));
  if (typeof axes?.c2p !== "function") throw new TypeError("axes must be an Axes object");
  if (!Number.isInteger(samples) || samples < 2 || samples > 1025) {
    throw new RangeError("samples must be an integer from 2 to 1025");
  }
  const [low, high] = axes.yRange;
  const span = high - low;
  const start = Math.max(domain[0], axes.xRange[0]);
  const end = Math.min(domain[1], axes.xRange[1]);
  const valueAt = x => {
    const y = fn(x);
    if (!Number.isFinite(y)) return null;
    const offset = y - low;
    const ratio = Number.isFinite(offset) ? offset / span : y / span - low / span;
    return Math.max(-Number.MAX_VALUE, Math.min(Number.MAX_VALUE, ratio));
  };
  const runs = [];
  let run = null;
  function gap() { run = null; }
  function draw(...edge) {
    const clipped = clippedSegment(...edge);
    if (!clipped) return gap();
    const [a, b] = clipped.map(([x, ratio]) => axes.c2p(x, lerp(low, high, ratio)));
    if (!run || run.at(-1)[0] !== a[0] || run.at(-1)[1] !== a[1]) runs.push(run = [a]);
    run.push(b);
  }
  if (start < end) sampleCurve(valueAt, [start, end], samples, 0.5 / axes.height, draw, gap);
  const traced = trace(runs);
  const path = Path({ ...paint, x: 0, y: 0, angle: 0, scale: 1, fill: "none", d: traced.d,
    bounds: [axes.x, axes.y, axes.x + axes.width, axes.y + axes.height] });
  const plot = Object.freeze({ ...path, axes, fn, domain,
    at(x) {
      if (!Number.isFinite(x) || x < start || x > end) return null;
      const y = fn(x);
      return Number.isFinite(y) && y >= low && y <= high ? axes.c2p(x, y) : null;
    },
  });
  return withCreate(plot, () => animate(plot, () => ({
    d: track("", traced.d, (_from, _to, u) => traced.draw(u)),
    visible: () => true,
  }), true));
}
