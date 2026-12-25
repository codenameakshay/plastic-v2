import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { parse } from "@babel/parser";
import { analyze, lint } from "./lint.mjs";

test("motion imports expose only the kit API", () => {
  assert.deepEqual(lint(`import { Scene, timeline, Circle, Create } from "plastic/motion";
    export default function Graphic({ time, width, height }) {
      const scene = timeline(t => t.play(Create(Circle()), 1));
      return <Scene scene={scene} time={time} width={width} height={height} />;
    }`), []);
  const barrel = parse(readFileSync(new URL("./motion/index.jsx", import.meta.url), "utf8"), { sourceType: "module" });
  const exports = barrel.program.body.flatMap(stmt => stmt.specifiers.map(s => s.exported.name));
  const graphic = "export default function Graphic(_) { return <svg/>; }";
  assert.deepEqual(lint(`import { ${exports.join(", ")} } from "plastic/motion"; ${graphic}`), []);
  for (const declaration of [
    'import * as Motion from "plastic/motion";',
    'import Motion from "plastic/motion";',
    'import { arrowHead } from "plastic/motion";',
    'import { type Unknown } from "plastic/motion";',
    'import "plastic/motion";',
  ]) {
    const findings = lint(`${declaration} ${graphic}`);
    const finding = findings.find(s => s.includes("[unsupported-motion-api]"));
    assert(finding, JSON.stringify(findings));
    const [, allowed] = finding.match(/only (.+) can be imported/);
    assert.deepEqual(allowed.split(", ").sort(), exports.toSorted());
  }
  assert(lint(`import { ShapeSvg } from "plastic/motion/scene.jsx"; export default function Graphic(_) { return <svg/>; }`)
    .some(s => s.includes("[unsupported-import]")));
});

test("lint accepts fresh per-frame objects and SVG namespaces", () => {
  assert.deepEqual(lint(`export default function Graphic({time}) {
    const points = new Float32Array(3); points[0] = time;
    const style = {}; Object.assign(style, {opacity: time});
    return <svg xmlns="http://www.w3.org/2000/svg"><path style={style} /></svg>;
  }`), []);
  assert(lint(`export default function Graphic({assets}) { assets.x = 1; return <div/>; }`).some((s) => s.includes("persistent-state")));
  assert(lint(`export default function Graphic({assets}) { const points = {}; [assets].forEach(points => {points.x = 1}); return <div/>; }`).some((s) => s.includes("persistent-state")));
});

test("lint accepts writes to a list built in this frame", () => {
  const graphic = (list) => `export default function Graphic({time, assets}) { const list = ${list}; list[0] = time; return <div>{list[0]}</div>; }`;
  for (const list of ["new Array(3).fill(0)", "new Float32Array(3).fill(0)", "[1, 2].fill(0)", "Array.from({length: 3}, () => 0)", "Float32Array.from([1, 2])"]) {
    assert.deepEqual(lint(graphic(list)), [], list);
  }
  for (const list of ["assets.list", "assets.list.fill(0)", "assets.from(1)", "({ fill: () => assets }).fill(0)"]) {
    assert(lint(graphic(list)).some((s) => s.includes("persistent-state")), list);
  }
  for (const src of [
    `export default function Graphic({assets}) { const FakeArray = { from: () => assets }; const list = FakeArray.from(0); list.x = 1; return <div/>; }`,
    `export default function Graphic({assets}) { const Array = { from: () => assets }; const list = Array.from(0); list.x = 1; return <div/>; }`,
    `export default function Graphic({assets}) { class Box { fill() { return assets; } } const list = new Box().fill(0); list.x = 1; return <div/>; }`,
  ]) {
    assert(lint(src).some((s) => s.includes("persistent-state")), src);
  }
});

test("lint distinguishes erased types and local data from runtime APIs", () => {
  assert.deepEqual(lint(`import type { CSSProperties } from "react";
    export default function Graphic(_input) {
      const clock = { Clock: 1, randInt: () => 2 };
      const style: CSSProperties = { opacity: clock.randInt() / clock.Clock };
      return <div style={style}/>;
    }`), []);
  assert(lint(`import * as THREE from "three"; export default function Graphic(_input){ const clock = new THREE.Clock(); return <div/>; }`).some((s) => s.includes("blocked-constructor")));
});

test("lint allows URLs displayed as text but rejects external image sources", () => {
  assert.deepEqual(lint(`export default function Graphic(_input){const label = "https://example.com"; return <div title={label}>{label}</div>;}`), []);
  assert(lint(`export default function Graphic(_input){return <img src="https://example.com/image.png"/>;}`).some((s) => s.includes("external-asset")));
  assert(lint(`export default function Graphic(_input){const image="https://example.com/image.png"; return <img src={image}/>;}`).some((s) => s.includes("external-asset")));
});

test("frame and fps are draw inputs like time", () => {
  const body = "return <div style={{ width, height, opacity: frame < 10 ? 0 : fps / 100 }} />;";
  const source = (names) => `export default function Graphic({ ${names} }) { ${body} }`;
  const draw = (names) => analyze(source(names), { proveDrawInputs: true });
  assert.deepEqual(draw("frame, fps, width, height"), { findings: [], timeInvariant: false, drawInputsComparable: true });
  // Reading only fps and size never varies with time, so the comparison proof still needs a time-like input.
  assert.equal(draw("fps, width, height").drawInputsComparable, false);
  assert.equal(draw("frame, fps, width, height, extra").drawInputsComparable, false);
});
