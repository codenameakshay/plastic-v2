import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { inflateSync } from "node:zlib";
import { resolveBrowser } from "./capture.mjs";
import { userFontFaces } from "./user-fonts.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fontPath = path.join(here, "..", "..", "assets", "fonts", "InterVariable.woff2");
const W = 1280, H = 720;
const BLANK_PNG_B64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

function rgba(bytes) {
  let at = 8, width = 0, height = 0, colorType = 6;
  const idat = [];
  while (at < bytes.length) {
    const length = bytes.readUInt32BE(at), kind = bytes.toString("latin1", at + 4, at + 8);
    const body = bytes.subarray(at + 8, at + 8 + length);
    if (kind === "IHDR") [width, height, colorType] = [body.readUInt32BE(0), body.readUInt32BE(4), body[9]];
    if (kind === "IDAT") idat.push(body);
    at += 12 + length;
  }
  const bpp = colorType === 2 ? 3 : 4;
  const raw = inflateSync(Buffer.concat(idat)), stride = width * bpp, dec = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)], row = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    for (let x = 0; x < stride; x++) {
      const a = x >= bpp ? dec[y * stride + x - bpp] : 0, b = y ? dec[(y - 1) * stride + x] : 0, c = x >= bpp && y ? dec[(y - 1) * stride + x - bpp] : 0;
      const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
      dec[y * stride + x] = (row[x] + [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][filter]) & 255;
    }
  }
  if (bpp === 4) return { width, height, px: dec };
  const out = Buffer.alloc(width * height * 4);
  for (let i = 0, j = 0; i < dec.length; i += 3, j += 4) {
    out[j] = dec[i]; out[j + 1] = dec[i + 1]; out[j + 2] = dec[i + 2]; out[j + 3] = 255;
  }
  return { width, height, px: out };
}

const isWhite = (r, g, b, a) => r > 200 && g > 200 && b > 200 && a > 128;
const isGreen = (r, g, b, a) => g > 180 && r < 80 && a > 128;
const isRed = (r, g, b, a) => r > 180 && g < 80 && a > 128;

function pixelMatches(atlas, x, y, pred) {
  if (x < 0 || y < 0 || x >= atlas.width || y >= atlas.height) return false;
  const i = (y * atlas.width + x) * 4;
  return pred(atlas.px[i], atlas.px[i + 1], atlas.px[i + 2], atlas.px[i + 3]);
}

function hasPixel(atlas, x0, y0, x1, y1, pred) {
  const lx = Math.max(0, Math.floor(x0)), rx = Math.min(atlas.width, Math.ceil(x1));
  const ty = Math.max(0, Math.floor(y0)), by = Math.min(atlas.height, Math.ceil(y1));
  for (let y = ty; y < by; y++) {
    for (let x = lx; x < rx; x++) {
      const i = (y * atlas.width + x) * 4;
      if (pred(atlas.px[i], atlas.px[i + 1], atlas.px[i + 2], atlas.px[i + 3])) return true;
    }
  }
  return false;
}

function sha256Hex(str) {
  return createHash("sha256").update(str).digest("hex");
}

function fileSig(filePath) {
  try {
    const st = statSync(filePath);
    return `${filePath}:${st.size}:${st.mtimeMs}`;
  } catch {
    return `${filePath}:missing`;
  }
}

function browserVersionTag(browserPath) {
  try {
    const plist = readFileSync(path.join(path.dirname(browserPath), "..", "Info.plist"), "utf8");
    const m = /<key>CFBundleShortVersionString<\/key>\s*<string>([^<]+)<\/string>/.exec(plist);
    if (m) return m[1];
  } catch {
  }
  return fileSig(browserPath);
}

function planKeyForSalt(salt, source, browserPath) {
  const fontFacesCss = userFontFaces(source);
  const browserSalt = sha256Hex(
    `${salt}|${W}x${H}|0|exact|${browserPath}|${browserVersionTag(browserPath)}|${fileSig(fontPath)}|${sha256Hex(fontFacesCss)}`,
  ).slice(0, 12);
  const h = createHash("sha256");
  h.update(`${browserSalt}|30|1|1|`);
  h.update(source);
  h.update("\0\0");
  h.update("0,0,0;");
  return h.digest("hex").slice(0, 32);
}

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

test("stale plastic-fast-atlas-v8 and v13 plan caches are not reused", { timeout: 180_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-shrink-v8-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const browserPath = resolveBrowser({ discover: true }).path;
  const cacheDir = path.join(dir, "cache");
  const atlasesDir = path.join(cacheDir, "atlases");
  const plansDir = path.join(cacheDir, "plans");
  mkdirSync(atlasesDir, { recursive: true });
  mkdirSync(plansDir, { recursive: true });

  const source = `export default ({ width }) => <div style={{ position: "absolute", inset: 0 }}>${bg}
  <div style={{ position: "absolute", left: 32, top: 18, fontSize: 28, color: "#fff", fontFamily: "Inter" }}>Prompt 3 · stale v8 cache check</div>
</div>;`;
  for (const salt of ["plastic-fast-atlas-v8", "plastic-fast-atlas-v13"]) {
    const staleKey = planKeyForSalt(salt, source, browserPath);
    const staleAtlas = path.join(atlasesDir, `stale-${salt}.png`);
    writeFileSync(staleAtlas, Buffer.from(BLANK_PNG_B64, "base64"));
    writeFileSync(path.join(plansDir, `${staleKey}.plan.json`), JSON.stringify({
      atlases: [staleAtlas],
      frames: {
        0: {
          state_hash: 1,
          opaque_bg: null,
          video_holes: [],
          layers: [{
            atlas_id: 0,
            src_rect: [0, 0, 110, 240],
            dst_rect: [30, 16, 110, 240],
            transform: [1, 0, 0, 1, 0, 0],
            opacity: 1,
            clip_inset: null,
            blur_px: 0,
            z_order: 1,
          }],
          fallback_png: null,
        },
      },
    }));
    writeFileSync(path.join(plansDir, `${staleKey}.meta.json`), JSON.stringify({
      atlases: [staleAtlas],
      uniqueChains: 1,
      fallbackChains: 0,
      uniqueLayers: 1,
      totalBatches: 1,
    }));
  }

  const manifest = path.join(dir, "manifest.json");
  const outPlan = path.join(dir, "plan.json");
  writeFileSync(manifest, JSON.stringify({
    width: W, height: H, fps: 30, cacheDir, workers: 1, outPlan, segments: [],
    clips: [{ id: "c0", source, assets: {} }],
    jobs: [{ timeline_frame: 0, clip_idx: 0, time_secs: 0 }],
  }));
  const env = { ...process.env, PLASTIC_CHROME: browserPath };
  delete env.PLASTIC_CODE_EXACT;
  const res = spawnSync(process.execPath, [path.join(here, "fast-export.mjs"), "--manifest", manifest], {
    env, encoding: "utf8", timeout: 150_000,
  });
  const last = JSON.parse(res.stdout.trim().split("\n").at(-1));
  assert.equal(last.ok, true, last.error ?? res.stderr);
  assert.equal(last.stats.planCacheHit, false, "reused stale v8 plan cache");

  const plan = JSON.parse(readFileSync(outPlan, "utf8"));
  const slots = Object.values(plan.frames).flatMap((f) => f.layers)
    .map((l) => l.src_rect.slice(2))
    .filter(([w, h]) => !(w === W && h === H));
  assert.equal(slots.length, 1, `expected one label layer, got ${JSON.stringify(slots)}`);
  const [w, h] = slots[0];
  assert.ok(w > 300, `label slot is ${w} px wide; it wrapped`);
  assert.ok(h < 60, `label slot is ${h} px tall; it wrapped`);
});

test("multi-clip batch pixel and geometry regressions", { timeout: 180_000 }, async (t) => {
  const wrap = (body) => `export default ({ width }) => <div style={{ position: "absolute", inset: 0 }}>${bg}\n${body}\n</div>;`;
  const boxSizingCase = (boxSizing) => ({
    name: `boxSizing:${boxSizing} long single-line label`,
    source: wrap(`<div style={{ position: "absolute", left: 20, top: 40, boxSizing: "${boxSizing}", padding: "8px 20px", border: "3px solid #0f0", fontSize: 24, color: "#fff", fontFamily: "Inter" }}>Box sizing width measurement regression check across long single line label <span style={{ color: "#f00" }}>END</span></div>`),
    check(layers, getAtlas) {
      assert.equal(layers.length, 1);
      const [sx, sy, sw, sh] = layers[0].src_rect;
      const atlas = getAtlas(layers[0].atlas_id);
      assert.ok(sh < 70, `boxSizing:${boxSizing} slot height ${sh} wrapped`);
      assert.ok(hasPixel(atlas, sx + sw - 6, sy, sx + sw, sy + sh, isGreen), `boxSizing:${boxSizing} missing right green border`);
      assert.ok(hasPixel(atlas, sx + sw - 119, sy, sx + sw, sy + sh, isRed), `boxSizing:${boxSizing} missing red END near right edge`);
    },
  });

  const cases = [
    {
      name: "right: 40 inside 600x300 split container",
      source: wrap(`<div style={{ position: "absolute", left: 100, top: 100, width: 600, height: 300 }}>
  <div style={{ position: "absolute", right: 40, top: 20, fontSize: 28, color: "#fff", fontFamily: "Inter" }}>A long auto-width label positioned from the right edge of a six hundred pixel card so it wraps cleanly inside</div>
</div>`),
      check(layers) {
        assert.equal(layers.length, 1);
        const { src_rect: src, dst_rect: dst } = layers[0];
        assert.ok(dst[0] >= 90, `dst_rect[0] = ${dst[0]} outside card left`);
        assert.ok(dst[0] + dst[2] <= 670, `dst right ${dst[0] + dst[2]} escaped 600px card`);
        assert.ok(src[2] <= 570, `src width ${src[2]} did not wrap to <= 560px + pad`);
      },
    },
    {
      name: "unnormalized left + right + bottom bar",
      source: wrap(`<div style={{ position: "absolute", left: 40, right: 40, bottom: 20, background: "#fff", color: "#000", fontSize: 28, fontFamily: "Inter" }}>Hi</div>`),
      check(layers, getAtlas) {
        assert.equal(layers.length, 1);
        const [sx, sy, sw, sh] = layers[0].src_rect;
        const atlas = getAtlas(layers[0].atlas_id);
        assert.ok(sw >= W - 80, `bar slot width ${sw} < ${W - 80}`);
        assert.ok(hasPixel(atlas, sx + 10, sy, sx + 11, sy + sh, isWhite), "missing white pixels near left edge");
        assert.ok(hasPixel(atlas, sx + sw - 10, sy, sx + sw - 9, sy + sh, isWhite), "missing white pixels near right edge");
      },
    },
    {
      name: "maxWidth 50% with left: 400 resolves against canvas width",
      source: wrap(`<div style={{ position: "absolute", left: 400, top: 20, maxWidth: "50%", background: "#fff", color: "#000", fontSize: 28, fontFamily: "Inter" }}>A long text label that exceeds six hundred and forty pixels so maxWidth fifty percent clamps it at half the canvas width</div>`),
      check(layers, getAtlas) {
        assert.equal(layers.length, 1);
        const [sx, sy, sw, sh] = layers[0].src_rect;
        const atlas = getAtlas(layers[0].atlas_id);
        assert.ok(sw >= 600 && sw <= 650, `maxWidth 50% slot width ${sw} outside [600, 650]`);
        assert.ok(hasPixel(atlas, sx + 550, sy, sx + 551, sy + sh, isWhite), "missing white pixels at x = sx + 550");
      },
    },
    {
      name: "margins shift dst_rect without clipping inside atlas slot",
      source: wrap(`<div style={{ position: "absolute", left: 32, top: 18, marginLeft: 40, marginTop: 30, padding: "4px 8px", background: "#fff", color: "#000", fontSize: 28, fontFamily: "Inter" }}>Margin box label</div>`),
      check(layers, getAtlas) {
        assert.equal(layers.length, 1);
        const { src_rect: [sx, sy, sw, sh], dst_rect: dst } = layers[0];
        const atlas = getAtlas(layers[0].atlas_id);
        assert.ok(dst[0] >= 68 && dst[0] <= 74, `dst_rect[0] = ${dst[0]} outside [68, 74]`);
        assert.ok(dst[1] >= 44 && dst[1] <= 50, `dst_rect[1] = ${dst[1]} outside [44, 50]`);
        assert.ok(pixelMatches(atlas, sx + 4, sy + 4, isWhite), "top-left corner clipped by margin");
        assert.ok(pixelMatches(atlas, sx + sw - 5, sy + sh - 5, isWhite), "bottom-right corner clipped by margin");
      },
    },
    {
      name: "centered left: 50% with translateX(-50%)",
      source: wrap(`<div style={{ position: "absolute", left: "50%", top: 40, transform: "translateX(-50%)", padding: "4px 12px", background: "#fff", color: "#000", fontSize: 28, fontFamily: "Inter" }}>Centered headline badge</div>`),
      check(layers, getAtlas) {
        assert.equal(layers.length, 1);
        const { src_rect: [sx, sy, sw, sh], dst_rect: dst } = layers[0];
        const atlas = getAtlas(layers[0].atlas_id);
        assert.ok(Math.abs((dst[0] + dst[2] / 2) - W / 2) <= 4, `center ${dst[0] + dst[2] / 2} off from ${W / 2}`);
        assert.ok(hasPixel(atlas, sx + 6, sy, sx + 15, sy + sh, isWhite), "left side clipped by translateX(-50%)");
        assert.ok(hasPixel(atlas, sx + sw - 14, sy, sx + sw - 5, sy + sh, isWhite), "right side clipped by translateX(-50%)");
      },
    },
    {
      name: "paddingLeft: 10% with left: 400 resolves against canvas width in measure and atlas",
      source: wrap(`<div style={{ position: "absolute", left: 400, top: 20, paddingLeft: "10%", background: "#fff", color: "#000", fontSize: 28, fontFamily: "Inter" }}>Pad</div>`),
      check(layers, getAtlas) {
        assert.equal(layers.length, 1);
        const { src_rect: [sx, sy, sw, sh], dst_rect: dst } = layers[0];
        const atlas = getAtlas(layers[0].atlas_id);
        const isDark = (r, g, b, a) => r < 100 && g < 100 && b < 100 && a > 128;
        assert.ok(dst[0] >= 396 && dst[0] <= 402, `dst_rect[0] = ${dst[0]} outside [396, 402]`);
        assert.ok(sw >= 170, `paddingLeft 10% slot width ${sw} < 170 (should include 128px left padding)`);
        assert.equal(hasPixel(atlas, sx + 4, sy, sx + 120, sy + sh, isDark), false, "text shifted into 128px left padding in atlas");
        assert.ok(hasPixel(atlas, sx + 124, sy, sx + sw, sy + sh, isDark), "missing text pixels after 128px left padding");
      },
    },
    {
      name: "explicit width: auto stays one line",
      source: wrap(`<div style={{ position: "absolute", left: 32, top: 18, width: "auto", fontSize: 28, color: "#fff", fontFamily: "Inter" }}>Prompt 3 · explicit auto width label</div>`),
      check(layers) {
        assert.equal(layers.length, 1);
        const [, , sw, sh] = layers[0].src_rect;
        assert.ok(sw > 300, `width:auto slot width ${sw} wrapped`);
        assert.ok(sh < 60, `width:auto slot height ${sh} wrapped`);
      },
    },
    {
      name: "inset shorthand keeps position and one-line width",
      source: wrap(`<div style={{ position: "absolute", inset: "18px auto auto 32px", fontSize: 28, color: "#fff", fontFamily: "Inter" }}>Prompt 3 · inset shorthand label</div>`),
      check(layers) {
        assert.equal(layers.length, 1);
        const { src_rect: [, , sw, sh], dst_rect: dst } = layers[0];
        assert.ok(sw > 300, `inset shorthand slot width ${sw} wrapped`);
        assert.ok(sh < 60, `inset shorthand slot height ${sh} wrapped`);
        assert.ok(dst[0] >= 28 && dst[0] <= 34, `inset shorthand dst_rect[0] = ${dst[0]} outside [28, 34]`);
      },
    },
    {
      name: "insetInlineStart keeps position and one-line width",
      source: wrap(`<div style={{ position: "absolute", insetInlineStart: 32, top: 18, fontSize: 28, color: "#fff", fontFamily: "Inter" }}>Prompt 3 · logical inset label</div>`),
      check(layers) {
        assert.equal(layers.length, 1);
        const { src_rect: [, , sw, sh], dst_rect: dst } = layers[0];
        assert.ok(sw > 300, `insetInlineStart slot width ${sw} wrapped`);
        assert.ok(sh < 60, `insetInlineStart slot height ${sh} wrapped`);
        assert.ok(dst[0] >= 28 && dst[0] <= 34, `insetInlineStart dst_rect[0] = ${dst[0]} outside [28, 34]`);
      },
    },
    {
      name: "calc(100% - 80px) bar keeps full width",
      source: wrap(`<div style={{ position: "absolute", left: 40, top: 20, width: "calc(100% - 80px)", background: "#fff", color: "#000", fontSize: 28, fontFamily: "Inter" }}>Calc width bar</div>`),
      check(layers, getAtlas) {
        assert.equal(layers.length, 1);
        const [sx, sy, sw, sh] = layers[0].src_rect;
        const atlas = getAtlas(layers[0].atlas_id);
        assert.ok(sw >= W - 80, `calc bar width ${sw} < ${W - 80}`);
        assert.ok(hasPixel(atlas, sx + sw - 10, sy, sx + sw - 9, sy + sh, isWhite), "calc bar missing white pixels near right edge");
      },
    },
    boxSizingCase("content-box"),
    boxSizingCase("border-box"),
    {
      name: "shelf packing full-width wrapped label and explicit width: W bar",
      source: wrap(`<div style={{ position: "absolute", left: 20, top: 20, width: 100, height: 120, background: "#00f" }} />
<div style={{ position: "absolute", left: 0, top: 200, fontSize: 28, color: "#fff", fontFamily: "Inter" }}>A full width wrapped paragraph that fills the entire twelve hundred and eighty pixel canvas edge to edge across multiple lines of text</div>
<div style={{ position: "absolute", left: 0, top: 400, width: ${W}, height: 40, background: "#0f0" }} />`),
      check(layers, getAtlas) {
        assert.equal(layers.length, 3);
        for (const layer of layers) {
          const atlas = getAtlas(layer.atlas_id);
          const [sx, sy, sw, sh] = layer.src_rect;
          assert.ok(sx + sw <= atlas.width, `src_rect right ${sx + sw} > atlas.width ${atlas.width}`);
          assert.ok(sy + sh <= atlas.height, `src_rect bottom ${sy + sh} > atlas.height ${atlas.height}`);
        }
        const greenBar = layers[2];
        const atlas = getAtlas(greenBar.atlas_id);
        const [sx, sy, sw, sh] = greenBar.src_rect;
        assert.ok(sw >= W, `green bar slot width ${sw} < ${W}`);
        assert.ok(hasPixel(atlas, sx + W - 1, sy, sx + W, sy + sh, isGreen), "green bar clipped at x = sx + W - 1");
      },
    },
    {
      name: "ew > CANVAS_W keeps 1:1 dst_rect and src_rect width",
      source: wrap(`<div style={{ position: "absolute", left: -200, top: 40, whiteSpace: "nowrap", fontSize: 48, color: "#fff", fontFamily: "Inter" }}>An extra wide nowrap headline that runs well beyond twelve hundred and eighty pixels wide</div>`),
      check(layers) {
        assert.equal(layers.length, 1);
        const { src_rect: src, dst_rect: dst } = layers[0];
        assert.equal(dst[2], src[2], `dst_rect[2] (${dst[2]}) !== src_rect[2] (${src[2]})`);
      },
    },
    {
      name: "auto-sized viewBox svg and nested bottom: 20 inside 600x300 card",
      source: wrap(`<svg viewBox="0 0 200 100" style={{ position: "absolute", left: 40, top: 20 }}><rect width="200" height="100" fill="#fff" /></svg>
<div style={{ position: "absolute", left: 100, top: 100, width: 600, height: 300 }}>
  <div style={{ position: "absolute", left: 20, bottom: 20, fontSize: 28, color: "#fff", fontFamily: "Inter" }}>Bottom card footer</div>
</div>`),
      check(layers, getAtlas) {
        assert.equal(layers.length, 2);
        const [svgLayer, bottomLayer] = layers;
        const [sx, sy, sw, sh] = svgLayer.src_rect;
        const svgAtlas = getAtlas(svgLayer.atlas_id);
        assert.ok(sw > 100, `svg slot width ${sw} collapsed`);
        assert.ok(hasPixel(svgAtlas, sx, sy, sx + sw, sy + sh, isWhite), "svg slot has no white pixels");
        assert.ok(bottomLayer.dst_rect[1] + bottomLayer.dst_rect[3] <= 390,
          `nested bottom: 20 reached y=${bottomLayer.dst_rect[1] + bottomLayer.dst_rect[3]}, expected <= 390`);
      },
    },
    {
      name: "paragraph UA default margin shifts dst_rect without clipping slot",
      source: wrap(`<p style={{ position: "absolute", left: 32, top: 18, fontSize: 28, color: "#fff", fontFamily: "Inter" }}>Paragraph with UA margin</p>`),
      check(layers, getAtlas) {
        assert.equal(layers.length, 1);
        const { src_rect: [sx, sy, sw, sh], dst_rect: dst } = layers[0];
        const atlas = getAtlas(layers[0].atlas_id);
        assert.ok(dst[1] >= 40, `dst_rect[1] = ${dst[1]} missing UA margin offset`);
        assert.ok(sh < 60, `paragraph slot height ${sh} wrapped`);
        assert.ok(hasPixel(atlas, sx, sy + 4, sx + sw, sy + Math.floor(sh / 2), isWhite),
          "top half of paragraph slot is empty; UA margin clipped text");
      },
    },
    {
      name: "centered fixed-size box with left/top 50% and translate(-50%, -50%)",
      source: wrap(`<div style={{ position: "absolute", left: "50%", top: "50%", width: 200, height: 60, transform: "translate(-50%, -50%)", background: "#fff" }} />`),
      check(layers, getAtlas) {
        assert.equal(layers.length, 1);
        const { src_rect: [sx, sy, sw, sh], dst_rect: dst } = layers[0];
        const atlas = getAtlas(layers[0].atlas_id);
        assert.ok(Math.abs((dst[0] + dst[2] / 2) - W / 2) <= 4, `centerX ${dst[0] + dst[2] / 2} off from ${W / 2}`);
        assert.ok(Math.abs((dst[1] + dst[3] / 2) - H / 2) <= 4, `centerY ${dst[1] + dst[3] / 2} off from ${H / 2}`);
        assert.ok(pixelMatches(atlas, sx + 6, sy + 6, isWhite), "top-left corner clipped by translate(-50%, -50%)");
        assert.ok(pixelMatches(atlas, sx + sw - 7, sy + sh - 7, isWhite), "bottom-right corner clipped by translate(-50%, -50%)");
      },
    },
    {
      name: "auto-width absolute opacity wrapper preserves absolute child",
      source: wrap(`<div style={{ position: "absolute", opacity: 0.5 }}><div style={{ position: "absolute", left: 40, top: 20, width: 200, height: 50, background: "#fff" }} /></div>`),
      check(layers, getAtlas) {
        assert.equal(layers.length, 1);
        const [sx, sy, sw, sh] = layers[0].src_rect;
        const atlas = getAtlas(layers[0].atlas_id);
        assert.equal(layers[0].opacity, 0.5);
        assert.ok(sw >= 200, `child slot width ${sw} < 200`);
        assert.ok(hasPixel(atlas, sx, sy, sx + sw, sy + sh, isWhite), "missing white pixels inside unwrapped child slot");
      },
    },
    {
      name: "kept-whole padded root matches #stage > * border-box sizing",
      keepFullScreen: true,
      source: `export default ({ width, height }) => <div style={{ width, height, padding: 60, background: "#000", display: "flex", justifyContent: "flex-end" }}>
  <div style={{ width: 80, height: 80, background: "#0f0" }} />
</div>;`,
      check(layers, getAtlas) {
        assert.equal(layers.length, 1);
        const [sx, sy, sw, sh] = layers[0].src_rect;
        const atlas = getAtlas(layers[0].atlas_id);
        assert.equal(sw, W);
        assert.equal(sh, H);
        assert.ok(hasPixel(atlas, sx + W - 130, sy + 70, sx + W - 70, sy + 130, isGreen), "border-box right-aligned green box missing inside 60px padding");
        assert.equal(hasPixel(atlas, sx + W - 50, sy, sx + W, sy + H, isGreen), false, "content-box overflow pushed green box into right padding");
      },
    },
    {
      name: "kept-whole root with marginTop matches #stage top-margin placement",
      keepFullScreen: true,
      source: `export default ({ width, height }) => <div style={{ width, height, marginTop: 40, background: "#0f0" }} />;`,
      check(layers, getAtlas) {
        assert.equal(layers.length, 1);
        const [sx, sy, sw, sh] = layers[0].src_rect;
        const atlas = getAtlas(layers[0].atlas_id);
        assert.equal(hasPixel(atlas, sx, sy, sx + sw, sy + 35, isGreen), false, "top 40px margin gap should stay transparent");
        assert.ok(hasPixel(atlas, sx + 10, sy + 45, sx + 50, sy + 85, isGreen), "root body should start at y=40");
      },
    },
  ];

  const dir = await mkdtemp(path.join(tmpdir(), "plastic-shrink-batch-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const manifest = path.join(dir, "manifest.json");
  const outPlan = path.join(dir, "plan.json");
  writeFileSync(manifest, JSON.stringify({
    width: W, height: H, fps: 30, cacheDir: path.join(dir, "cache"), workers: 1, outPlan, segments: [],
    clips: cases.map((c, i) => ({ id: `c${i}`, source: c.source, assets: {} })),
    jobs: cases.map((_, i) => ({ timeline_frame: i, clip_idx: i, time_secs: 0 })),
  }));
  const res = spawnSync(process.execPath, [path.join(here, "fast-export.mjs"), "--manifest", manifest], {
    env: { ...process.env, PLASTIC_CHROME: resolveBrowser({ discover: true }).path }, encoding: "utf8", timeout: 150_000,
  });
  const last = JSON.parse(res.stdout.trim().split("\n").at(-1));
  assert.equal(last.ok, true, last.error ?? res.stderr);

  const plan = JSON.parse(readFileSync(outPlan, "utf8"));
  const decoded = new Map();
  const getAtlas = (id) => {
    if (!decoded.has(id)) decoded.set(id, rgba(readFileSync(plan.atlases[id])));
    return decoded.get(id);
  };

  for (let i = 0; i < cases.length; i++) {
    await t.test(cases[i].name, () => {
      const frame = plan.frames[i];
      assert.ok(frame, `missing frame ${i} (${cases[i].name})`);
      assert.equal(frame.fallback_png, null, `unexpected fallback on clip ${i} (${cases[i].name})`);
      const layers = (cases[i].keepFullScreen
        ? frame.layers
        : frame.layers.filter((l) => !(l.z_order === 0 && l.src_rect[2] === W && l.src_rect[3] === H && l.dst_rect[0] === 0 && l.dst_rect[1] === 0)))
        .sort((a, b) => a.z_order - b.z_order);
      cases[i].check(layers, getAtlas);
    });
  }
});
