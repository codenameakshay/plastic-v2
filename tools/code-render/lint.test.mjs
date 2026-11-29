import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { parse } from "@babel/parser";
import { lint } from "./lint.mjs";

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
