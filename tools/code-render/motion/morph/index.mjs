import { transform } from "../animations.mjs";
import { Path } from "../shapes.mjs";
import { isPathShape } from "./paths.mjs";

export function Morph(from, to) {
  const target = typeof from === "string" ? Path({ d: from }) : from;
  const destination = typeof to === "string" ? Path({ d: to }) : to;
  if (!isPathShape(target) || !isPathShape(destination)) {
    throw new TypeError("Morph needs two SVG paths or geometric shapes");
  }
  return transform(target, destination, true);
}
