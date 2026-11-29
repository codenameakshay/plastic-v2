import { clamp } from "./easing.mjs";
import { isPathShape, pathMorph } from "./morph/paths.mjs";
import { localBounds } from "./shapes.mjs";

const tween = (a, b, u) => a + (b - a) * u;
export const track = (from, to, sample = tween) =>
  (u, progress) => progress === 0 ? from : progress === 1 ? to : sample(from, to, u);
const mixPaint = (a, b, u) => a === b || u <= 0 ? a : u >= 1 ? b :
  `color-mix(in srgb, ${a === "none" ? "transparent" : a} ${(1 - u) * 100}%, ${b === "none" ? "transparent" : b})`;

export function animate(target, prepare, { incoming = false, allowCamera = false } = {}) {
  if (!target || (target.kind === "camera" && !allowCamera)) {
    throw new TypeError("this animation requires a shape");
  }
  return Object.freeze({ target, prepare, incoming });
}

export const Create = target => animate(target, () => ({
  draw: track(0, 1, (_a, _b, u) => clamp(u)),
  visible: track(true, true, () => true),
}), { incoming: true });

function fade(target, { shift = [0, 0] }, incoming) {
  const [x, y] = shift;
  const offset = Object.freeze({ x, y });
  const origin = Object.freeze({ x: 0, y: 0 });
  const from = incoming ? offset : origin;
  const to = incoming ? origin : offset;
  return animate(target, state => ({
    fade: track(incoming ? 0 : 1, 1, (_a, _b, u) => incoming ? clamp(u) : 1 - clamp(u)),
    visible: track(incoming || state.visible, incoming, () => incoming || state.visible),
    shift: track(from, origin, (_a, _b, u) =>
      Object.freeze({ x: tween(from.x, to.x, u), y: tween(from.y, to.y, u) })),
  }), { incoming });
}

export const FadeIn = (target, options = {}) => fade(target, options, true);
export const FadeOut = (target, options = {}) => fade(target, options, false);

export function GrowFrom(target, point = [0, 0]) {
  const pivot = typeof point === "string" ? point : Object.freeze([...point]);
  return animate(target, s => {
    let xy = pivot;
    if (typeof pivot === "string") {
      const bounds = localBounds(s);
      if (!bounds) throw new TypeError("GrowFrom by edge requires local bounds for Path and Text");
      const [left, top, right, bottom] = bounds;
      const centerX = (left + right) / 2;
      const centerY = (top + bottom) / 2;
      switch (pivot) {
        case "left": xy = [left, centerY]; break;
        case "right": xy = [right, centerY]; break;
        case "top": xy = [centerX, top]; break;
        case "bottom": xy = [centerX, bottom]; break;
        default: throw new RangeError(`unknown GrowFrom edge: ${pivot}`);
      }
    }
    const [x, y] = xy;
    const at = scale => Object.freeze({ x, y, scale });
    return {
      grow: track(at(0), null, (_a, _b, u) => at(Math.max(0, u))),
      visible: track(true, true, () => true),
    };
  }, { incoming: true });
}

export function Indicate(target, { scale = 1.18, color = "#ffe47a" } = {}) {
  return animate(target, () => ({
    pulse: track(null, null, (_a, _b, u) => {
      const p = Math.sin(Math.PI * clamp(u)) ** 2;
      return Object.freeze({ scale: tween(1, scale, p), color, progress: p });
    }),
  }));
}

export function MoveTo(target, [x, y]) {
  return animate(target, s => ({ x: track(s.x, x), y: track(s.y, y) }), { allowCamera: true });
}

export const Rotate = (target, degrees) => animate(target, s => ({ angle: track(s.angle, s.angle + degrees) }));

export const Transform = (target, to) => transform(target, to);

export function transform(target, to, forceMorph = false) {
  if (target.kind !== to.kind && !(isPathShape(target) && isPathShape(to))) {
    throw new TypeError("Transform requires the same kind or two geometric shapes");
  }
  return animate(target, from => {
    const morph = forceMorph || from.kind !== to.kind;
    const entries = [];
    if (morph) {
      const sample = pathMorph(from, to);
      entries.push(["kind", track(from.kind, to.kind, () => "path")]);
      entries.push(["d", track(from.d, to.d, (_a, _b, u) => sample(u))]);
    }
    for (const key of Object.keys(to)) {
      if (key === "id" || key === "kind" || (morph && key === "d")) continue;
      const a = from[key];
      const b = to[key];
      if (a === b) continue;
      if (typeof a === "number" && typeof b === "number") entries.push([key, track(a, b)]);
      else if (key === "fill" || key === "stroke") entries.push([key, track(a, b, mixPaint)]);
      else entries.push([key, track(a, b, () => a)]);
    }
    return Object.fromEntries(entries);
  }, { allowCamera: true });
}

export const pulsePaint = (paint, pulse) => paint === "none" || !pulse
  ? paint : mixPaint(paint, pulse.color, pulse.progress);
