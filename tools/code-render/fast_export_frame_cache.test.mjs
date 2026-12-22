import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, statSync, symlinkSync, truncateSync, unlinkSync, utimesSync, writeFileSync } from "node:fs";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { resolveBrowser } from "./capture.mjs";
import { pruneFrames } from "./fast-export.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));

function runManifest(manifest) {
  const res = spawnSync(process.execPath, [path.join(here, "fast-export.mjs"), "--manifest", manifest], {
    env: { ...process.env, PLASTIC_CHROME: resolveBrowser({ discover: true }).path }, encoding: "utf8", timeout: 150_000,
  });
  const last = JSON.parse(res.stdout.trim().split("\n").at(-1));
  assert.equal(last.ok, true, last.error ?? res.stderr);
  return last;
}

// Graphics that need the whole browser page leave one full-canvas picture per frame in the cache.
// Nothing removed them, so a few exports filled the disk.
test("old full-canvas frames are removed once they pass 4 GiB", { timeout: 180_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-frame-cache-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const frames = path.join(dir, "cache", "fallback");
  mkdirSync(frames, { recursive: true });
  const seed = (name, gigabytes, hoursOld) => {
    const file = path.join(frames, name), used = new Date(Date.now() - hoursOld * 3_600_000);
    writeFileSync(file, "");
    truncateSync(file, gigabytes * 1024 ** 3); // sparse: takes no disk space
    utimesSync(file, used, used);
    return file;
  };
  const inUse = seed("in-use.png", 3, 0.5), recent = seed("recent.png", 0.5, 2), old = seed("old.png", 1, 5);
  const manifest = path.join(dir, "manifest.json");
  writeFileSync(manifest, JSON.stringify({
    width: 64, height: 64, fps: 30, cacheDir: path.join(dir, "cache"), workers: 1, outPlan: path.join(dir, "plan.json"), segments: [],
    // A canvas cannot be split into layers, so this takes the full-page path.
    clips: [{ id: "c0", source: `export default ({ time }) => <canvas width={64} height={64} style={{ background: "#f00" }} />;`, assets: {} }],
    jobs: [{ timeline_frame: 0, clip_idx: 0, time_secs: 0 }],
  }));
  const last = runManifest(manifest);
  assert.equal(last.stats.fallbackChains, 1, "the graphic did not take the full-page path");
  assert.deepEqual([inUse, recent, old].map((file) => existsSync(file)), [true, true, false]);
});

test("pruneFrames ignores a missing folder and accounts only kept bytes", async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-prune-unit-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  await pruneFrames(path.join(dir, "missing-folder"));

  const frames = path.join(dir, "frames");
  mkdirSync(frames, { recursive: true });
  const mk = (name, bytes, hoursOld) => {
    const file = path.join(frames, name), used = new Date(Date.now() - hoursOld * 3_600_000);
    writeFileSync(file, "");
    truncateSync(file, bytes);
    utimesSync(file, used, used);
    return file;
  };
  const a = mk("a.png", 300, 2);
  const b = mk("b.png", 200, 3);
  const c = mk("c.png", 50, 4);
  await pruneFrames(frames, 400, 3_600_000);
  // `a` (300) kept, `b` (200) evicted because 300+200>400, `c` (50) still fits in 350<=400.
  assert.deepEqual([a, b, c].map((file) => existsSync(file)), [true, false, true]);
});

test("warm plan cache refreshes fallback mtimes and rebuilds if pruned", { timeout: 180_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-warm-fallback-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const cacheDir = path.join(dir, "cache");
  const outPlan = path.join(dir, "plan.json");
  const manifest = path.join(dir, "manifest.json");
  writeFileSync(manifest, JSON.stringify({
    width: 64, height: 64, fps: 30, cacheDir, workers: 1, outPlan, segments: [],
    clips: [{ id: "c0", source: `export default ({ time }) => <canvas width={64} height={64} style={{ background: "#0f0" }} />;`, assets: {} }],
    jobs: [{ timeline_frame: 0, clip_idx: 0, time_secs: 0 }],
  }));

  const first = runManifest(manifest);
  assert.equal(first.stats.planCacheHit, false);
  const pngPath = JSON.parse(readFileSync(outPlan, "utf8")).frames["0"].fallback_png;
  assert.ok(pngPath && existsSync(pngPath));

  // Age the cached fallback frame past the 1h prune window, then take a warm plan-cache hit:
  // mtime must refresh so a concurrent export's pruneFrames cannot delete it.
  const stale = new Date(Date.now() - 5 * 3_600_000);
  utimesSync(pngPath, stale, stale);
  const warm = runManifest(manifest);
  assert.equal(warm.stats.planCacheHit, true);
  assert.ok(Date.now() - statSync(pngPath).mtimeMs < 60_000, "warm plan cache hit must refresh fallback mtime");

  // If the fallback PNG was pruned from disk, the warm plan cache must miss and redraw it.
  unlinkSync(pngPath);
  const rebuilt = runManifest(manifest);
  assert.equal(rebuilt.stats.planCacheHit, false, "must not return a plan pointing to a pruned PNG");
  assert.ok(existsSync(pngPath), "missing fallback PNG must be redrawn");
});

// The exporter once compared its own path as text and did nothing when Plastic ran from a linked folder.
test("the exporter runs through a linked folder", async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-linked-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  symlinkSync(here, path.join(dir, "code-render"));
  const manifest = path.join(dir, "manifest.json");
  writeFileSync(manifest, JSON.stringify({ width: 16, height: 16, fps: 30, cacheDir: path.join(dir, "cache"), workers: 1, segments: [], clips: [], jobs: [] }));
  const res = spawnSync(process.execPath, [path.join(dir, "code-render", "fast-export.mjs"), "--manifest", manifest], { encoding: "utf8", timeout: 60_000 });
  assert.equal(JSON.parse(res.stdout.trim().split("\n").at(-1)).ok, true, res.stderr);
});
