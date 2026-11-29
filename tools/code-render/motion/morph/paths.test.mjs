import assert from "node:assert/strict";
import { test } from "node:test";
import { Transform } from "../animations.mjs";
import { Circle, Path, Rect } from "../shapes.mjs";
import { parallel, timeline } from "../timeline.mjs";
import { Morph } from "./index.mjs";

test("Transform preserves identity and uses the last shape for the next morph", () => {
  const circle = Circle({ id: "item", r: 20, x: 10 });
  const square = Rect({ id: "destination", width: 40, height: 40, rx: 4, x: 30 });
  const end = Circle({ r: 30, x: 40 });
  const scene = timeline(t => {
    t.play(Transform(circle, square));
    t.play(Transform(circle, end));
  });
  const at = time => scene.at(time).objects[0];
  assert.equal(at(0).kind, "circle");
  assert.equal(at(0.5).kind, "path");
  assert.equal(at(0.5).x, 20);
  assert.deepEqual([at(1).kind, at(1).rx, at(1).id], ["rect", 4, "item"]);
  const halfway = at(1.5);
  assert.equal(halfway.kind, "path");
  assert.notEqual(halfway.d, at(0.5).d);
  assert.equal(at(2).r, 30);
  assert.deepEqual(at(1.5), halfway);
  assert.throws(() => timeline(t => t.play(parallel(Morph(circle, square), Morph(circle, end)))), /overlapping/);
});

test("Morph interpolates open endpoints, supports relative subpaths, and keeps exact endpoints", () => {
  const a = "M0,0h20m5,5v20";
  const b = "M10,0v20m5,5h30";
  const scene = timeline(t => t.play(Morph(a, b)));
  const at = time => scene.at(time).objects[0].d;
  assert.equal(at(0), a);
  const midpoint = at(0.5);
  assert.match(midpoint, /^M5,0L.*L15,10 M20,15L.*L35,25$/);
  assert.equal(at(1), b);
  assert.equal(at(0.5), midpoint);
});

test("a point can grow into a path, but invalid path data fails", () => {
  const scene = timeline(t => t.play(Morph(Circle({ r: 0 }), Path({ d: "M0,0 L20,10" }))));
  assert.match(scene.at(0.5).objects[0].d, /^M0,0L.*L10,5$/);
  assert.throws(() => timeline(t => t.play(Morph("not a path", "not a path"))), TypeError);
});

test("Morph retains opposite contour winding at the midpoint", () => {
  const a = Path({ d: "M0,0H80V80H0Z M20,20V60H60V20Z" });
  const b = Path({ d: "M0,0H100V100H0Z M30,30V70H70V30Z" });
  const scene = timeline(t => t.play(Morph(a, b)));
  const d = scene.at(0.5).objects[0].d;
  const areas = d.split(" ").map(contour => {
    const xy = contour.slice(1, -1).split("L").map(point => point.split(",").map(Number));
    return xy.reduce((sum, [x, y], i) => {
      const [nx, ny] = xy[(i + 1) % xy.length];
      return sum + x * ny - y * nx;
    }, 0);
  });
  assert.equal(areas.length, 2);
  assert(areas[0] > 15_000);
  assert(areas[1] < -3_000);
});

test("Morph keeps a hole when both contours reverse winding and gain a vertex", () => {
  const a = "M0,0H80V80H0Z M20,20V60H60V20Z";
  const b = "M-5,0V85H85V5L80,0Z M20,20H55L60,25V60H20Z";
  const scene = timeline(t => t.play(Morph(a, b)));
  const at = time => scene.at(time).objects[0].d;
  assert.equal(at(0), a);
  assert.equal(at(1), b);
  const middle = at(0.5);
  for (const time of [0.999, 0.5, 0.001]) {
    const contours = at(time).split(" ").map(d => d.slice(1, -1).split("L").map(p => p.split(",").map(Number)));
    const edges = contours.map(ring => ring.map((p, i) => [p, ring[(i + 1) % ring.length]]));
    const area = segments => segments.reduce((sum, [[x, y], [nx, ny]]) => sum + x * ny - y * nx, 0) / 2;
    const [[outerX, outerY], [innerX, innerY]] = contours.map(ring => ring.reduce(
      ([loX, loY], [x, y]) => [Math.min(loX, x), Math.min(loY, y)], [Infinity, Infinity]));
    assert(outerX < innerX && outerY < innerY, `hole position at ${time}`);
    assert(area(edges[0]) > 6_000 && area(edges[1]) < -1_450, `contour areas at ${time}`);
    const side = ([ax, ay], [bx, by], [x, y]) => (bx - ax) * (y - ay) - (by - ay) * (x - ax);
    const crosses = ([p, q], [r, s]) => side(p, q, r) * side(p, q, s) < -1e-7 &&
      side(r, s, p) * side(r, s, q) < -1e-7;
    const allEdges = edges.flat();
    assert(!allEdges.some((edge, i) => allEdges.slice(i + 1).some(other => crosses(edge, other))),
      `paths cross at ${time}`);
  }
  assert.equal(at(0.5), middle);
});
