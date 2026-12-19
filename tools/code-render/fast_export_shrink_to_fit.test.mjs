import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { resolveBrowser } from "./capture.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const W = 1280, H = 720;

// Fast-export one frame of `source` and return the [w, h] of its single non-full-screen layer.
async function labelSlot(t, source) {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-shrink-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const manifest = path.join(dir, "manifest.json");
  const outPlan = path.join(dir, "plan.json");
  writeFileSync(manifest, JSON.stringify({
    width: W, height: H, fps: 30, cacheDir: path.join(dir, "cache"), workers: 1, outPlan, segments: [],
    clips: [{ id: "c0", source, assets: {} }],
    jobs: [{ timeline_frame: 0, clip_idx: 0, time_secs: 0 }],
  }));
  const res = spawnSync(process.execPath, [path.join(here, "fast-export.mjs"), "--manifest", manifest], {
    env: { ...process.env, PLASTIC_CHROME: resolveBrowser({ discover: true }).path }, encoding: "utf8", timeout: 150_000,
  });
  const last = JSON.parse(res.stdout.trim().split("\n").at(-1));
  assert.equal(last.ok, true, last.error ?? res.stderr);
  const plan = JSON.parse(readFileSync(outPlan, "utf8"));
  const slots = Object.values(plan.frames).flatMap((f) => f.layers)
    .map((l) => l.src_rect.slice(2))
    .filter(([w, h]) => !(w === W && h === H));
  assert.equal(slots.length, 1, `expected one label layer, got ${JSON.stringify(slots)}`);
  return slots[0];
}

const bg = `<div style={{ position: "absolute", inset: 0, background: "#000" }} />`;

// An absolute label with only left/top is shrink-to-fit: one line, as in Chrome and plastic look.
// The atlas used to measure it in a max-content wrapper, which an absolute child leaves 0 px wide,
// so it wrapped at min-content, one word per line.
test("absolute auto-width text keeps its one-line width", { timeout: 180_000 }, async (t) => {
  const [w, h] = await labelSlot(t, `export default ({ width }) => <div style={{ position: "absolute", inset: 0 }}>${bg}
  <div style={{ position: "absolute", left: 32, top: 18, fontSize: 28, color: "#fff", fontFamily: "Inter" }}>Prompt 3 · network bytes (−50% goal)</div>
</div>;`);
  assert.ok(w > 300, `label slot is ${w} px wide; it wrapped`);
  assert.ok(h < 60, `label slot is ${h} px tall; it wrapped`);
});

// The same for an auto-width flex row: its text child keeps its own <br/> line breaks only.
test("auto-width flex row keeps its text on its own lines", { timeout: 180_000 }, async (t) => {
  const [w, h] = await labelSlot(t, `export default ({ width }) => <div style={{ position: "absolute", inset: 0 }}>${bg}
  <div style={{ position: "absolute", left: 100, top: 300, display: "flex", alignItems: "center", gap: 16, color: "#fff", fontFamily: "Inter" }}>
    <span style={{ fontSize: 60, lineHeight: 1 }}>7</span>
    <span style={{ fontSize: 30, lineHeight: 1.2 }}>places V2 did worse<br />than V1</span>
  </div>
</div>;`);
  assert.ok(w > 250, `row slot is ${w} px wide; its text wrapped`);
  assert.ok(h < 100, `row slot is ${h} px tall; its text wrapped`);
});

// Shrink-to-fit still caps at the space the containing block leaves: a long label near the right
// edge wraps inside the canvas instead of running off it (the slot adds a few px of bleed padding).
test("absolute auto-width text still wraps at the canvas edge", { timeout: 180_000 }, async (t) => {
  const [w, h] = await labelSlot(t, `export default ({ width }) => <div style={{ position: "absolute", inset: 0 }}>${bg}
  <div style={{ position: "absolute", left: ${W - 400}, top: 40, fontSize: 28, color: "#fff", fontFamily: "Inter" }}>a long label that cannot fit in the four hundred pixels left before the edge</div>
</div>;`);
  assert.ok(w <= 410, `label slot is ${w} px wide; it ran past the canvas edge`);
  assert.ok(h > 60, `label slot is ${h} px tall; it should wrap`);
});
