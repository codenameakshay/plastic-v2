import assert from "node:assert/strict";
import { test } from "node:test";
import { easings } from "./easing.mjs";
import { Circle, Path, Rect, Text, camera } from "./shapes.mjs";
import { Create, FadeIn, FadeOut, GrowFrom, Indicate, MoveTo, Rotate, Transform } from "./animations.mjs";
import { parallel, seq, stagger, step, timeline, together } from "./timeline.mjs";

const firstAt = (scene, time) => scene.at(time).objects[0];

test("play and wait hold a pose until the next cue; seeks do not mutate it", () => {
  const dot = Circle({ x: 12, y: 8 });
  const scene = timeline(t => {
    t.wait(1);
    t.play(Create(dot), 2);
    t.wait(1);
    t.play(MoveTo(dot, [32, 16]), 1, { ease: "outCubic" });
    t.play(Rotate(dot, 90), 0.5);
  });
  assert.equal(scene.duration, 5.5);
  assert.equal(firstAt(scene, 0.9).visible, false);
  assert.equal(firstAt(scene, 1).draw, 0);
  assert.equal(firstAt(scene, 2).draw, 0.5);
  assert.deepEqual(firstAt(scene, 3), firstAt(scene, 3.75));
  const mid = firstAt(scene, 4.5);
  assert.equal(mid.x, 29.5);
  assert.equal(mid.y, 15);
  assert.equal(firstAt(scene, 5.25).angle, 45);
  assert.deepEqual(scene.at(500), scene.at(scene.duration));
  firstAt(scene, 4.5).x = 0;
  assert.deepEqual(firstAt(scene, 4.5), mid);
  assert.equal(firstAt(scene, 2).draw, 0.5);
});

test("seq stretches as a unit and chained motions start from the previous endpoint", () => {
  const shape = Circle();
  const scene = timeline(t => t.play(seq(
    step(MoveTo(shape, [9, 0]), 1),
    step(MoveTo(shape, [9, 20]), 2),
    step(Rotate(shape, 45), 1),
  ), 6));
  assert.equal(scene.duration, 6);
  assert.equal(firstAt(scene, 0.75).x, 4.5);
  assert.equal(firstAt(scene, 1.5).x, 9);
  assert.equal(firstAt(scene, 3).x, 9);
  assert.equal(firstAt(scene, 3).y, 10);
  assert.equal(firstAt(scene, 4.5).angle, 0);
  assert.equal(firstAt(scene, 5.25).angle, 22.5);
  assert.equal(firstAt(scene, 6).angle, 45);
});

test("the last representable instant inside a short cue is not its end", () => {
  const shape = Circle();
  const span = 2 * Number.EPSILON;
  const scene = timeline(t => {
    t.wait(1);
    t.play(MoveTo(shape, [8, 0]), span);
  });
  assert.equal(firstAt(scene, 1).x, 0);
  assert.equal(firstAt(scene, 1 + Number.EPSILON).x, 4);
  assert.equal(firstAt(scene, scene.duration).x, 8);
  assert.throws(() => timeline(t => {
    t.wait(1);
    t.play(together(step(MoveTo(shape, [8, 0]), span), step(MoveTo(shape, [9, 0]), span)));
  }), /overlapping x animations/);
});

test("decimal cues in a stretched sequence share an exact boundary", () => {
  const shape = Circle();
  const scene = timeline(t => t.play(seq(
    step(MoveTo(shape, [9, 0]), 0.1),
    step(MoveTo(shape, [9, 20]), 0.2),
    step(MoveTo(shape, [30, 20]), 0.3),
  ), 7));
  assert.equal(scene.duration, 7);
  assert.equal(firstAt(scene, 3.5).y, 20);
  assert.equal(firstAt(scene, 7).x, 30);
});

test("stagger offsets start times, including when a shorter child ends first", () => {
  const a = Circle({ id: "a" }), b = Circle({ id: "b" }), c = Circle({ id: "c" });
  const scene = timeline(t => t.play(stagger(0.25, step(FadeIn(a), 2), FadeIn(b), step(FadeIn(c), 0.25))));
  assert.equal(scene.duration, 2);
  assert.deepEqual(scene.at(0.125).objects.map(s => s.visible), [true, false, false]);
  assert.deepEqual(scene.at(0.625).objects.map(s => s.fade), [0.3125, 0.375, 0.5]);
  assert.deepEqual(scene.at(0.75).objects.map(s => s.fade), [0.375, 0.5, 1]);
});

test("parallel combines properties; incoming visibility does not depend on argument order", () => {
  const shape = Circle();
  const scene = timeline(t => {
    t.wait(1);
    t.play(together(
      step(MoveTo(shape, [8, 12]), 2),
      parallel(FadeIn(shape, { shift: [0, 8] }), Rotate(shape, 180)),
    ));
  });
  assert.equal(scene.duration, 3);
  assert.equal(firstAt(scene, 0.5).visible, false);
  const mid = firstAt(scene, 1.5);
  assert.deepEqual([mid.x, mid.y, mid.angle, mid.fade, mid.shift.y], [2, 3, 90, 0.5, 4]);
  assert.equal(firstAt(scene, 2.5).angle, 180);
  assert.equal(firstAt(scene, 2.5).x, 6);
  assert.throws(() => timeline(t => t.play(parallel(MoveTo(shape, [1, 0]), MoveTo(shape, [2, 0])))), RangeError);
});

test("fade out hides the shape and a new entrance restores it", () => {
  const shape = Rect();
  const scene = timeline(t => {
    t.play(FadeOut(shape, { shift: [12, -8] }), 1);
    t.wait(1);
    t.play(GrowFrom(shape, "bottom"), 1);
    t.play(Indicate(shape), 1);
  });
  assert.deepEqual(firstAt(scene, 0.5).shift, { x: 6, y: -4 });
  assert.equal(firstAt(scene, 0.5).fade, 0.5);
  assert.equal(firstAt(scene, 1).visible, false);
  assert.equal(firstAt(scene, 1.5).visible, false);
  assert.deepEqual(firstAt(scene, 2.5).grow, { x: 0, y: 12, scale: 0.5 });
  assert.equal(firstAt(scene, 2.5).fade, 1);
  assert.equal(firstAt(scene, 3).grow, null);
  assert.deepEqual(firstAt(scene, 3.5).pulse, { scale: 1.18, color: "#ffe47a", progress: 1 });
  assert.equal(firstAt(scene, 4).pulse, null);
});

test("a second FadeOut does not make an already hidden shape reappear", () => {
  const shape = Rect();
  const scene = timeline(t => {
    t.play(FadeOut(shape), 1);
    t.play(FadeOut(shape), 1);
    t.play(FadeIn(shape), 1);
  });
  assert.equal(firstAt(scene, 0.5).visible, true);
  assert.equal(firstAt(scene, 1).visible, false);
  assert.equal(firstAt(scene, 1.5).visible, false);
  assert.equal(firstAt(scene, 2.5).visible, true);
  assert.equal(firstAt(scene, 2.5).fade, 0.5);
});

test("Transform interpolates geometry; identity and path data are not morphed", () => {
  const a = Path({ id: "original", x: 4, d: "M 0 0 L 12 12", stroke: "#000" });
  const b = Path({ id: "destination", x: 8, d: "M 0 0 H 12", stroke: "#fff" });
  const scene = timeline(t => t.play(Transform(a, b), 2));
  const halfway = firstAt(scene, 1);
  assert.equal(halfway.id, "original");
  assert.equal(halfway.x, 6);
  assert.equal(halfway.d, a.d);
  assert.equal(halfway.stroke, "color-mix(in srgb, #000 50%, #fff)");
  assert.equal(firstAt(scene, 2).d, b.d);
  assert.equal(firstAt(scene, 2).stroke, b.stroke);
  assert.throws(() => Transform(a, Text()), TypeError);
});

test("camera center and zoom seek independently of the scene objects", () => {
  const shape = Circle({ x: 100, y: 50 });
  const view = camera({ x: 30, y: 5 });
  const scene = timeline(t => {
    t.add(shape, view);
    t.wait(1);
    t.play(Transform(view, camera({ x: 60, y: 25, scale: 2 })), 2);
    t.play(MoveTo(view, [90, 25]), 1);
  });
  assert.deepEqual(scene.at(0).camera, view);
  assert.deepEqual(scene.at(2).camera, { kind: "camera", x: 45, y: 15, scale: 1.5 });
  assert.deepEqual(scene.at(3.5).camera, { kind: "camera", x: 75, y: 25, scale: 2 });
  assert.deepEqual(scene.at(9).objects, scene.at(0).objects);
});

test("easings preserve endpoints and their expected shape", () => {
  assert.equal(Object.keys(easings).length, 17);
  for (const [name, ease] of Object.entries(easings)) {
    assert.equal(ease(0), 0, name);
    assert.equal(ease(1), 1, name);
  }
  assert.equal(easings.inQuad(0.5), 0.25);
  assert.equal(easings.outCubic(0.5), 0.875);
  assert.equal(easings.inOutQuart(0.25), 0.03125);
  assert.equal(easings.inExpo(0.5), 0.03125);
  assert.equal(easings.smooth(0.25), 0.15625);
  assert(easings.inBack(0.5) < 0);
  assert(easings.outBack(0.5) > 1);
});

test("invalid times, duplicate IDs, and ambiguous cameras fail at the boundary", () => {
  assert.throws(() => timeline(t => t.wait(-1)), RangeError);
  assert.throws(() => timeline(t => t.play(Create(Circle()), 1, { ease: "toString" })), RangeError);
  assert.throws(() => timeline(() => {}).at(NaN), RangeError);
  assert.throws(() => timeline(t => t.add(Circle({ id: "x" }), Circle({ id: "x" }))), TypeError);
  assert.throws(() => timeline(t => t.add(camera(), camera())), TypeError);
  assert.throws(() => camera({ scale: 0 }), RangeError);
});

test("zero, negative, and nonfinite durations fail before sampling", () => {
  const cue = Create(Circle());
  for (const duration of [0, -1, NaN, Infinity]) {
    assert.throws(() => step(cue, duration), /duration must be positive and finite/);
    assert.throws(() => timeline(t => t.wait(duration)), /wait duration must be positive and finite/);
    assert.throws(() => timeline(t => t.play(seq(cue), duration)), /duration must be positive and finite/);
  }
  for (const empty of [() => seq(), () => together(), () => stagger(0.5)]) {
    assert.throws(empty, /at least one cue/);
  }
  assert.throws(() => stagger(-0.5, cue), /stagger delay must be finite and nonnegative/);
  assert.throws(() => timeline(() => {}).at(-1), /sample time must be finite and nonnegative/);
  assert.throws(() => timeline(t => {
    t.wait(1);
    t.play(cue, Number.MIN_VALUE);
  }), /too small/);
});
