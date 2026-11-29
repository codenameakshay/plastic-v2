import flubber from "flubber";
// Flubber's locked path measurer is also the fallback for headless Node callers.
import { svgPathProperties } from "svg-path-properties";
import { clamp } from "../easing.mjs";
import { arrowHead } from "../shapes.mjs";

const kinds = new Set(["path", "circle", "dot", "rect", "line", "arrow"]);
export const isPathShape = shape => kinds.has(shape?.kind);

function outline(s) {
  switch (s.kind) {
    case "path": return s.d;
    case "circle":
    case "dot": {
      const r = Math.max(0, s.r);
      if (!r) return "M0,0Z";
      return `M${r},0 A${r},${r} 0 0 1 ${-r},0 A${r},${r} 0 0 1 ${r},0 Z`;
    }
    case "rect": {
      const x = Math.max(0, s.width) / 2, y = Math.max(0, s.height) / 2;
      const rx = Math.min(x, Math.max(0, s.rx)), ry = Math.min(y, Math.max(0, s.rx));
      if (!rx || !ry) return `M${x},${-y} V${y} H${-x} V${-y} Z`;
      return `M${x - rx},${-y} A${rx},${ry} 0 0 1 ${x},${-y + ry} V${y - ry}` +
        ` A${rx},${ry} 0 0 1 ${x - rx},${y} H${-x + rx}` +
        ` A${rx},${ry} 0 0 1 ${-x},${y - ry} V${-y + ry}` +
        ` A${rx},${ry} 0 0 1 ${-x + rx},${-y} Z`;
    }
    case "line": return `M0,0 L${s.dx},${s.dy}`;
    case "arrow": {
      const [[ax, ay], [bx, by]] = arrowHead(s);
      return `M0,0 L${s.dx},${s.dy} M${ax},${ay} L${s.dx},${s.dy} L${bx},${by}`;
    }
    default: throw new TypeError(`cannot morph ${s.kind} as an SVG path`);
  }
}

function measure(d) {
  if (typeof document === "undefined") return svgPathProperties(d);
  const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
  path.setAttribute("d", d);
  return path;
}

function contours(d) {
  if (typeof d !== "string") throw new TypeError("Morph requires SVG path data");
  const paths = flubber.splitPathString(d);
  if (!paths.length && d.trim()) throw new TypeError("Morph requires valid SVG path data");
  return paths.map(path => {
    const geometry = measure(path);
    const length = geometry.getTotalLength();
    if (!Number.isFinite(length)) throw new TypeError("Morph requires finite SVG path geometry");
    const start = !length && path.slice(1).match(/[-+]?(?:\d*\.\d+|\d+)(?:e[-+]?\d+)?/gi).slice(0, 2).map(Number);
    return {
      length,
      closed: /z$/i.test(path),
      point(u) {
        if (!length) return start;
        const { x, y } = geometry.getPointAtLength(u * length);
        return [x, y];
      },
    };
  });
}

const count = length => Math.max(8, Math.min(256, Math.ceil(length / 3)));
const points = (contour, n, includeEnd) => Array.from({ length: n }, (_, i) =>
  contour.point(i / (includeEnd ? n - 1 : n)));
const winding = ring => ring.reduce((area, [x, y], i) => {
  const [nx, ny] = ring[(i + 1) % ring.length];
  return area + x * ny - y * nx;
}, 0);
const pathData = (ring, closed) => `M${ring.join("L")}${closed ? "Z" : ""}`;

function collapsed(contour) {
  const ring = points(contour, count(contour.length), !contour.closed);
  const center = ring.reduce(([x, y], [nx, ny]) => [x + nx / ring.length, y + ny / ring.length], [0, 0]);
  return { length: 0, closed: contour.closed, point: () => center };
}

function samplePair(a, b) {
  a ??= collapsed(b);
  b ??= collapsed(a);
  const closed = a.closed && b.closed;
  const n = count(Math.max(a.length, b.length));
  const from = points(a, n, !closed), to = points(b, n, !closed);
  return { from, to, closed, wa: Math.sign(winding(from)), wb: Math.sign(winding(to)) };
}

function interpolatePair({ from, to, closed, wa, wb }, compound, reverseDestination) {
  if (reverseDestination) wb = -wb;
  if (closed && (!compound || !wa || !wb || wa === wb)) {
    const sample = flubber.interpolate(from, to, { string: false, maxSegmentLength: false });
    // Flubber makes every ring clockwise. Restore winding so holes remain holes.
    return u => {
      const ring = sample(u);
      return pathData(compound && (wa || wb) < 0 ? ring.reverse() : ring, true);
    };
  }
  // Keep open endpoints in order, and preserve opposing winding in compound paths.
  return u => pathData(from.map(([x, y], i) => [x + (to[i][0] - x) * u, y + (to[i][1] - y) * u]), closed);
}

const cache = new Map();
export function pathMorph(from, to) {
  const a = outline(from), b = outline(to);
  const key = JSON.stringify([a, b]);
  if (cache.has(key)) return cache.get(key);
  const start = contours(a), end = a === b ? start : contours(b);
  const n = Math.max(start.length, end.length);
  const contoursToPair = Array.from({ length: n }, (_, i) => samplePair(start[i], end[i]));
  const woundPairs = contoursToPair.filter(({ closed, wa, wb }) => closed && wa && wb);
  // Reversing every closed contour leaves the same nonzero fill. Align their
  // directions before interpolation so the rings do not fold in on themselves.
  const reverseDestination = woundPairs.length > 0 && woundPairs.every(({ wa, wb }) => wa === -wb);
  const pairs = contoursToPair.map(contour => interpolatePair(contour, n > 1, reverseDestination));
  const sample = progress => {
    const u = clamp(progress);
    return u === 0 || a === b ? a : u === 1 ? b : pairs.map(draw => draw(u)).join(" ");
  };
  if (cache.size >= 128) cache.delete(cache.keys().next().value);
  cache.set(key, sample);
  return sample;
}
