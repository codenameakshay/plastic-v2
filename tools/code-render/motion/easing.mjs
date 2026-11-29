const inExpo = u => u === 0 ? 0 : 2 ** (10 * (u - 1));
const inBack = u => u === 0 || u === 1 ? u : u * u * (2.70158 * u - 1.70158);
const family = (name, start) => ({
  ["in" + name]: start,
  ["out" + name]: u => 1 - start(1 - u),
  ["inOut" + name]: u => u < 0.5 ? start(2 * u) / 2 : 1 - start(2 - 2 * u) / 2,
});

export const clamp = u => Math.min(1, Math.max(0, u));

function cubicBezier(x1, y1, x2, y2) {
  const sample = (a, b, u) => 3 * (1 - u) ** 2 * u * a + 3 * (1 - u) * u ** 2 * b + u ** 3;
  return x => {
    if (x <= 0 || x >= 1) return clamp(x);
    let lo = 0;
    let hi = 1;
    for (let i = 0; i < 22; i++) {
      const u = (lo + hi) / 2;
      if (sample(x1, x2, u) < x) lo = u;
      else hi = u;
    }
    return sample(y1, y2, (lo + hi) / 2);
  };
}

export const editorialCurves = Object.freeze({
  editorialOut: cubicBezier(0.22, 1, 0.36, 1),
  editorialIn: cubicBezier(0.42, 0, 1, 1),
});

export const easings = Object.freeze({
  linear: u => u,
  smooth: u => u * u * (3 - 2 * u),
  ...family("Quad", u => u ** 2),
  ...family("Cubic", u => u ** 3),
  ...family("Quart", u => u ** 4),
  ...family("Expo", inExpo),
  ...family("Back", inBack),
});

export function timelineEasing(name) {
  if (Object.hasOwn(easings, name)) return easings[name];
  if (Object.hasOwn(editorialCurves, name)) return editorialCurves[name];
}
