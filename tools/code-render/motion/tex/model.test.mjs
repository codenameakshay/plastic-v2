import assert from "node:assert/strict";
import { test } from "node:test";
import { timeline } from "../timeline.mjs";
import { Tex, TransformMatchingTex, Write } from "./model.mjs";

test("Tex caches its math layout, and TeX style changes that layout", () => {
  const source = String.raw`\sum_{n=0}^{\infty} \frac{x_n}{2^n}`;
  const a = Tex(source);
  const b = Tex(source, { x: 60, size: 96, fill: "orange" });
  const inline = Tex(source, { display: false });
  assert.equal(a.model, b.model);
  assert.deepEqual(b.bounds, a.bounds.map(v => 2 * v));
  assert(inline.bounds[3] < a.bounds[3], "inline summation uses less vertical space");
  assert.equal(b.x, 60);
  assert.equal(b.fill, "orange");
  assert.throws(() => Tex(String.raw`\frac{1}`), TypeError);
  assert.throws(() => Tex(String.raw`\text{🧪}`), /no bundled outline/);
  assert.throws(() => Tex(String.raw`\href{https://example.test}{x}`), TypeError);
  assert.throws(() => Tex("x", { size: 0 }), RangeError);
});

test("isolate keeps binary spacing and avoids splitting control words or arguments", () => {
  const source = String.raw`x+\sin x+\frac12`;
  const plain = Tex(source);
  assert.deepEqual(Tex(source, { isolate: ["+", "x", "sin"] }).model.glyphs, plain.model.glyphs);
  assert.deepEqual(Tex(source, { isolate: ["1"] }).model.glyphs, plain.model.glyphs);
  assert.deepEqual(Tex(String.raw`\frac{{x}}{y}`).model.glyphs, Tex(String.raw`\frac{x}{y}`).model.glyphs);
});

test("double braces isolate nested fractions and script arguments", () => {
  const target = Tex("{{2x}}");
  for (const [marked, plain] of [
    [String.raw`\frac{1+{{2x}}}{3}`, String.raw`\frac{1+{2x}}{3}`],
    ["a^{{{2x}}}", "a^{2x}"],
  ]) {
    const nested = Tex(marked);
    assert.deepEqual(nested.model.glyphs, Tex(plain).model.glyphs);
    const scene = timeline(t => t.play(TransformMatchingTex(nested, target)));
    const poses = scene.at(0.5).objects[0].texMorph.filter(pose => pose.opacity === 1);
    assert.deepEqual(poses.map(pose => pose.glyph.key), target.model.glyphs.map(glyph => glyph.key));
  }
});

test("literal text and comments do not become equation markers", () => {
  assert.deepEqual(Tex(String.raw`\text{{Hello}}`).model.glyphs, Tex(String.raw`\text{\{Hello\}}`).model.glyphs);
  assert.deepEqual(Tex(String.raw`\mbox{{Hi}}+x`, { isolate: ["x"] }).model.glyphs,
    Tex(String.raw`\mbox{\{Hi\}}+x`).model.glyphs);
  assert.deepEqual(Tex(String.raw`x% \plasticpart`).model.glyphs, Tex("x").model.glyphs);
  assert.throws(() => Tex(String.raw`\plasticpart{plastic-part-0}{x}`), /reserved for Tex grouping/);
});

test("Write stays hidden before its cue and holds the finished equation", () => {
  const tex = Tex("x+y");
  const scene = timeline(t => {
    t.wait(0.5);
    t.play(Write(tex));
  });
  assert(!scene.at(0).objects[0].visible);
  assert.equal(scene.at(0.5).objects[0].draw, 0);
  assert.equal(scene.at(1.25).objects[0].draw, 0.75);
  assert.equal(scene.at(3).objects[0].draw, 1);
  assert.equal(scene.at(1.25).objects[0].draw, 0.75);
});

test("matching moves isolated substrings, breaks duplicate ties in source order, and fades other terms", () => {
  const a = Tex("{{2x}} + {{x}} + {{x}} + y", { id: "equation" });
  const b = Tex("x + 2x + x + z", { isolate: ["x", "2x"] });
  const c = Tex("{{x}} = {{5}}");
  const scene = timeline(t => {
    t.play(TransformMatchingTex(a, b));
    t.play(TransformMatchingTex(a, c));
  });
  const at = time => scene.at(time).objects[0];
  const fromX = at(0).model.glyphs.map(g => g.transform[4]);
  const toX = at(1).model.glyphs.map(g => g.transform[4]);
  const halfway = at(0.5).texMorph;
  // 2x travels as a pair. The first standalone x travels to the first x,
  // not the x in 2x or the second standalone x.
  for (const [i, j] of [[0, 2], [1, 3], [3, 0], [5, 5]]) {
    assert.equal(halfway[i].opacity, 1);
    assert.equal(halfway[i].transform[4], (fromX[i] + toX[j]) / 2);
  }
  assert.equal(halfway[7].opacity, 0.5);
  assert.equal(halfway[7].transform[4], fromX[7]);
  assert.equal(halfway[8].opacity, 0.5);
  assert.equal(halfway[8].transform[4], toX[7]);
  assert.equal(at(1).model, b.model);
  assert.equal(at(1.5).texMorph[0].opacity, 1, "second cue starts from b's first x");
  assert.equal(at(2).model, c.model);
  assert.equal(at(2).id, "equation");
  assert.deepEqual(at(0.5).texMorph, halfway);
});
