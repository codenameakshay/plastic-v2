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

function fastExport(dir, name, source, assets = {}) {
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
  const plan = JSON.parse(readFileSync(outPlan, "utf8"));
  return { plan, atlases: plan.atlases.map((atlas) => readFileSync(atlas.path ?? atlas)) };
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
  const attributes = fastExport(dir, "attributes", graphic(`strokeWidth={16} strokeLinecap="round"`, `textAnchor="middle" fontSize={20}`)).atlases;
  const styles = fastExport(dir, "styles", graphic(`style={{ strokeWidth: 16, strokeLinecap: "round" }}`, `style={{ textAnchor: "middle", fontSize: 20 }}`)).atlases;
  assert.equal(attributes.length, styles.length);
  assert.ok(attributes.every((atlas, i) => atlas.equals(styles[i])), "the attribute form draws a different picture");
});

test("SVG href, xlinkHref precedence and bound image assets match React", { timeout: 180_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-svg-xlink-"));
  t.after(() => rm(dir, { recursive: true, force: true }));

  // 1x1 red PNG as a bound image asset for SVG <image href / xlinkHref>.
  const redPng = path.join(dir, "red.png");
  writeFileSync(redPng, Buffer.from(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==",
    "base64",
  ));
  const assets = { pic: { path: redPng, width: 1, height: 1, is_video: false } };

  const useGraphic = (useProps) => `export default ({ width }) => <svg viewBox="0 0 160 90" width={320} height={180} style={{ position: "absolute", left: 0, top: 0 }}>
  <defs>
    <rect id="good" x={20} y={20} width={60} height={50} fill="#00ff00" />
    <rect id="bad" x={20} y={20} width={60} height={50} fill="#ff0000" />
  </defs>
  <use ${useProps} />
</svg>;`;
  const hrefOnly = fastExport(dir, "href-only", useGraphic(`href="#good"`)).atlases;
  const xlinkOnly = fastExport(dir, "xlink-only", useGraphic(`xlinkHref="#good"`)).atlases;
  const bothPrecedence = fastExport(dir, "both-prec", useGraphic(`href="#good" xlinkHref="#bad"`)).atlases;
  assert.ok(xlinkOnly.every((a, i) => a.equals(hrefOnly[i])), "xlinkHref alone must draw #good");
  assert.ok(bothPrecedence.every((a, i) => a.equals(hrefOnly[i])), "href must take precedence over xlinkHref");

  const imgGraphic = (attr) => `export default ({ assets }) => <svg viewBox="0 0 160 90" width={320} height={180} style={{ position: "absolute", left: 0, top: 0 }}>
  <image ${attr}={assets.pic.url} x={10} y={10} width={80} height={60} preserveAspectRatio="none" />
</svg>;`;
  const imgHref = fastExport(dir, "img-href", imgGraphic("href"), assets).atlases;
  const imgXlink = fastExport(dir, "img-xlink", imgGraphic("xlinkHref"), assets).atlases;
  const emptySvg = fastExport(dir, "img-empty", `export default ({ width }) => <svg viewBox="0 0 160 90" width={320} height={180} style={{ position: "absolute", left: 0, top: 0 }} />;`).atlases;
  assert.ok(imgHref.length > 0 && !imgHref[0].equals(emptySvg[0] ?? Buffer.alloc(0)), "SVG <image href={asset}> must draw the bound image");
  assert.ok(imgXlink.every((a, i) => a.equals(imgHref[i])), "SVG <image xlinkHref={asset}> must match href");

  // HTML inside <foreignObject> routes cleanly and paints its HTML content.
  const fo = fastExport(dir, "foreign-obj", `export default ({ width }) => <svg viewBox="0 0 320 180" width={320} height={180} style={{ position: "absolute", left: 0, top: 0 }}>
  <foreignObject x={10} y={10} width={120} height={60}><div style={{ width: 120, height: 60, background: "#00f" }} /></foreignObject>
</svg>;`);
  assert.ok(fo.plan.frames["0"]?.fallback_png, "foreignObject renders via fallback");
});

// Labels outside an overflow: visible chart were cut off at its box, and a percent-sized SVG fell back to 300x150.
test("an SVG keeps what it draws outside its box and fills a percent size", { timeout: 180_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-svg-overflow-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const page = (svg) => `export default ({ width, height }) => <div style={{ position: "relative", width, height, background: "#000", overflow: "hidden" }}>${svg}</div>;`;
  const slots = ({ plan }) => Object.values(plan.frames).flatMap((frame) => frame.layers).map((layer) => layer.src_rect.slice(2));
  const [[chartW, chartH]] = slots(fastExport(dir, "overflow", page(`<div style={{ position: "absolute", left: 100, top: 40, width: 80, height: 60 }}>
    <svg width={80} height={60} style={{ display: "block", overflow: "visible" }}><rect width={80} height={60} fill="#fff" /><circle cx={40} cy={90} r={10} fill="#f00" /><circle cx={-60} cy={30} r={10} fill="#0f0" /></svg></div>`)));
  assert.ok(chartW >= 80 + 70 && chartW < 170, `width ${chartW} holds the green dot 70 px to the left`);
  assert.ok(chartH >= 60 + 40 && chartH < 120, `height ${chartH} holds the red dot 40 px below`);
  const [[fillW, fillH]] = slots(fastExport(dir, "percent", page(`<div style={{ position: "absolute", left: 60, top: 10, width: 160, height: 150, transform: "scale(1.01)" }}><div style={{ position: "absolute", inset: 0 }}>
    <svg width="100%" height="100%" viewBox="0 0 10 10" style={{ display: "block" }}><rect width={10} height={10} fill="#fff" /></svg></div></div>`)));
  assert.ok(Math.abs(fillW - 160) < 14 && Math.abs(fillH - 150) < 14, `fills its parent, got ${fillW}x${fillH}`);
});

test("SVG overflow handles attribute form, clipping ancestors, scaled/flipped strokes and overflow wider than the canvas", { timeout: 180_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-svg-overflow-edge-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const page = (svg) => `export default ({ width, height }) => <div style={{ position: "relative", width, height, background: "#000", overflow: "hidden" }}>${svg}</div>;`;
  const layers = ({ plan }) => Object.values(plan.frames).flatMap((frame) => frame.layers);

  // overflow="visible" as an SVG presentation attribute (not style).
  const [attrLayer] = layers(fastExport(dir, "attr-vis", page(`<div style={{ position: "absolute", left: 100, top: 40, width: 80, height: 60 }}>
    <svg width={80} height={60} overflow="visible" style={{ display: "block" }}><rect width={80} height={60} fill="#fff" /><circle cx={-50} cy={30} r={10} fill="#0f0" /></svg></div>`)));
  assert.ok(attrLayer.src_rect[2] >= 80 + 60, `attr overflow width ${attrLayer.src_rect[2]} must hold circle 60px left`);

  // Clipped elements (parent overflow:hidden, nested SVG, clipPath, opacity:0) must not bloat atlas slots.
  for (const [name, markup] of [
    ["parent-hidden", `<div style={{ position: "absolute", left: 100, top: 40, width: 80, height: 60, overflow: "hidden" }}><svg width={80} height={60} style={{ display: "block", overflow: "visible" }}><rect width={80} height={60} fill="#fff" /><circle cx={40} cy={140} r={10} fill="#f00" /></svg></div>`],
    ["nested-outer-hidden", `<div style={{ position: "absolute", left: 100, top: 40, width: 80, height: 60 }}><svg width={80} height={60} style={{ display: "block" }}><rect width={80} height={60} fill="#fff" /><svg x={0} y={0} width={80} height={60} style={{ overflow: "visible" }}><circle cx={40} cy={140} r={10} fill="#f00" /></svg></svg></div>`],
    ["nested-inner-hidden", `<div style={{ position: "absolute", left: 100, top: 40, width: 80, height: 60 }}><svg width={80} height={60} style={{ display: "block", overflow: "visible" }}><rect width={80} height={60} fill="#fff" /><svg x={0} y={0} width={80} height={60}><circle cx={40} cy={140} r={10} fill="#f00" /></svg></svg></div>`],
    ["clip-path", `<div style={{ position: "absolute", left: 100, top: 40, width: 80, height: 60 }}><svg width={80} height={60} style={{ display: "block", overflow: "visible" }}><defs><clipPath id="c"><rect x={0} y={0} width={80} height={60} /></clipPath></defs><rect width={80} height={60} fill="#fff" /><g clipPath="url(#c)"><circle cx={40} cy={140} r={10} fill="#f00" /></g></svg></div>`],
    ["opacity-zero", `<div style={{ position: "absolute", left: 100, top: 40, width: 80, height: 60 }}><svg width={80} height={60} style={{ display: "block", overflow: "visible" }}><rect width={80} height={60} fill="#fff" /><circle cx={40} cy={140} r={10} fill="#f00" style={{ opacity: 0 }} /></svg></div>`],
  ]) {
    const [layer] = layers(fastExport(dir, name, page(markup)));
    assert.ok(layer.src_rect[3] <= 76, `${name}: clipped/invisible element bloated slot height to ${layer.src_rect[3]}`);
  }

  // Non-uniform viewBox Y scale, nested <g transform="scale(5)">, and negative scaleX(-1) CTM strokes stay unclipped.
  const [nonUnif] = layers(fastExport(dir, "nonunif", page(`<div style={{ position: "absolute", left: 100, top: 60, width: 100, height: 60 }}>
    <svg width={100} height={60} viewBox="0 0 100 10" preserveAspectRatio="none" style={{ display: "block", overflow: "visible" }}><line x1={0} y1={-4} x2={100} y2={-4} stroke="#0f0" strokeWidth={4} /></svg></div>`)));
  assert.ok(nonUnif.src_rect[3] >= 60 + 36, `non-uniform Y stroke height ${nonUnif.src_rect[3]} clipped`);

  const [scaledG] = layers(fastExport(dir, "scaled-g", page(`<div style={{ position: "absolute", left: 100, top: 60, width: 80, height: 60 }}>
    <svg width={80} height={60} style={{ display: "block", overflow: "visible" }}><g transform="scale(5)"><line x1={0} y1={-4} x2={16} y2={-4} stroke="#0f0" strokeWidth={4} /></g></svg></div>`)));
  assert.ok(scaledG.src_rect[3] >= 60 + 30, `<g scale(5)> stroke height ${scaledG.src_rect[3]} clipped`);

  const [flipped] = layers(fastExport(dir, "flipped", page(`<div style={{ position: "absolute", left: 100, top: 60, width: 80, height: 60 }}>
    <svg width={80} height={60} style={{ display: "block", overflow: "visible", transform: "scaleX(-1)" }}><line x1={-30} y1={30} x2={-30} y2={50} stroke="#0f0" strokeWidth={20} /></svg></div>`)));
  assert.ok(flipped.src_rect[2] >= 80 + 40, `flipped CTM stroke width ${flipped.src_rect[2]} clipped`);

  // Overflow wider than the canvas is kept whole: a transform may bring any part of it into view.
  const asymOut = fastExport(dir, "asym", page(`<div style={{ position: "absolute", left: 20, top: 40, width: 40, height: 60 }}>
    <svg width={40} height={60} style={{ display: "block", overflow: "visible" }}><rect width={40} height={60} fill="#fff" /><rect x={200} y={10} width={60} height={40} fill="#0f0" /><rect x={400} y={10} width={100} height={40} fill="#f00" /></svg></div>`));
  const [asym] = layers(asymOut);
  assert.ok(asym.dst_rect[0] >= 10 && asym.dst_rect[0] <= 20, `dst_rect left ${JSON.stringify(asym.dst_rect)} bloated or cut`);
  assert.ok(asym.dst_rect[0] + asym.dst_rect[2] >= 520 && asym.dst_rect[0] + asym.dst_rect[2] <= 540, `dst_rect right ${JSON.stringify(asym.dst_rect)} bloated or cut`);
  assert.equal(asym.src_rect[2], asym.dst_rect[2]);
  const atlasW = asymOut.atlases[asym.atlas_id].readUInt32BE(16);
  assert.ok(atlasW >= asym.src_rect[0] + asym.src_rect[2], `atlas width ${atlasW} cuts src_rect ${JSON.stringify(asym.src_rect)}`);
});
