export const identity = Object.freeze([1, 0, 0, 1, 0, 0]);
export const translate = (x, y) => [1, 0, 0, 1, x, y];
const scale = (x, y) => [x, 0, 0, y, 0, 0];

export function multiply([a, b, c, d, x, y], [e, f, g, h, u, v]) {
  return [a * e + c * f, b * e + d * f, a * g + c * h, b * g + d * h,
    a * u + c * v + x, b * u + d * v + y];
}

export function svgMatrix(transform) {
  let result = identity;
  for (const [, op, args] of (transform ?? "").matchAll(/([a-z]+)\(([^)]+)\)/g)) {
    const [a, b = op === "scale" ? a : 0, ...rest] = args.trim().split(/[ ,]+/).map(Number);
    switch (op) {
      case "scale": result = multiply(result, scale(a, b)); break;
      case "translate": result = multiply(result, translate(a, b)); break;
      case "matrix": result = multiply(result, [a, b, ...rest]); break;
      default: throw new TypeError(`unsupported MathJax transform: ${op}`);
    }
  }
  return result;
}
