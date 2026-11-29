import { lerp } from "./animate.mjs";

export function finite(value, name) {
  if (!Number.isFinite(value)) throw new RangeError(`${name} must be finite`);
  return value;
}

export function positive(value, name) {
  if (finite(value, name) <= 0) throw new RangeError(`${name} must be positive`);
  return value;
}

export function range(bounds, name) {
  if (!Array.isArray(bounds) || bounds.length !== 2) throw new TypeError(`${name} must be a [min, max] array`);
  const [min, max] = bounds;
  finite(min, name);
  finite(max, name);
  positive(max - min, `${name} span`);
  return Object.freeze([min, max]);
}

export function plane({ x = 0, y = 0, width = 320, height = 180, xRange = [-1, 1], yRange = [-1, 1] }) {
  finite(x, "x");
  finite(y, "y");
  positive(width, "width");
  positive(height, "height");
  const [left, right] = xRange = range(xRange, "xRange");
  const [bottom, top] = yRange = range(yRange, "yRange");
  return {
    x, y, width, height, xRange, yRange,
    c2p: (a, b) => [x + (a - left) / (right - left) * width, y + (top - b) / (top - bottom) * height],
  };
}

export const inRange = (x, [lo, hi]) => Math.min(hi, Math.max(lo, x));
export const lineData = points => points.map(([x, y], i) => `${i === 0 ? "M" : "L"}${x} ${y}`).join(" ");

export function ticks(spec, bounds) {
  if (Array.isArray(spec)) {
    return spec.map(value => finite(value, "tick")).filter(value => inRange(value, bounds) === value);
  }
  if (!Number.isInteger(spec) || spec < 0 || spec > 200) throw new RangeError("tick count must be from 0 to 200");
  const [lo, hi] = bounds;
  return Array.from({ length: spec }, (_, i) => {
    const value = lerp(lo, hi, i / Math.max(1, spec - 1));
    return i > 0 && i < spec - 1 && Math.abs(value) <= (hi - lo) * Number.EPSILON ? 0 : value;
  });
}

export const tickText = (value, precision = 8) => String(Number(value.toPrecision(precision)));
