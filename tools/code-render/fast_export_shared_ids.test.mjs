import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";
import { resolveBrowser } from "./capture.mjs";
import { extractFrame, jsx } from "./vdom-decompose.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const chrome = resolveBrowser({ discover: true }).path;

// Many frames are drawn on one page. An SVG id such as a clip path repeats there with another shape, and
// url(#id) took the first one: a frame could be cut like a different frame.
test("each frame uses its own clip paths, gradients and symbols", { timeout: 180_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-shared-ids-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const manifest = path.join(dir, "m.json"), outPlan = path.join(dir, "plan.json"), frames = 6;
  // Frame n shows a bar of 10 * (n + 1) pixels, made three ways, in a gray of its own
  const source = `export default ({ frame }) => {
    const w = 10 * (frame + 1), gray = "rgb(" + [0, 0, 0].map(() => 40 + 30 * frame).join(",") + ")";
    return <div style={{ position: "absolute", inset: 0, background: "#fff" }}>
      <svg width={100} height={60} viewBox="0 0 100 60" style={{ position: "absolute", left: 10, top: 10 }}>
        <defs>
          <clipPath id="cut"><rect width={w} height={20} /></clipPath>
          <linearGradient id="paint"><stop offset="0" stopColor={gray} /><stop offset="1" stopColor={gray} /></linearGradient>
          <rect id="shape" width={w} height={20} />
        </defs>
        <rect width={100} height={20} fill={gray} clipPath="url(#cut)" />
        <rect y={20} width={w} height={20} style={{ fill: "url(#paint)" }} />
        <use href="#shape" y={40} fill={gray} />
      </svg></div>;
  };`;
  writeFileSync(manifest, JSON.stringify({
    width: 320, height: 180, fps: 30, cacheDir: path.join(dir, "cache"), workers: 1, outPlan, segments: [],
    clips: [{ id: "c0", source, assets: {} }],
    jobs: Array.from({ length: frames }, (_, i) => ({ timeline_frame: i, clip_idx: 0, time_secs: i / 30 })),
  }));
  const res = spawnSync(process.execPath, [path.join(here, "fast-export.mjs"), "--manifest", manifest], {
    env: { ...process.env, PLASTIC_CHROME: chrome }, encoding: "utf8", timeout: 150_000,
  });
  const last = JSON.parse(res.stdout.trim().split("\n").at(-1));
  assert.equal(last.ok, true, last.error ?? res.stderr);
  const plan = JSON.parse(readFileSync(outPlan, "utf8"));
  const parts = Array.from({ length: frames }, (_, i) => {
    const [layer] = plan.frames[i].layers;
    return { file: plan.atlases[layer.atlas_id], src: layer.src_rect };
  });

  const browser = await chromium.launch({ executablePath: chrome, headless: true });
  t.after(() => browser.close());
  const page = await browser.newPage();
  const drawn = [];
  for (const { file, src } of parts) {
    const url = `data:image/png;base64,${readFileSync(file).toString("base64")}`;
    drawn.push(await page.evaluate(async ({ url, src }) => {
      const img = new Image();
      img.src = url;
      await img.decode();
      const canvas = new OffscreenCanvas(src[2], src[3]), ctx = canvas.getContext("2d");
      ctx.drawImage(img, ...src, 0, 0, src[2], src[3]);
      return [10, 30, 50].map((y) => {
        const row = ctx.getImageData(0, y, src[2], 1).data;
        let width = 0;
        for (let x = 0; x < src[2]; x++) if (row[x * 4 + 3] > 127) width++;
        return [width, row[4 * 3]];
      });
    }, { url, src }));
  }
  assert.deepEqual(drawn, Array.from({ length: frames }, (_, i) => Array(3).fill([10 * (i + 1), 40 + 30 * i])));
});

test("a layer that uses a clip path of another layer is drawn as a whole frame", () => {
  const at = (left, children) => jsx("div", { style: { position: "absolute", left, top: 0, width: 50, height: 50 }, children });
  const cut = jsx("svg", { width: 50, height: 50, children: jsx("clipPath", { id: "cut", children: jsx("rect", { width: 20, height: 50 }) }) });
  const bar = (id) => jsx("svg", { width: 50, height: 50, children: jsx("rect", { width: 50, height: 50, clipPath: `url(#${id})` }) });
  const frame = (...children) => extractFrame(jsx("div", { style: { position: "absolute", left: 0, top: 0, width: 320, height: 180, background: "#fff" }, children }), 320, 180, {});
  assert.equal(frame(at(0, cut), at(60, bar("cut"))).ok, false);
  assert.equal(frame(at(0, cut), at(60, bar("elsewhere"))).ok, true);
  // Trailing spaces, quoted ids with apostrophes, shadowed duplicate ids, and <style> url(#id) all count.
  const barSp = jsx("svg", { width: 50, height: 50, children: jsx("rect", { width: 50, height: 50, clipPath: "url( #cut )" }) });
  assert.equal(frame(at(0, cut), at(60, barSp)).ok, false);
  const cutQ = jsx("svg", { width: 50, height: 50, children: jsx("clipPath", { id: "a'b", children: jsx("rect", { width: 20, height: 50 }) }) });
  const barQ = jsx("svg", { width: 50, height: 50, children: jsx("rect", { width: 50, height: 50, style: { clipPath: 'url("#a\'b")' } }) });
  assert.equal(frame(at(0, cutQ), at(60, barQ)).ok, false);
  const shadowed = jsx("svg", { width: 50, height: 50, children: [jsx("clipPath", { id: "cut", children: jsx("rect", { width: 10, height: 50 }) }), jsx("rect", { width: 50, height: 50, clipPath: "url(#cut)" })] });
  assert.equal(frame(at(0, cut), at(60, shadowed)).ok, false);
  const styleRef = jsx("div", { style: { position: "absolute", left: 60, top: 0, width: 50, height: 50 }, children: [jsx("style", {}, ".x { clip-path: url(#cut); }"), jsx("div", { className: "x" })] });
  assert.equal(frame(at(0, cut), styleRef).ok, false);
  // An undefined id prop must not register the literal id "undefined".
  const undefId = jsx("div", { id: undefined, style: { position: "absolute", left: 0, top: 0, width: 50, height: 50, background: "#000" } });
  const refUndef = jsx("svg", { width: 50, height: 50, style: { position: "absolute", left: 60, top: 0 }, children: jsx("rect", { width: 50, height: 50, clipPath: "url(#undefined)" }) });
  assert.equal(frame(undefId, refUndef).ok, true);
});

test("ownIds handles root text, special-char ids, duplicate ids, nested svgs and <style> rules", { timeout: 180_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-shared-ids-edge-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const runClip = (name, source, frames = 1) => {
    const manifest = path.join(dir, `${name}.json`), outPlan = path.join(dir, `${name}-plan.json`);
    writeFileSync(manifest, JSON.stringify({
      width: 320, height: 180, fps: 30, cacheDir: path.join(dir, `${name}-cache`), workers: 1, outPlan, segments: [],
      clips: [{ id: "c0", source, assets: {} }],
      jobs: Array.from({ length: frames }, (_, i) => ({ timeline_frame: i, clip_idx: 0, time_secs: i / 30 })),
    }));
    const res = spawnSync(process.execPath, [path.join(here, "fast-export.mjs"), "--manifest", manifest], {
      env: { ...process.env, PLASTIC_CHROME: chrome }, encoding: "utf8", timeout: 150_000,
    });
    const last = JSON.parse(res.stdout.trim().split("\n").at(-1));
    assert.equal(last.ok, true, last.error ?? res.stderr);
    return JSON.parse(readFileSync(outPlan, "utf8"));
  };

  // A bare text root returns a Text node from buildDom, which has no querySelectorAll.
  const textPlan = runClip("text-root", `export default (_i) => "hello";`, 1);
  assert.equal(textPlan.frames[0].layers.length, 1);

  // Across 3 frames on one page: special-char id ("a'b"), trailing space ("url( #sp )"), duplicate id in one
  // layer (first wins), and <style> #box + url(#stcut) each keep their own frame's dimensions/color.
  const frames = 3;
  const plan = runClip("edge-ids", `export default ({ frame }) => {
    const w = 15 * (frame + 1), c = "rgb(" + [0, 0, 0].map(() => 60 + 40 * frame).join(",") + ")";
    return <div style={{ position: "absolute", inset: 0, background: "#fff" }}>
      <div style={{ position: "absolute", left: 10, top: 10, width: 100, height: 100 }}>
        <style>{\`#box { fill: \${c}; clip-path: url(#stcut); }\`}</style>
        <svg width={100} height={100} viewBox="0 0 100 100">
          <defs>
            <clipPath id="a'b"><rect width={w} height={20} /></clipPath>
            <clipPath id="sp"><rect width={w} height={20} /></clipPath>
            <clipPath id="dup"><rect y={40} width={w} height={20} /></clipPath>
            <clipPath id="dup"><rect y={40} width={100} height={20} /></clipPath>
            <clipPath id="stcut"><rect y={60} width={w} height={20} /></clipPath>
            <pattern id="pat" width={10} height={10} patternUnits="userSpaceOnUse"><rect width={10} height={10} fill={c} /></pattern>
            <mask id="msk"><rect y={80} width={w} height={20} fill="#fff" /></mask>
          </defs>
          <rect width={100} height={20} fill={c} style={{ clipPath: 'url("#a\\'b")' }} />
          <svg y={20} width={100} height={20}><rect width={100} height={20} fill={c} clipPath="url( #sp )" /></svg>
          <rect y={40} width={100} height={20} fill={c} clipPath="url(#dup)" />
          <rect id="box" y={60} width={100} height={20} />
          <rect y={80} width={100} height={20} fill="url(#pat)" mask="url(#msk)" />
        </svg>
      </div>
    </div>;
  };`, frames);

  const browser = await chromium.launch({ executablePath: chrome, headless: true });
  t.after(() => browser.close());
  const page = await browser.newPage();
  const drawn = [];
  for (let i = 0; i < frames; i++) {
    const [layer] = plan.frames[i].layers;
    const url = `data:image/png;base64,${readFileSync(plan.atlases[layer.atlas_id]).toString("base64")}`;
    drawn.push(await page.evaluate(async ({ url, src }) => {
      const img = new Image();
      img.src = url;
      await img.decode();
      const canvas = new OffscreenCanvas(src[2], src[3]), ctx = canvas.getContext("2d");
      ctx.drawImage(img, ...src, 0, 0, src[2], src[3]);
      return [10, 30, 50, 70, 90].map((y) => {
        const row = ctx.getImageData(0, y, src[2], 1).data;
        let width = 0;
        for (let x = 0; x < src[2]; x++) if (row[x * 4 + 3] > 127) width++;
        return [width, row[4 * 3]];
      });
    }, { url, src: layer.src_rect }));
  }
  assert.deepEqual(drawn, Array.from({ length: frames }, (_, i) => Array(5).fill([15 * (i + 1), 60 + 40 * i])));
});
