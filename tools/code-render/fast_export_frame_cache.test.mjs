import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, truncateSync, utimesSync, writeFileSync } from "node:fs";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { resolveBrowser } from "./capture.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));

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
  const res = spawnSync(process.execPath, [path.join(here, "fast-export.mjs"), "--manifest", manifest], {
    env: { ...process.env, PLASTIC_CHROME: resolveBrowser({ discover: true }).path }, encoding: "utf8", timeout: 150_000,
  });
  const last = JSON.parse(res.stdout.trim().split("\n").at(-1));
  assert.equal(last.ok, true, last.error ?? res.stderr);
  assert.equal(last.stats.fallbackChains, 1, "the graphic did not take the full-page path");
  assert.deepEqual([inUse, recent, old].map((file) => existsSync(file)), [true, true, false]);
});
