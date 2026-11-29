const plans = new WeakMap();
const mix = (a, b, u) => a + (b - a) * u;
const pose = (glyph, opacity = 1, transform = glyph.transform) => ({ glyph, opacity, transform });

function plan(from, to) {
  const queues = new Map();
  const used = new Set();
  for (const part of to.parts) {
    if (!queues.has(part.key)) queues.set(part.key, { items: [], next: 0 });
    queues.get(part.key).items.push(part);
  }
  const pairs = from.parts.map(a => {
    const queue = queues.get(a.key);
    const b = queue?.items[queue.next++];
    if (b) used.add(b);
    return { a, b, same: a.glyphs.length === b?.glyphs.length && a.glyphs.every((g, i) => g.key === b.glyphs[i].key) };
  });
  const arriving = to.parts.filter(part => !used.has(part));
  return u => {
    if (u <= 0) return from.glyphs.map(g => pose(g));
    if (u >= 1) return to.glyphs.map(g => pose(g));
    const result = [];
    for (const { a, b, same } of pairs) {
      if (!b) {
        for (const g of a.glyphs) result.push(pose(g, 1 - u));
      } else if (same) {
        for (const [i, g] of a.glyphs.entries()) {
          result.push(pose(g, 1, g.transform.map((value, j) => mix(value, b.glyphs[i].transform[j], u))));
        }
      } else {
        // The same TeX can choose different outlines in display or script style.
        // Move both drawings along the same trajectory while changing the style.
        const dx = b.glyphs[0].transform[4] - a.glyphs[0].transform[4];
        const dy = b.glyphs[0].transform[5] - a.glyphs[0].transform[5];
        const shift = (g, u) => g.transform.map((v, i) => i === 4 ? v + dx * u : i === 5 ? v + dy * u : v);
        for (const g of a.glyphs) result.push(pose(g, 1 - u, shift(g, u)));
        for (const g of b.glyphs) result.push(pose(g, u, shift(g, u - 1)));
      }
    }
    for (const part of arriving) for (const g of part.glyphs) result.push(pose(g, u));
    return result;
  };
}

export function matchEquations(from, to) {
  if (!plans.has(from)) plans.set(from, new WeakMap());
  const destinations = plans.get(from);
  if (!destinations.has(to)) destinations.set(to, plan(from, to));
  return destinations.get(to);
}
