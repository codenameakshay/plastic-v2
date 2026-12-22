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

function fastExport(dir, name, source) {
  const manifest = path.join(dir, `${name}.json`), outPlan = path.join(dir, `${name}-plan.json`);
  writeFileSync(manifest, JSON.stringify({
    width: 320, height: 180, fps: 30, cacheDir: path.join(dir, `${name}-cache`), workers: 1, outPlan, segments: [],
    clips: [{ id: "c0", source, assets: {} }],
    jobs: [{ timeline_frame: 0, clip_idx: 0, time_secs: 0 }],
  }));
  const res = spawnSync(process.execPath, [path.join(here, "fast-export.mjs"), "--manifest", manifest], {
    env: { ...process.env, PLASTIC_CHROME: resolveBrowser({ discover: true }).path }, encoding: "utf8", timeout: 150_000,
  });
  const last = JSON.parse(res.stdout.trim().split("\n").at(-1));
  assert.equal(last.ok, true, last.error ?? res.stderr);
  const plan = JSON.parse(readFileSync(outPlan, "utf8"));
  return plan.atlases.map((atlas) => readFileSync(atlas.path ?? atlas));
}

// SVG has no strokeWidth or textAnchor attribute, so passing React's names through drew 1 px lines
// and left-aligned text in the export while the preview was right.
test("camelCase SVG props draw the same as the same CSS", { timeout: 180_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-svg-attrs-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const graphic = (line, text) => `export default ({ width }) => <svg viewBox="0 0 160 90" width={320} height={180} style={{ position: "absolute", left: 0, top: 0 }}>
  <line x1={20} y1={30} x2={140} y2={30} stroke="#fff" ${line} />
  <text x={80} y={70} fill="#fff" fontFamily="Inter" ${text}>Middle</text>
</svg>;`;
  const attributes = fastExport(dir, "attributes", graphic(`strokeWidth={16} strokeLinecap="round"`, `textAnchor="middle" fontSize={20}`));
  const styles = fastExport(dir, "styles", graphic(`style={{ strokeWidth: 16, strokeLinecap: "round" }}`, `style={{ textAnchor: "middle", fontSize: 20 }}`));
  assert.equal(attributes.length, styles.length);
  assert.ok(attributes.every((atlas, i) => atlas.equals(styles[i])), "the attribute form draws a different picture");
});
