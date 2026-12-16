import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { inflateSync } from "node:zlib";
import { resolveBrowser } from "./capture.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));

// RGBA pixels of an 8-bit RGBA PNG.
function rgba(bytes) {
  let at = 8, width = 0, height = 0;
  const idat = [];
  while (at < bytes.length) {
    const length = bytes.readUInt32BE(at), kind = bytes.toString("latin1", at + 4, at + 8);
    const body = bytes.subarray(at + 8, at + 8 + length);
    if (kind === "IHDR") [width, height] = [body.readUInt32BE(0), body.readUInt32BE(4)];
    if (kind === "IDAT") idat.push(body);
    at += 12 + length;
  }
  const raw = inflateSync(Buffer.concat(idat)), stride = width * 4, out = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)], row = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    for (let x = 0; x < stride; x++) {
      const a = x >= 4 ? out[y * stride + x - 4] : 0, b = y ? out[(y - 1) * stride + x] : 0, c = x >= 4 && y ? out[(y - 1) * stride + x - 4] : 0;
      const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
      out[y * stride + x] = (row[x] + [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][filter]) & 255;
    }
  }
  return { width, height, px: out };
}

// Run fast-export on one frame of `source` with its cache in `dir`; return the plan.
function exportPlan(dir, source) {
  const manifest = path.join(dir, "manifest.json");
  const outPlan = path.join(dir, "plan.json");
  writeFileSync(manifest, JSON.stringify({
    width: 640, height: 360, fps: 30, cacheDir: path.join(dir, "cache"), workers: 1, outPlan, segments: [],
    clips: [{ id: "c0", source, assets: {} }],
    jobs: [{ timeline_frame: 0, clip_idx: 0, time_secs: 0 }],
  }));
  const res = spawnSync(process.execPath, [path.join(here, "fast-export.mjs"), "--manifest", manifest], {
    env: { ...process.env, PLASTIC_CHROME: resolveBrowser({ discover: true }).path }, encoding: "utf8", timeout: 150_000,
  });
  const last = JSON.parse(res.stdout.trim().split("\n").at(-1));
  assert.equal(last.ok, true, last.error ?? res.stderr);
  return JSON.parse(readFileSync(outPlan, "utf8"));
}

// An overflow:hidden box widened by padding plus a negative margin paints past its border box.
// That ink must stay in its own atlas slot, not leak into the slot packed below it (a sliver of
// the red box drawn above the white bar).
test("atlas items never paint into the slot below", { timeout: 180_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-atlas-bleed-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const source = `export default ({ width }) => <div style={{ position: "absolute", inset: 0, background: "#000" }}>
  <div style={{ position: "absolute", left: 20, top: 20, width: 400, height: 40 }}>
    <div style={{ height: 40, overflow: "hidden", paddingBottom: 20, marginBottom: -20 }}>
      <div style={{ height: 60, background: "#f00" }} />
    </div>
  </div>
  <div style={{ position: "absolute", left: 20, top: 200, width: 400, height: 40, background: "#fff" }} />
</div>;`;
  const plan = exportPlan(dir, source);
  const layers = Object.values(plan.frames).flatMap((f) => f.layers);
  // The white bar is the layer whose atlas slot is (almost) all white.
  let checked = 0;
  for (const layer of layers) {
    const atlas = rgba(readFileSync(plan.atlases[layer.atlas_id]));
    const [sx, sy, sw, sh] = layer.src_rect;
    let white = 0, red = 0;
    for (let y = sy; y < sy + sh; y++) {
      for (let x = sx; x < sx + sw; x++) {
        const i = (y * atlas.width + x) * 4;
        if (atlas.px[i + 3] < 128) continue;
        if (atlas.px[i] > 200 && atlas.px[i + 1] > 200) white++;
        else if (atlas.px[i] > 200 && atlas.px[i + 1] < 60) red++;
      }
    }
    if (white > 0) {
      checked++;
      assert.equal(red, 0, `the white bar's slot holds ${red} red pixels from the slot above`);
    }
  }
  assert.equal(checked, 1, "expected one white bar layer");
});

// Export resume reuses an encoded segment when its frames' state_hash match. A redrawn atlas (new
// pixels, new content-hash file name) must change state_hash, or a resumed export keeps old pixels.
test("state_hash changes when a layer's atlas is redrawn", { timeout: 180_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-atlas-state-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const source = `export default ({ width }) => <div style={{ position: "absolute", left: 20, top: 20, width: 100, height: 40, background: "#fff" }} />;`;
  const first = exportPlan(dir, source);
  // Stand in for a redraw: point the cached batch at a renamed copy of its atlas, drop cached plans.
  const atlases = path.join(dir, "cache", "atlases");
  for (const name of readdirSync(atlases).filter((n) => n.endsWith(".batch.json"))) {
    const meta = JSON.parse(readFileSync(path.join(atlases, name), "utf8"));
    for (const pg of meta.pages) {
      copyFileSync(path.join(atlases, pg.file), path.join(atlases, "redrawn-" + pg.file));
      pg.file = "redrawn-" + pg.file;
    }
    writeFileSync(path.join(atlases, name), JSON.stringify(meta));
  }
  rmSync(path.join(dir, "cache", "plans"), { recursive: true });
  const second = exportPlan(dir, source);
  assert.match(second.atlases[0], /redrawn-/);
  assert.notEqual(second.frames[0].state_hash, first.frames[0].state_hash);
});
