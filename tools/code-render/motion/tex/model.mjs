import { animate, track, Transform } from "../animations.mjs";
import { clamp } from "../easing.mjs";
import { shape } from "../shapes.mjs";
import { equation } from "./layout.mjs";
import { matchEquations } from "./match.mjs";

export function Tex(tex, { size = 48, display = true, isolate = [], ...props } = {}) {
  if (typeof tex !== "string") throw new TypeError("Tex needs a LaTeX string");
  if (!Number.isFinite(size) || size <= 0) throw new RangeError("Tex size must be positive and finite");
  if (typeof display !== "boolean") throw new TypeError("Tex display must be a boolean");
  if (!Array.isArray(isolate) || Array.from(isolate).some(s => typeof s !== "string" || !s.trim())) {
    throw new TypeError("Tex isolate must be an array of nonempty strings");
  }
  const model = equation(tex, display, [...new Set(isolate)].sort());
  const x = model.width * size / 2000, y = model.height * size / 2000;
  return shape("tex", props, { model, size, bounds: Object.freeze([-x, -y, x, y]) },
    { fill: "#f5f5f5", stroke: "none" });
}

export function Write(target) {
  if (target?.kind !== "tex") throw new TypeError("Write needs a Tex object");
  return animate(target, () => ({
    draw: track(0, 1, (_a, _b, u) => clamp(u)),
    visible: () => true,
  }), { incoming: true });
}

export function TransformMatchingTex(target, destination) {
  if (target?.kind !== "tex" || destination?.kind !== "tex") {
    throw new TypeError("TransformMatchingTex needs two Tex objects");
  }
  const transition = Transform(target, destination);
  return animate(target, state => {
    const sample = matchEquations(state.model, destination.model);
    return {
      ...transition.prepare(state),
      texMorph: track(null, null, (_a, _b, u) => sample(u)),
    };
  });
}
