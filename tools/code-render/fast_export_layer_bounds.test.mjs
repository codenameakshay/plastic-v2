import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { crc32, deflateSync } from "node:zlib";
import { randomFillSync } from "node:crypto";
import { resolveBrowser } from "./capture.mjs";
import { captureAtlasPage } from "./fast-export.mjs";
import { extractFrame, jsx } from "./vdom-decompose.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const W = 320, H = 180;
const abs = (style, children) => jsx("div", { style: { position: "absolute", ...style }, children });
const stage = (...children) => abs({ left: 0, top: 0, width: W, height: H, background: "#fff" }, children);

// Only the first rows are noise: a file of a few hundred KB
function noisyPng(width, height, noisyRows) {
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]), out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length);
    body.copy(out, 4);
    out.writeUInt32BE(crc32(body), body.length + 4);
    return out;
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(width);
  head.writeUInt32BE(height, 4);
  head[8] = 8;
  const rows = randomFillSync(Buffer.alloc((width + 1) * height), 0, (width + 1) * noisyRows);
  for (let y = 0; y < height; y++) rows[y * (width + 1)] = 0;
  return Buffer.concat([Buffer.from("\x89PNG\r\n\x1a\n", "latin1"), chunk("IHDR", head),
    chunk("IDAT", deflateSync(rows, { level: 1 })), chunk("IEND", Buffer.alloc(0))]);
}

async function framesOf(t, bodies, assets = {}) {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-layer-bounds-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const manifest = path.join(dir, "m.json"), outPlan = path.join(dir, "plan.json");
  writeFileSync(manifest, JSON.stringify({
    width: W, height: H, fps: 30, cacheDir: path.join(dir, "cache"), workers: 1, outPlan, segments: [],
    clips: bodies.map((body, i) => ({ id: `c${i}`, source: `export default ({ assets }) => <div style={{ position: "absolute", inset: 0, background: "#fff" }}>${body}</div>;`, assets })),
    jobs: bodies.map((_, i) => ({ timeline_frame: i, clip_idx: i, time_secs: 0 })),
  }));
  const res = spawnSync(process.execPath, [path.join(here, "fast-export.mjs"), "--manifest", manifest], {
    env: { ...process.env, PLASTIC_CHROME: resolveBrowser({ discover: true }).path }, encoding: "utf8", timeout: 150_000,
  });
  const last = JSON.parse(res.stdout.trim().split("\n").at(-1));
  assert.equal(last.ok, true, last.error ?? res.stderr);
  const { frames } = JSON.parse(readFileSync(outPlan, "utf8"));
  return bodies.map((_, i) => {
    assert.equal(frames[i].fallback_png, null);
    return frames[i].layers;
  });
}

// The export measured layers before their pictures were loaded, so these became thin lines. Whether a picture
// is ready depends on the browser's cache: this mix showed it, single scenes with fewer pictures did not.
test("pictures with automatic height keep their height", { timeout: 180_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-auto-height-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const assets = Object.fromEntries(Array.from({ length: 10 }, (_, i) => {
    const pic = { path: path.join(dir, `${i}.png`), width: 1600, height: 1200, is_video: false };
    writeFileSync(pic.path, noisyPng(pic.width, pic.height, 200));
    return [`pic${i}`, pic];
  }));
  const frames = await framesOf(t, Array.from({ length: 4 }, (_, scene) => `{Object.values(assets).map((pic, i) =>
    <img key={i} src={pic.url} style={{ position: "absolute", left: 10 + (i % 8) * 36, top: 10 + Math.floor(i / 8) * 40, width: ${32 - scene / 2}, height: "auto", transform: "rotate(${scene + 1}deg)" }} />)}`), assets);
  const heights = frames.map((layers) => layers.map((layer) => layer.src_rect[3]));
  assert.ok(heights.every((scene) => scene.length === 10 && scene.every((h) => h >= 22)), `heights ${JSON.stringify(heights)}`);
});

// They were cut to the canvas size first, then moved, so an empty edge came into view.
test("a layer larger than the canvas is not cut when it moves", { timeout: 180_000 }, async (t) => {
  const [layers] = await framesOf(t, [`
    <div style={{ position: "absolute", inset: -20, background: "#00f", transform: "translate(6px, 0px)" }} />
    <div style={{ position: "absolute", left: 0, top: 60, width: 900, height: 30, background: "#f00", transform: "translate(-500px, 0px)" }} />`]);
  const widths = layers.map((layer) => layer.src_rect[2]);
  assert.ok(widths.some((w) => w >= W + 40 && w < 900), `widths ${widths}`);
  assert.ok(widths.some((w) => w >= 900), `widths ${widths}`);
});

// inset: 0 was taken for the canvas, whatever the size of the parent, and the clip was dropped.
test("overflow hidden inside a small parent still cuts its children", () => {
  const strip = (transform) => stage(abs({ left: 40, top: 30, width: 100, height: 40, transform },
    abs({ inset: 0, overflow: "hidden" }, abs({ left: 0, top: -40, width: 100, height: 120, background: "#f00" }))));
  const straight = extractFrame(strip("none"), W, H, {});
  assert.deepEqual(straight.layers.map((layer) => layer.clipRect), [[40, 30, 100, 40, 0]]);
  // A rotated box cannot be passed on as a clip rectangle: it has to stay one layer that cuts by itself.
  const turned = extractFrame(strip("rotate(5deg)"), W, H, {});
  assert.deepEqual(turned.layers.map((layer) => layer.vdom.p.style.overflow), ["hidden"]);
});

test("overflow hidden on a canvas that is scaled down cuts at its new edge", () => {
  const frame = (transform) => extractFrame(stage(abs({ inset: 0, overflow: "hidden", transform },
    abs({ left: -50, top: 0, width: 200, height: 60, background: "#f00" }))), W, H, {});
  assert.deepEqual(frame("scale(0.5)").layers[0].clipRect, [80, 45, 160, 90, 0]);
  assert.equal(frame("scale(1.2)").layers[0].clipRect, null);
  assert.equal(frame("none").layers[0].clipRect, null);
});

test("overflow clip edge cases: zero-size, disjoint, borderRadius, negative scale, static/relative wrappers", () => {
  // Zero-size and disjoint clips hide all children instead of emitting w=0 (which disables clipping in WGSL).
  assert.deepEqual(extractFrame(stage(abs({ left: 40, top: 30, width: 0, height: 100, overflow: "hidden" },
    abs({ left: 0, top: 0, width: 100, height: 100, background: "#f00" }))), W, H, {}).layers, []);
  assert.deepEqual(extractFrame(stage(abs({ left: 0, top: 0, width: 50, height: 50, overflow: "hidden" },
    abs({ left: 60, top: 0, width: 40, height: 50, overflow: "hidden" },
      abs({ left: 0, top: 0, width: 40, height: 50, background: "#f00" })))), W, H, {}).layers, []);

  // borderRadius: uniform % on square resolves; non-square %, per-corner, or non-uniform scale stays atomic.
  assert.deepEqual(extractFrame(stage(abs({ left: 40, top: 30, width: 100, height: 100, overflow: "hidden", borderRadius: "50%" },
    abs({ left: 0, top: 0, width: 100, height: 100, background: "#f00" }))), W, H, {}).layers.map((l) => l.clipRect), [[40, 30, 100, 100, 50]]);
  for (const style of [
    { left: 0, top: 0, width: W, height: H, overflow: "hidden", borderRadius: "50%" },
    { left: 40, top: 30, width: 100, height: 100, overflow: "hidden", borderRadius: "20px 0 0 0" },
    { left: 40, top: 30, width: 100, height: 100, overflow: "hidden", borderRadius: 20, transform: "scale(2, 1)" },
  ]) {
    const out = extractFrame(stage(abs(style, abs({ left: 0, top: 0, width: 100, height: 100, background: "#f00" }))), W, H, {});
    assert.equal(out.layers[0].vdom.p.style.overflow, "hidden", JSON.stringify(style));
  }

  // Negative scale (mirrored) and overflow:clip keep axis-aligned clip rects.
  assert.deepEqual(extractFrame(stage(abs({ left: 40, top: 30, width: 100, height: 40, overflow: "hidden", transform: "scaleX(-1)" },
    abs({ left: -20, top: 0, width: 140, height: 40, background: "#f00" }))), W, H, {}).layers.map((l) => l.clipRect), [[40, 30, 100, 40, 0]]);
  assert.deepEqual(extractFrame(stage(abs({ left: 40, top: 30, width: 100, height: 40, overflow: "clip" },
    abs({ left: 0, top: -40, width: 100, height: 120, background: "#f00" }))), W, H, {}).layers.map((l) => l.clipRect), [[40, 30, 100, 40, 0]]);

  // Static/relative wrappers with inset:0 or no containing block do not get bogus clips.
  const staticInset = extractFrame(stage(abs({ width: 100, height: 40 },
    jsx("div", { style: { inset: 0, overflow: "hidden" }, children: abs({ left: 0, top: -40, width: 200, height: 120, background: "#f00" }) }))), W, H, {});
  assert.equal(staticInset.layers[0].clipRect, null);
  const relInset = extractFrame(stage(
    jsx("div", { style: { position: "relative", inset: 0, overflow: "hidden" }, children: abs({ left: 0, top: 0, width: 100, height: 40, background: "#f00" }) })), W, H, {});
  assert.equal(relInset.layers[0].vdom.p.style.overflow, "hidden");
  const staticRoot = extractFrame(
    jsx("div", { style: { width: W, height: H, overflow: "hidden", borderRadius: 40 }, children: abs({ left: 0, top: 0, width: 100, height: 100, background: "#f00" }) }), W, H, {});
  assert.deepEqual(staticRoot.layers.map((l) => l.clipRect), [null]);
});

test("exactCanvas and placedAsIs preserve parent offset, right/bottom offset, and clipPath inset", () => {
  const offsetFull = extractFrame(stage(abs({ left: 40, top: 30, width: 100, height: 100 },
    abs({ width: W, height: H, background: "#f00" }))), W, H, {});
  assert.equal(offsetFull.layers[0].posX, 40);
  assert.equal(offsetFull.layers[0].posY, 30);
  assert.equal(offsetFull.layers[0].fullScreen, false);

  const rightShift = extractFrame(stage(abs({ right: 50, width: W, height: H, background: "#f00", transform: "translate(50px, 0px)" })), W, H, {});
  assert.equal(rightShift.layers[0].fullScreen, false);

  const clipOversized = extractFrame(stage(abs({ left: -40, top: 0, width: 400, height: H, background: "#f00", clipPath: "inset(0 10%)" })), W, H, {});
  assert.equal(clipOversized.layers[0].fullScreen, false);
});

test("captureAtlasPage resets metrics on throw and serializes oversized screenshots", async () => {
  const calls = [];
  const throwingCdp = {
    async send(method, params) {
      calls.push([method, params.width ?? params.clip?.width, params.height ?? params.clip?.height]);
      if (method === "Page.captureScreenshot") throw new Error("shot failed");
      return {};
    },
  };
  let resets = 0;
  await assert.rejects(() => captureAtlasPage(throwingCdp, 500, 300, W, H, () => { resets++; }), /shot failed/);
  assert.deepEqual(calls, [
    ["Emulation.setDeviceMetricsOverride", 500, 300],
    ["Page.captureScreenshot", 500, 300],
    ["Emulation.setDeviceMetricsOverride", W, H],
  ]);
  assert.equal(resets, 1);

  let active = 0, peak = 0;
  const slowCdp = {
    async send(method) {
      if (method === "Page.captureScreenshot") {
        active++;
        peak = Math.max(peak, active);
        await new Promise((r) => setTimeout(r, 15));
        active--;
        return { data: "" };
      }
      return {};
    },
  };
  await Promise.all([
    captureAtlasPage(slowCdp, 500, 300, W, H),
    captureAtlasPage(slowCdp, 600, 400, W, H),
  ]);
  assert.equal(peak, 1);
});

test("an oversized layer gets its own atlas instead of bloating with small siblings", { timeout: 180_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-oversized-pack-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const manifest = path.join(dir, "m.json"), outPlan = path.join(dir, "plan.json");
  writeFileSync(manifest, JSON.stringify({
    width: W, height: H, fps: 30, cacheDir: path.join(dir, "cache"), workers: 1, outPlan, segments: [],
    clips: [{
      id: "c0",
      source: `export default (_i) => <div style={{ position: "absolute", inset: 0 }}>
        <div style={{ position: "absolute", left: 0, top: 0, width: 100, height: 600, background: "#f00", transform: "translateY(-100px)" }} />
        <div style={{ position: "absolute", left: 10, top: 10, width: 200, height: 40, background: "#0f0" }} />
      </div>;`,
      assets: {},
    }],
    jobs: [{ timeline_frame: 0, clip_idx: 0, time_secs: 0 }],
  }));
  const res = spawnSync(process.execPath, [path.join(here, "fast-export.mjs"), "--manifest", manifest], {
    env: { ...process.env, PLASTIC_CHROME: resolveBrowser({ discover: true }).path }, encoding: "utf8", timeout: 150_000,
  });
  const last = JSON.parse(res.stdout.trim().split("\n").at(-1));
  assert.equal(last.ok, true, last.error ?? res.stderr);
  const plan = JSON.parse(readFileSync(outPlan, "utf8"));
  assert.equal(plan.atlases.length, 2);
  const sizes = plan.atlases.map((p) => { const b = readFileSync(p); return [b.readUInt32BE(16), b.readUInt32BE(20)]; });
  assert.ok(sizes.some(([w, h]) => w <= 120 && h >= 600), `oversized atlas bloated: ${JSON.stringify(sizes)}`);
});
