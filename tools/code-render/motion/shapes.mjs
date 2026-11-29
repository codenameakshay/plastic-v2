export function shape(kind, props, geometry, defaults = {}) {
  const {
    id, x = 0, y = 0, angle = 0, scale = 1, opacity = 1,
    stroke = defaults.stroke ?? "#f5f5f5", fill = defaults.fill ?? "none", strokeWidth = 2,
  } = props;
  if (id != null && typeof id !== "string") throw new TypeError("shape id must be a string");
  return Object.freeze({ kind, id, x, y, angle, scale, opacity, stroke, fill, strokeWidth, ...geometry });
}

export const Circle = (props = {}) => shape("circle", props, { r: props.r ?? 20 });
export const Dot = (props = {}) => shape("dot", props, { r: props.r ?? 4 }, { fill: "#f5f5f5", stroke: "none" });
export const Rect = (props = {}) => shape("rect", props, {
  width: props.width ?? 40, height: props.height ?? 24, rx: props.rx ?? 0,
});
export const Line = (props = {}) => shape("line", props, { dx: props.dx ?? 50, dy: props.dy ?? 0 });
export const Arrow = (props = {}) => shape("arrow", props, {
  dx: props.dx ?? 50, dy: props.dy ?? 0, head: props.head ?? 10,
});
export const Path = ({ d, bounds, ...props } = {}) => shape("path", props, {
  d, bounds: bounds && Object.freeze([...bounds]),
});
export const Text = ({ text = "", size = 20, weight = 500, bounds, tabular, anchor, ...props } = {}) => shape("text", props, {
  text: String(text), size, weight, bounds: bounds && Object.freeze([...bounds]),
  ...(tabular ? { tabular } : {}), ...(anchor ? { anchor } : {}),
}, { fill: "#f5f5f5", stroke: "none" });

export function camera({ x = 0, y = 0, scale = 1 } = {}) {
  if (!Number.isFinite(scale) || scale <= 0) throw new RangeError("camera scale must be positive and finite");
  return Object.freeze({ kind: "camera", x, y, scale });
}

export function arrowHead({ dx, dy, head }) {
  const length = Math.hypot(dx, dy);
  if (!length) return [[0, 0], [0, 0]];
  const size = Math.max(0, Math.min(head, length));
  const x = dx / length * size;
  const y = dy / length * size;
  return [[dx - x - y / 2, dy - y + x / 2], [dx - x + y / 2, dy - y - x / 2]];
}

export function localBounds(s) {
  switch (s.kind) {
    case "circle":
    case "dot": return [-s.r, -s.r, s.r, s.r];
    case "rect": return [-s.width / 2, -s.height / 2, s.width / 2, s.height / 2];
    case "line":
    case "arrow": {
      const points = [[0, 0], [s.dx, s.dy], ...(s.kind === "arrow" ? arrowHead(s) : [])];
      const xs = points.map(p => p[0]);
      const ys = points.map(p => p[1]);
      return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
    }
    default: return s.bounds;
  }
}
