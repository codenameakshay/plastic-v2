import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { resolveBrowser } from "./capture.mjs";
import { extractFrame, jsx, VIDEO_PREFIX } from "./vdom-decompose.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));

function fastExport(dir, name, source, assets) {
  const manifest = path.join(dir, `${name}.json`), outPlan = path.join(dir, `${name}-plan.json`);
  writeFileSync(manifest, JSON.stringify({
    width: 320, height: 180, fps: 30, cacheDir: path.join(dir, `${name}-cache`), workers: 1, outPlan, segments: [],
    clips: [{ id: "c0", source, assets }],
    jobs: [{ timeline_frame: 0, clip_idx: 0, time_secs: 0 }],
  }));
  const res = spawnSync(process.execPath, [path.join(here, "fast-export.mjs"), "--manifest", manifest], {
    env: { ...process.env, PLASTIC_CHROME: resolveBrowser({ discover: true }).path }, encoding: "utf8", timeout: 150_000,
  });
  const last = JSON.parse(res.stdout.trim().split("\n").at(-1));
  assert.equal(last.ok, true, last.error ?? res.stderr);
  return JSON.parse(readFileSync(outPlan, "utf8")).atlases.map((atlas) => readFileSync(atlas.path ?? atlas));
}

// The preview drew a picture set as a CSS background. The export left the placeholder in the style,
// so only the background colour was drawn.
test("a picture in a style exports like the same picture in <img>", { timeout: 180_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-style-images-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const png = path.join(dir, "red.png");
  writeFileSync(png, Buffer.from(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==", "base64"));
  const bluePng = path.join(dir, "blue.png");
  writeFileSync(bluePng, Buffer.from(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPj/HwADBwIAMCbHYQAAAABJRU5ErkJggg==", "base64"));
  const assets = {
    pic: { path: png, width: 1, height: 1, is_video: false },
    "photo (1)": { path: png, width: 1, height: 1, is_video: false },
    "bob's": { path: png, width: 1, height: 1, is_video: false },
    blue: { path: bluePng, width: 1, height: 1, is_video: false },
  };
  const box = `position: "absolute", left: 40, top: 30, width: 200, height: 100`;
  const graphic = (body) => `export default ({ assets }) => <div style={{ position: "absolute", inset: 0 }}>${body}</div>;`;
  const image = fastExport(dir, "image", graphic(`<img src={assets.pic.url} style={{ ${box} }} />`), assets);
  for (const [name, style] of Object.entries({
    longhand: "backgroundColor: \"#0000ff\", backgroundImage: `url(${assets.pic.url})`, backgroundSize: \"100% 100%\"",
    quoted: "background: `#0000ff url(\"${assets.pic.url}\") 0 0 / 100% 100%`",
    parensQuoted: "backgroundColor: \"#0000ff\", backgroundImage: `url(\"${assets[\"photo (1)\"].url}\")`, backgroundSize: \"100% 100%\"",
    parensUnquoted: "backgroundColor: \"#0000ff\", backgroundImage: `url(${assets[\"photo (1)\"].url})`, backgroundSize: \"100% 100%\"",
    apostrophe: "backgroundColor: \"#0000ff\", backgroundImage: `url(\"${assets[\"bob's\"].url}\")`, backgroundSize: \"100% 100%\"",
    multiple: "backgroundColor: \"#0000ff\", backgroundImage: `url(${assets[\"photo (1)\"].url}), url(${assets.blue.url})`, backgroundSize: \"100% 100%\"",
    mask: "backgroundColor: \"#ff0000\", maskImage: `url(\"${assets[\"photo (1)\"].url}\")`, maskSize: \"100% 100%\"",
  })) {
    const styled = fastExport(dir, name, graphic(`<div style={{ ${box}, ${style} }} />`), assets);
    assert.equal(styled.length, image.length);
    assert.ok(styled.every((atlas, i) => atlas.equals(image[i])), `${name}: the background picture is missing`);
  }
});

test("a video frame in a style or SVG image goes to the full-frame path", () => {
  const assets = { clip: { url: VIDEO_PREFIX + "clip", width: 320, height: 180, kind: "video" } };
  const tree = jsx("div", { style: { position: "absolute", inset: 0 }, children:
    jsx("div", { style: { position: "absolute", left: 0, top: 0, width: 320, height: 180, backgroundImage: `url(${assets.clip.url})` } }) });
  assert.equal(extractFrame(tree, 320, 180, assets).ok, false);
  const svgTree = jsx("div", { style: { position: "absolute", inset: 0 }, children:
    jsx("svg", { width: 320, height: 180, children: jsx("image", { href: assets.clip.url, width: 320, height: 180 }) }) });
  assert.equal(extractFrame(svgTree, 320, 180, assets).ok, false);
});
