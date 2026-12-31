import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { resolveBrowser } from "./capture.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const ttf = ["/System/Library/Fonts/Supplemental/Courier New.ttf", "/System/Library/Fonts/Supplemental/Georgia.ttf"]
  .find((f) => existsSync(f));

// A font from `plastic fonts install` draws in the fast export as it does in render.mjs, and
// installing one does not reuse atlases cached before it was there.
test("fast export draws installed user fonts", { timeout: 180_000, skip: !ttf && "no TrueType font to install" }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-fast-fonts-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const home = path.join(dir, "home");
  mkdirSync(path.join(home, "Library", "Fonts"), { recursive: true });
  const chrome = resolveBrowser({ discover: true }).path;
  const source = `export default ({ width }) => <div style={{ position: "absolute", inset: 0, background: "#000" }}>
  <div style={{ position: "absolute", left: 20, top: 20, fontFamily: "Zzplastictest, sans-serif", fontSize: 64, color: "#fff" }}>Hamburgefonstiv</div>
</div>;`;
  const atlases = (run, cache = "cache", args = []) => {
    const manifest = path.join(dir, `manifest-${run}.json`);
    const outPlan = path.join(dir, `plan-${run}.json`);
    writeFileSync(manifest, JSON.stringify({
      width: 640, height: 360, fps: 30, cacheDir: path.join(dir, cache), workers: 1, outPlan, segments: [],
      clips: [{ id: "c0", source, assets: {} }],
      jobs: [{ timeline_frame: 0, clip_idx: 0, time_secs: 0 }],
    }));
    const res = spawnSync(process.execPath, [...args, path.join(here, "fast-export.mjs"), "--manifest", manifest], {
      env: { ...process.env, HOME: home, PLASTIC_CHROME: chrome }, encoding: "utf8", timeout: 120_000,
    });
    const last = JSON.parse(res.stdout.trim().split("\n").at(-1));
    assert.equal(last.ok, true, last.error ?? res.stderr);
    const plan = JSON.parse(readFileSync(outPlan, "utf8"));
    assert.ok(plan.atlases.length > 0, "the text should be drawn into an atlas");
    return Buffer.concat(plan.atlases.map((a) => readFileSync(a)));
  };
  const without = atlases("without");
  copyFileSync(ttf, path.join(home, "Library", "Fonts", "plastic-Zzplastictest-400.ttf"));
  const withFont = atlases("with");
  assert.notDeepEqual(withFont, without, "the installed font did not change the drawn text");
  const slow = atlases("slow", "cache-slow", ["--import", path.join(here, "slow_fonts_hook.test.mjs")]);
  assert.deepEqual(slow, withFont, "a frame was drawn before its font arrived");
});
