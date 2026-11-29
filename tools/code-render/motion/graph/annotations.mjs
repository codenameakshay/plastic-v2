import { clamp } from "../easing.mjs";
import { Dot, Line } from "../shapes.mjs";
import { animate, lerp, track } from "./animate.mjs";
import { finite, positive } from "./geometry.mjs";

const annotations = new WeakMap();

function checkPlot(plot) {
  if (typeof plot?.at !== "function" || typeof plot.fn !== "function" || !plot.axes || !plot.domain) {
    throw new TypeError("curve annotations require a Plot");
  }
}

function dotAt(plot, x, opacity) {
  const point = plot.at(x);
  return point ? { x: point[0], y: point[1], opacity } : { x: 0, y: 0, opacity: 0 };
}

function tangentPoints(plot, x, point, epsilon) {
  const left = Math.max(plot.domain[0], plot.axes.xRange[0]);
  const right = Math.min(plot.domain[1], plot.axes.xRange[1]);
  const step = left < x && x < right ? Math.min(epsilon, x - left, right - x) : epsilon;
  function sample(at) {
    if (at === x) return point;
    const y = plot.fn(at);
    if (!Number.isFinite(y)) return point;
    const probe = plot.axes.c2p(at, y);
    return probe.every(Number.isFinite) ? probe : point;
  }
  return [sample(Math.max(left, x - step)), sample(Math.min(right, x + step))];
}

function lineAt(plot, x, separation, { opacity, length, epsilon }) {
  const point = plot.at(x);
  const secant = x + separation !== x;
  let other = secant ? plot.at(x + separation) : null;
  if (!point || (secant && !other)) return { x: 0, y: 0, dx: 0, dy: 0, opacity: 0 };
  if (other?.[0] === point[0] && other[1] === point[1]) other = null;
  const [a, b] = other
    ? separation > 0 ? [point, other] : [other, point]
    : tangentPoints(plot, x, point, epsilon);
  const dx = b[0] - a[0];
  const dy = b[1] - a[1];
  const span = Math.hypot(dx, dy);
  if (span === 0) return { x: point[0], y: point[1], dx: 0, dy: 0, opacity: 0 };
  const size = other ? Math.max(length, span) : length;
  const vx = dx / span * size;
  const vy = dy / span * size;
  const center = other ? point.map((v, i) => lerp(v, other[i], 0.5)) : point;
  return { x: center[0] - vx / 2, y: center[1] - vy / 2, dx: vx, dy: vy, opacity };
}

export function CurveDot(plot, options = {}) {
  checkPlot(plot);
  const { x = plot.domain[0], opacity = 1, ...style } = options;
  const curveX = finite(x, "curve x");
  const at = x => dotAt(plot, x, opacity);
  const target = Object.freeze({ ...Dot({ ...style, ...at(curveX) }), curveX });
  annotations.set(target, { plot, at });
  return target;
}

function curveLine(plot, options, separation) {
  checkPlot(plot);
  const { x = plot.domain[0], length = 80, opacity = 1,
    epsilon = Math.min(plot.domain[1] - plot.domain[0], plot.axes.xRange[1] - plot.axes.xRange[0]) * 1e-5,
    ...style } = options;
  finite(x, "curve x");
  positive(length, "line length");
  positive(epsilon, "epsilon");
  const at = (x, delta) => lineAt(plot, x, delta, { length, opacity, epsilon });
  const target = Object.freeze({ ...Line({ ...style, ...at(x, separation) }), curveX: x, separation });
  annotations.set(target, { plot, at });
  return target;
}

export const TangentLine = (plot, options = {}) => curveLine(plot, options, 0);

export function SecantLine(plot, { dx, ...options } = {}) {
  if (finite(dx, "secant dx") === 0) throw new RangeError("secant dx must not be zero");
  return curveLine(plot, options, dx);
}

function poseTracks(at) {
  return Object.fromEntries(Object.keys(at(0, 0)).map(key => [key, (u, p) => at(u, p)[key]]));
}

export function MoveAlongPath(target, plot, { from, to } = {}) {
  checkPlot(plot);
  const annotation = annotations.get(target);
  if (annotation ? annotation.plot !== plot : target?.kind !== "dot") {
    throw new TypeError("MoveAlongPath requires a Dot or an annotation from this Plot");
  }
  if (from !== undefined) finite(from, "from");
  const end = finite(to ?? plot.domain[1], "to");
  const at = annotation?.at ?? (x => dotAt(plot, x, target.opacity));
  return animate(target, state => {
    const curveX = track(from ?? state.curveX ?? plot.domain[0], end, (a, b, u) => lerp(a, b, clamp(u)));
    return { curveX, ...poseTracks((u, p) => at(curveX(u, p), state.separation)) };
  });
}

export function SecantToTangent(target) {
  const annotation = annotations.get(target);
  if (!annotation || !target.separation) throw new TypeError("SecantToTangent requires a SecantLine");
  return animate(target, state => {
    const separation = track(state.separation, 0, (a, b, u) => lerp(a, b, clamp(u)));
    return { separation, ...poseTracks((u, p) => annotation.at(state.curveX, separation(u, p))) };
  });
}
