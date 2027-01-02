import { createHash } from "node:crypto";
import { spawn } from "node:child_process";
import { closeSync, createReadStream, createWriteStream, existsSync, fstatSync, openSync, readFileSync, readSync, realpathSync, statSync, unlinkSync } from "node:fs";
import { copyFile, mkdir, readFile, readdir, rename, rm, stat, unlink, utimes, writeFile } from "node:fs/promises";
import { createInterface } from "node:readline";
import os from "node:os";
import path from "node:path";
import { performance } from "node:perf_hooks";
import { fileURLToPath } from "node:url";
import { build, transform } from "esbuild";
import { chromium } from "playwright-core";
import { resolveBrowser } from "./capture.mjs";
import { lint } from "./lint.mjs";
import { userFonts } from "./user-fonts.mjs";
import { LEGACY_SCOPE } from "../format-ids.mjs";
import {
  IDENTITY_MAT,
  resolveClipInset,
  resolveLayerMatrix,
} from "./vdom-decompose.mjs";

const RUNTIME_PACKAGES = new RegExp(`^(@react-three/fiber|(@plastic|${LEGACY_SCOPE})/(lottie|p5))$`);

const here = path.dirname(fileURLToPath(import.meta.url));
const fontPath = path.join(here, "..", "..", "assets", "fonts", "InterVariable.woff2");
const vdomDecomposePath = path.join(here, "vdom-decompose.mjs");
const RENDERER_SALT = "plastic-fast-atlas-v17";
// The export frame rate. Graphics get `frame` and `fps` props like render.mjs; `frame` is
// round(time * fps), the integer the legacy export sends.
let FPS = 0;
const frameAt = (time) => Math.round(time * FPS) || 0;
const MIME = { ".png": "image/png", ".jpg": "image/jpeg", ".jpeg": "image/jpeg", ".webp": "image/webp" };
const BLANK_PNG = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

function emit(obj) {
  process.stdout.write(JSON.stringify(obj) + "\n");
}

function sha256Hex(str) {
  return createHash("sha256").update(str).digest("hex");
}

// Ultra-fast deterministic 53-bit hash (2x32-bit FNV-1a/Murmur mix, zero OpenSSL allocation per frame!)
function stateHash53(str) {
  let h1 = 0x811c9dc5 | 0;
  let h2 = 0x01000193 | 0;
  for (let i = 0; i < str.length; i++) {
    const ch = str.charCodeAt(i);
    h1 = Math.imul(h1 ^ ch, 0x01000193);
    h2 = Math.imul(h2 ^ (ch + i), 0x85ebca6b);
  }
  h1 ^= h1 >>> 16;
  h2 ^= h2 >>> 15;
  return ((h1 >>> 0) & 0x001fffff) * 4294967296 + (h2 >>> 0);
}

const PNG_SIG = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const PNG_IEND = Buffer.from([0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82]);

// A cached PNG counts only when both its signature and its final IEND chunk are present,
// so a file truncated mid-write is re-rendered instead of decoded.
function hasValidPngSignature(filePath) {
  let fd;
  try {
    fd = openSync(filePath, "r");
    const size = fstatSync(fd).size;
    if (size < 8 + 25 + 12) return false;
    const head = Buffer.alloc(8);
    const tail = Buffer.alloc(12);
    readSync(fd, head, 0, 8, 0);
    readSync(fd, tail, 0, 12, size - 12);
    return head.equals(PNG_SIG) && tail.equals(PNG_IEND);
  } catch {
    return false;
  } finally {
    if (fd !== undefined) closeSync(fd);
  }
}

// Cache identity for files a render reads: path, size and mtime.
function fileSig(filePath) {
  try {
    const st = statSync(filePath);
    return `${filePath}:${st.size}:${st.mtimeMs}`;
  } catch {
    return `${filePath}:missing`;
  }
}

function assetsSig(assets) {
  return Object.entries(assets ?? {}).sort(([x], [y]) => x.localeCompare(y))
    .map(([k, a]) => `${k}:${a.is_video ? "v" : "i"}:${a.width}x${a.height}:${a.duration ?? 0}:${a.path ? fileSig(a.path) : ""}`)
    .join("|");
}

// Installed apps report their version in Info.plist; managed headless shells carry the revision
// in their path. Binary size and mtime cover anything else.
function browserVersionTag(browserPath) {
  try {
    const plist = readFileSync(path.join(path.dirname(browserPath), "..", "Info.plist"), "utf8");
    const m = /<key>CFBundleShortVersionString<\/key>\s*<string>([^<]+)<\/string>/.exec(plist);
    if (m) return m[1];
  } catch {
    // Not an app bundle.
  }
  return fileSig(browserPath);
}

async function atomicWriteFile(destPath, data) {
  const tmp = `${destPath}.tmp.${process.pid}.${Math.random().toString(36).slice(2, 8)}`;
  await writeFile(tmp, data);
  try {
    await rename(tmp, destPath);
  } catch (err) {
    await unlink(tmp).catch(() => {});
    throw err;
  }
}

// Check if source has any imports that require full React/WebGL/Lottie/p5/motion runtime
function hasUnsupportedFastImport(source) {
  return /\bimport\s+[\s\S]*?\bfrom\s+["'](?!react["'])[^"']+["']/.test(source) ||
    /\bimport\s+[^;]*\bfrom\s+["']react["']/.test(source) && !/\{\s*Fragment\s*\}/.test(source);
}

// Bundle vdom-decompose.mjs once into an IIFE for injection into persistent shell pages
async function buildDecomposeBundle() {
  const res = await build({
    entryPoints: [vdomDecomposePath],
    bundle: true,
    write: false,
    format: "iife",
    globalName: "__PlasticDecompose",
    platform: "browser",
    logLevel: "silent",
  });
  return res.outputFiles[0].text;
}

// Build the persistent shell HTML loaded ONCE per chrome-headless-shell page:
// - InterVariable.woff2 pre-loaded once
// - __PlasticDecompose (exact same VDOM extractor as prepass-worker.mjs!)
// - All unique compiled TSX chains pre-compiled once inside V8
// - All unique image assets pre-loaded once as data URIs
function buildShellHtml({ width, height, atlasWidth, atlasHeight, fontB64, fontFacesCss, decomposeBundle, chainInitPayload }) {
  const safeBundle = decomposeBundle.replace(/<\/script/gi, "<\\/script");
  const safePayload = JSON.stringify(chainInitPayload).replace(/<\/script/gi, "<\\/script");
  return `<!doctype html><html><head><meta charset="utf-8"><style>
@font-face{font-family:Inter;src:url(data:font/woff2;base64,${fontB64}) format("woff2");font-weight:100 900}
${fontFacesCss}
html,body{margin:0;background:transparent;width:${atlasWidth}px;height:${atlasHeight}px;overflow:hidden}
body{font-family:Inter,sans-serif;color:white}
#atlas{width:${atlasWidth}px;height:${atlasHeight}px;position:relative;overflow:hidden}
#measure{position:absolute;left:0;top:0;width:${width}px;height:${height}px;visibility:hidden;pointer-events:none}
.stage{width:${width}px;height:${height}px;position:relative}.stage>*{box-sizing:border-box}
</style></head><body><div id="measure"></div><div id="atlas"></div>
<script>${safeBundle}</script>
<script>
const { FRAG, IMAGE_PREFIX, VIDEO_PREFIX, extractFrame, jsx } = window.__PlasticDecompose;
const INIT = ${safePayload};
const CANVAS_W = ${width};
const CANVAS_H = ${height};
const FPS = ${FPS};
const ATLAS_W = ${atlasWidth};
const ATLAS_H = ${atlasHeight};
const SVG_NS = "http://www.w3.org/2000/svg";
const XLINK_NS = "http://www.w3.org/1999/xlink";
const SVG_TAGS = new Set(["svg","path","g","rect","circle","ellipse","line","polyline","polygon","defs","filter","feGaussianBlur","feComponentTransfer","feFuncR","feFuncG","feFuncB","linearGradient","radialGradient","stop","clipPath","mask","text","tspan"]);
const UNITLESS = new Set(["opacity","fontWeight","lineHeight","zIndex","flex","flexGrow","flexShrink","order","scale","zoom","fillOpacity","strokeOpacity","stopOpacity"]);

const __plasticMath = Object.create(null, Object.getOwnPropertyDescriptors(Math));
Object.defineProperty(__plasticMath, "random", { value: () => { throw new Error("Math.random is not available in code clips"); } });
const __plasticDate = function () { throw new Error("Date is not available in code clips"); };
const __plasticGlobal = Object.freeze(Object.assign(Object.create(null), { Math: __plasticMath, Date: __plasticDate }));

// Compile every unique chain ONCE inside browser V8!
const CHAINS = new Map();
const PREDECODED_IMAGES = [];
for (const c of INIT.chains) {
  for (const url of Object.values(c.imageUrls || {})) {
    if (url && !PREDECODED_IMAGES.includes(url)) PREDECODED_IMAGES.push(url);
  }
}
window.__predecodeImages = async () => {
  await Promise.all(PREDECODED_IMAGES.map((url) => {
    const img = new Image();
    img.src = url;
    return img.decode().catch(() => {});
  }));
};
for (const c of INIT.chains) {
  try {
    const mod = { exports: {} };
    const factory = new Function(
      "jsx", "jsxs", "Fragment", "module", "exports",
      "__plasticMath", "__plasticDate", "__plasticGlobal",
      c.compiledCode,
    );
    factory(jsx, jsx, FRAG, mod, mod.exports, __plasticMath, __plasticDate, __plasticGlobal);
    const assets = {};
    for (const [name, meta] of Object.entries(c.assetsMeta)) {
      if (meta.is_video) {
        assets[name] = { url: VIDEO_PREFIX + name, width: meta.width, height: meta.height, kind: "video", duration: meta.duration ?? 0 };
      } else {
        assets[name] = { url: IMAGE_PREFIX + name, width: meta.width, height: meta.height, kind: "image" };
      }
    }
    CHAINS.set(c.chainIdx, { fn: mod.exports.default, assets, imageUrls: c.imageUrls });
  } catch {
    // Chain failed to compile in fast sandbox; prepass routes it to full GPU fallback
  }
}
INIT.chains.length = 0;

// 128-slot LRU cache for evaluated (chainIdx, time) frames inside V8
const FRAME_CACHE = new Map();
function getFrameLayers(chainIdx, time) {
  const key = chainIdx + "@" + time;
  const hit = FRAME_CACHE.get(key);
  if (hit) return hit;
  const c = CHAINS.get(chainIdx);
  const tree = c.fn({ time, frame: Math.round(time * FPS) || 0, fps: FPS, width: CANVAS_W, height: CANVAS_H, assets: c.assets });
  const extracted = extractFrame(tree, CANVAS_W, CANVAS_H, c.assets);
  if (FRAME_CACHE.size >= 128) {
    FRAME_CACHE.delete(FRAME_CACHE.keys().next().value);
  }
  const entry = { layers: extracted.layers, imageUrls: c.imageUrls };
  FRAME_CACHE.set(key, entry);
  return entry;
}

// Pictures travel as placeholders. Styles can hold them too: backgroundImage, maskImage, borderImage.
function resolveImages(value, imageUrls) {
  if (!value.includes(IMAGE_PREFIX)) return value;
  const names = Object.keys(imageUrls).sort((a, b) => b.length - a.length);
  let out = "", pos = 0;
  while (pos < value.length) {
    const idx = value.indexOf(IMAGE_PREFIX, pos);
    if (idx === -1) { out += value.slice(pos); break; }
    out += value.slice(pos, idx);
    const start = idx + IMAGE_PREFIX.length;
    const prev = idx > 0 ? value[idx - 1] : "";
    const quote = prev === '"' || prev === "'" ? prev : null;
    let matched = null;
    for (let i = 0; i < names.length; i++) {
      const name = names[i];
      if (!value.startsWith(name, start)) continue;
      const after = value[start + name.length];
      const ok = quote
        ? after === quote
        : (after === undefined || after === ")" || after === "," || /\\s/.test(after));
      if (ok) { matched = name; break; }
    }
    if (matched !== null) {
      out += imageUrls[matched];
      pos = start + matched.length;
    } else {
      let end = start;
      if (quote) {
        const q = value.indexOf(quote, start);
        end = q === -1 ? value.length : q;
      } else {
        while (end < value.length && !/[)'"\\s,]/.test(value[end])) end++;
      }
      pos = end;
    }
  }
  return out;
}

function applyStyle(el, style, imageUrls) {
  if (!style) return;
  const s = el.style;
  for (const k in style) {
    const v = style[k];
    if (v == null || v === false) continue;
    if (typeof v === "number" && v !== 0 && !UNITLESS.has(k)) {
      s[k] = v + "px";
    } else {
      s[k] = resolveImages(String(v), imageUrls);
    }
  }
}

// React writes SVG styling props such as strokeWidth and textAnchor as stroke-width and text-anchor.
// Every one of them is also a CSS property. Real camelCase attributes such as viewBox are not.
function svgAttribute(name, el) {
  return /[A-Z]/.test(name) && typeof el.style[name] === "string"
    ? name.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase())
    : name;
}

function buildDom(node, imageUrls, isSvg = false) {
  if (node == null || typeof node === "boolean") return null;
  if (typeof node === "string" || typeof node === "number") return document.createTextNode(String(node));
  if (Array.isArray(node)) {
    const f = document.createDocumentFragment();
    for (let i = 0; i < node.length; i++) {
      const c = buildDom(node[i], imageUrls, isSvg);
      if (c) f.appendChild(c);
    }
    return f;
  }
  if (node.t === FRAG) return buildDom(node.p?.children, imageUrls, isSvg);
  const svgNow = isSvg || node.t === "svg" || SVG_TAGS.has(node.t);
  const el = svgNow ? document.createElementNS(SVG_NS, node.t) : document.createElement(node.t);
  const p = node.p;
  if (p) {
    for (const k in p) {
      if (k === "children" || k === "key") continue;
      const v = p[k];
      if (v == null) continue;
      if (k === "style") applyStyle(el, v, imageUrls);
      else if (k === "className") el.setAttribute("class", String(v));
      else {
        const val = (k === "src" || (svgNow && (k === "href" || k === "xlinkHref")))
          && typeof v === "string" && v.startsWith(IMAGE_PREFIX)
          ? (imageUrls[v.slice(IMAGE_PREFIX.length)] ?? "")
          : typeof v === "string" ? resolveImages(v, imageUrls) : String(v);
        if (svgNow && k === "xlinkHref") el.setAttributeNS(XLINK_NS, "xlink:href", val);
        else el.setAttribute(svgNow ? svgAttribute(k, el) : k, val);
      }
    }
    if (p.children !== undefined) {
      const childSvg = node.t === "foreignObject" ? false : svgNow;
      const c = buildDom(p.children, imageUrls, childSvg);
      if (c) el.appendChild(c);
    }
  }
  return el;
}

// Many frames share one page, and url(#id) or href="#id" takes the first match on it. Give each layer names of
// its own (first in tree order wins, matching the DOM), and keep #id and url(#id) in <style> tags in sync.
let layerCount = 0;
function ownIds(root) {
  if (!root || !root.querySelectorAll) return;
  const all = [...(root.nodeType === 1 ? [root] : []), ...root.querySelectorAll("*")];
  const ids = new Map();
  const dupes = [];
  for (const el of all) {
    if (!el.id) continue;
    if (!ids.has(el.id)) ids.set(el.id, el);
    else dupes.push(el);
  }
  if (ids.size === 0) return;
  const suffix = "--p" + ++layerCount;
  const own = (id) => (ids.has(id) ? id + suffix : id);
  const rewriteUrls = (str) => str.includes("url(") && str.includes("#")
    ? str.replace(/url\\(\\s*(?:"([^"]*)"|'([^']*)'|([^\\s"')]+))\\s*\\)/g, (m, dq, sq, bare) => {
        const raw = dq ?? sq ?? bare;
        if (!raw.startsWith("#")) return m;
        const quote = dq !== undefined ? '"' : sq !== undefined ? "'" : "";
        return "url(" + quote + "#" + own(raw.slice(1)) + quote + ")";
      })
    : str;
  const styles = [];
  for (const el of all) {
    if (el.localName === "style") styles.push(el);
    for (const { name, value } of [...el.attributes]) {
      const next = /^(xlink:)?href$/.test(name) && value.startsWith("#") ? "#" + own(value.slice(1))
        : rewriteUrls(value);
      if (next === value) continue;
      if (name === "xlink:href") el.setAttributeNS(XLINK_NS, name, next);
      else el.setAttribute(name, next);
    }
  }
  for (const el of styles) {
    const next = rewriteUrls(el.textContent);
    if (next !== el.textContent) el.textContent = next;
  }
  // Rename every id in the layer so unused defs cannot leak to other frames on the same atlas page,
  // and update #id selectors in this layer's <style> blocks to match.
  for (const [id, el] of ids) el.id = id + suffix;
  for (let i = 0; i < dupes.length; i++) dupes[i].id = dupes[i].id + suffix + "-d" + i;
  if (styles.length > 0) {
    const esc = (s) => s.replace(/[.*+?^\${}()|[\\]\\\\]/g, "\\\\$&");
    const sorted = [...ids.keys()].sort((a, b) => b.length - a.length);
    for (const el of styles) {
      const css = el.textContent;
      if (!css.includes("#")) continue;
      const next = css.replace(/([^{}]*)\\{/g, (m, sel) => {
        if (!sel.includes("#")) return m;
        let out = sel;
        for (const id of sorted) {
          const cssId = CSS.escape(id);
          const nextId = "#" + CSS.escape(id + suffix);
          out = out.replace(new RegExp("#" + esc(cssId) + "(?![A-Za-z0-9_-])", "g"), () => nextId);
        }
        return out + "{";
      });
      if (next !== css) el.textContent = next;
    }
  }
}

const atlasEl = document.getElementById("atlas");
const measureEl = document.getElementById("measure");
const GAP = 4;
// ponytail: longer layers are cut here (8192 is the usual texture limit); split them into tiles if it matters.
const MAX_SIDE = 8192;

async function imagesReady(root) {
  const pending = [...root.querySelectorAll("img")].filter((img) => !img.complete || img.naturalWidth === 0);
  await Promise.all(pending.map((img) => img.decode().catch(() => {})));
}

const SVG_LEAF_SELECTOR = "path,rect,circle,ellipse,line,polyline,polygon,text,image,use";

function transformRect(x, y, w, h, m) {
  let l = Infinity, t = Infinity, r = -Infinity, b = -Infinity;
  for (const [px, py] of [[x, y], [x + w, y], [x, y + h], [x + w, y + h]]) {
    const sx = m.a * px + m.c * py + m.e;
    const sy = m.b * px + m.d * py + m.f;
    if (sx < l) l = sx; if (sx > r) r = sx;
    if (sy < t) t = sy; if (sy > b) b = sy;
  }
  return [l, t, r, b];
}

function svgClipBounds(dom, anc, clipVal) {
  const m = /^url\\(\\s*(?:"([^"]*)"|'([^']*)'|([^\\s"')]+))\\s*\\)$/.exec(clipVal);
  if (m) {
    const raw = m[1] ?? m[2] ?? m[3];
    if (!raw.startsWith("#")) return null;
    const id = raw.slice(1);
    const cp = dom.querySelector?.("#" + CSS.escape(id));
    if (!cp || cp.localName !== "clipPath") return null;
    const ctm = anc.getScreenCTM?.();
    if (!ctm) return null;
    const isObb = cp.clipPathUnits?.baseVal === 2;
    const ab = isObb && anc.getBBox ? anc.getBBox() : null;
    let l = Infinity, t = Infinity, r = -Infinity, b = -Infinity;
    for (const child of cp.querySelectorAll(SVG_LEAF_SELECTOR)) {
      if (!child.getBBox) continue;
      const bb = child.getBBox();
      let bx = bb.x, by = bb.y, bw = bb.width, bh = bb.height;
      let mat = ctm;
      if (isObb) {
        if (!ab) return null;
        bx = ab.x + bx * ab.width; by = ab.y + by * ab.height;
        bw *= ab.width; bh *= ab.height;
      } else {
        const local = child.transform?.baseVal?.consolidate?.()?.matrix;
        if (local) mat = ctm.multiply(local);
      }
      const [cl, ct, cr, cb] = transformRect(bx, by, bw, bh, mat);
      if (cl < l) l = cl; if (ct < t) t = ct;
      if (cr > r) r = cr; if (cb > b) b = cb;
    }
    return Number.isFinite(l) ? [l, t, r, b] : [0, 0, 0, 0];
  }
  if (/^(?:inset|circle|ellipse|polygon|rect|xywh)\\(/i.test(clipVal) && !/-\\d/.test(clipVal)) {
    const ar = anc.getBoundingClientRect();
    return [ar.left, ar.top, ar.right, ar.bottom];
  }
  return null;
}

function clampPads(a, b, avail) {
  if (a + b <= avail) return [a, b];
  const half = Math.floor(avail / 2);
  if (a <= half) return [a, avail - a];
  if (b <= half) return [avail - b, b];
  return [half, avail - half];
}

// How far an SVG with overflow: visible draws outside the layer's own box, as [left, top, right, bottom].
function svgOverflow(dom, box) {
  const out = [0, 0, 0, 0];
  if (!dom.querySelectorAll) return out;
  const domCs = getComputedStyle(dom);
  if (domCs.overflowX !== "visible" && domCs.overflowY !== "visible") return out;
  const svgs = [...(dom.localName === "svg" ? [dom] : []), ...dom.querySelectorAll("svg")];
  if (!svgs.some((s) => { const cs = getComputedStyle(s); return cs.overflowX === "visible" || cs.overflowY === "visible"; })) {
    return out;
  }
  const styleCache = new Map([[dom, domCs]]);
  const rectCache = new Map([[dom, box]]);
  const styleOf = (el) => {
    let cs = styleCache.get(el);
    if (!cs) { cs = getComputedStyle(el); styleCache.set(el, cs); }
    return cs;
  };
  const rectOf = (el) => {
    let r = rectCache.get(el);
    if (!r) {
      if (el.localName === "svg" && el.ownerSVGElement && el.parentElement?.getScreenCTM) {
        const pm = el.parentElement.getScreenCTM();
        const [l, t, ri, b] = transformRect(el.x.baseVal.value, el.y.baseVal.value, el.width.baseVal.value, el.height.baseVal.value, pm);
        r = { left: l, top: t, right: ri, bottom: b, width: ri - l, height: b - t };
      } else {
        r = el.getBoundingClientRect();
      }
      rectCache.set(el, r);
    }
    return r;
  };
  for (const el of dom.querySelectorAll(SVG_LEAF_SELECTOR)) {
    if (!el.getBBox || el.closest("defs, clipPath, mask, pattern, symbol, marker")) continue;
    const cs = styleOf(el);
    if (parseFloat(cs.opacity) === 0) continue;
    const vis = el.style?.visibility || el.getAttribute("visibility");
    if (vis === "hidden" || vis === "collapse") continue;
    const r = el.getBoundingClientRect();
    if (r.width === 0 && r.height === 0) continue;
    let strokeX = 1, strokeY = 1;
    if (cs.stroke && cs.stroke !== "none") {
      let sw = parseFloat(cs.strokeWidth);
      if (cs.strokeWidth.endsWith("%") && Number.isFinite(sw)) {
        const owner = el.ownerSVGElement;
        const vb = owner?.viewBox?.baseVal;
        const vw = (vb && vb.width > 0) ? vb.width : (owner ? rectOf(owner).width : 0);
        const vh = (vb && vb.height > 0) ? vb.height : (owner ? rectOf(owner).height : 0);
        sw = (sw / 100) * Math.hypot(vw, vh) / Math.SQRT2;
      }
      if (Number.isFinite(sw) && sw > 0) {
        if (cs.vectorEffect === "non-scaling-stroke") {
          strokeX = 1 + sw;
          strokeY = 1 + sw;
        } else {
          const m = el.getScreenCTM?.();
          strokeX = 1 + sw * (m ? Math.hypot(m.a, m.c) : 1);
          strokeY = 1 + sw * (m ? Math.hypot(m.b, m.d) : 1);
        }
      }
    }
    let l = r.left - strokeX, t = r.top - strokeY, ri = r.right + strokeX, b = r.bottom + strokeY;
    let hidden = false;
    for (let anc = el; anc; anc = anc === dom ? null : anc.parentElement) {
      const acs = styleOf(anc);
      if (parseFloat(acs.opacity) === 0) { hidden = true; break; }
      if (anc !== el && (acs.overflowX !== "visible" || acs.overflowY !== "visible")) {
        const ar = rectOf(anc);
        if (acs.overflowX !== "visible") { l = Math.max(l, ar.left); ri = Math.min(ri, ar.right); }
        if (acs.overflowY !== "visible") { t = Math.max(t, ar.top); b = Math.min(b, ar.bottom); }
      }
      if (acs.clipPath && acs.clipPath !== "none") {
        const cb = svgClipBounds(dom, anc, acs.clipPath);
        if (cb) {
          l = Math.max(l, cb[0]); t = Math.max(t, cb[1]);
          ri = Math.min(ri, cb[2]); b = Math.min(b, cb[3]);
        }
      }
      if (l >= ri || t >= b) { hidden = true; break; }
    }
    if (hidden) continue;
    const sides = [box.left - l, box.top - t, ri - box.right, b - box.bottom];
    sides.forEach((side, i) => { if (side > 0) out[i] = Math.max(out[i], Math.ceil(side)); });
  }
  return out;
}

// Batch-level measure + height-sorted shelf-pack inside browser V8:
// 1. Build ALL items in the batch ONCE in #measure (1 reflow total!)
// 2. Sort by ACTUAL measured height descending (maximizes 1920x1080 packing density!)
// 3. Partition into packed atlas pages in memory; each __mountBatchPage(k) just appends pre-built DOM nodes!
let PACKED_PAGES = [];

function setAtlasSize(w, h) {
  for (const el of [atlasEl, document.body, document.documentElement]) {
    el.style.width = w + "px";
    el.style.height = h + "px";
  }
}

window.__clearAtlasPage = () => {
  atlasEl.textContent = "";
  setAtlasSize(ATLAS_W, ATLAS_H);
};

window.__prepareBatch = async (tuples) => {
  atlasEl.textContent = "";
  measureEl.textContent = "";
  setAtlasSize(ATLAS_W, ATLAS_H);
  PACKED_PAGES = [];
  if (tuples.length === 0) return 0;

  // Full-screen batch (1 item) - wrap in CANVAS_W x CANVAS_H box so inset:0 and % resolve to exact canvas size!
  if (tuples.length === 1 && tuples[0][8]) {
    const t = tuples[0];
    const { layers, imageUrls } = getFrameLayers(t[0], t[1]);
    const layer = layers[t[2]];
    const dom = buildDom(layer.vdom, imageUrls);
    let node = null;
    if (dom) {
      ownIds(dom);
      const box = document.createElement("div");
      box.style.position = "absolute";
      box.style.left = "0px";
      box.style.top = "0px";
      box.style.width = CANVAS_W + "px";
      box.style.height = CANVAS_H + "px";
      box.style.overflow = "hidden";
      if (layer.stageChild) {
        const stage = document.createElement("div");
        stage.className = "stage";
        stage.appendChild(dom);
        box.appendChild(stage);
      } else {
        box.appendChild(dom);
      }
      node = box;
    }
    PACKED_PAGES.push({
      nodes: node ? [node] : [],
      placements: [{ hash: t[3], src: [0, 0, CANVAS_W, CANVAS_H], elem: [CANVAS_W, CANVAS_H], pad: [0, 0, 0, 0] }],
      clipW: CANVAS_W,
      clipH: CANVAS_H,
    });
    return 1;
  }

  // Build & measure entire batch in ONE single reflow!
  const frag = document.createDocumentFragment();
  const built = [];
  for (let i = 0; i < tuples.length; i++) {
    const t = tuples[i];
    const { layers, imageUrls } = getFrameLayers(t[0], t[1]);
    const layer = layers[t[2]];
    if (!layer) continue;
    const dom = buildDom(layer.vdom, imageUrls);
    if (!dom) continue;
    ownIds(dom);
    const st = layer.vdom?.p?.style;
    const wrap = document.createElement("div");
    wrap.style.position = "absolute";
    wrap.style.left = "0px";
    wrap.style.top = "0px";
    const rawCbw = Number(layer.vdom?.p?.["data-plastic-cbw"]);
    const cbw = Number.isFinite(rawCbw) && rawCbw > 0 ? rawCbw : 0;
    const rawCbh = Number(layer.vdom?.p?.["data-plastic-cbh"]);
    const cbh = Number.isFinite(rawCbh) && rawCbh > 0 ? rawCbh : 0;
    const needsFullW = st && (
      st.inset != null || st.insetInline != null || st.insetInlineStart != null || st.insetInlineEnd != null ||
      st.right != null || (typeof st.width === "string" && st.width.includes("%")) ||
      (typeof st.left === "string" && st.left.includes("%"))
    );
    const needsFullH = st && (
      st.inset != null || st.insetBlock != null || st.insetBlockStart != null || st.insetBlockEnd != null ||
      st.bottom != null || (typeof st.height === "string" && st.height.includes("%")) ||
      (typeof st.top === "string" && st.top.includes("%")) ||
      (typeof st.maxHeight === "string" && st.maxHeight.includes("%")) ||
      (typeof st.minHeight === "string" && st.minHeight.includes("%")) ||
      (typeof st.writingMode === "string" && /vertical|sideways/i.test(st.writingMode))
    );
    wrap.style.width = cbw ? cbw + "px" : needsFullW ? CANVAS_W + "px" : "max-content";
    wrap.style.maxWidth = (cbw || needsFullW) ? "none" : CANVAS_W + "px";
    wrap.style.height = cbh ? cbh + "px" : needsFullH ? CANVAS_H + "px" : "max-content";
    wrap.appendChild(dom);
    frag.appendChild(wrap);
    built.push({ tuple: t, wrap, dom });
  }
  measureEl.appendChild(frag);
  // An image without a fixed height measures as zero until it is loaded
  await imagesReady(measureEl);

  const rects = built.map((b) => (b.dom.getBoundingClientRect ? b.dom.getBoundingClientRect() : b.wrap.getBoundingClientRect()));

  const items = [];
  const overflows = built.map((b, i) => svgOverflow(b.dom, rects[i]));
  for (let i = 0; i < built.length; i++) {
    const b = built[i];
    const r = rects[i];
    const ew = Math.max(1, Math.ceil(r.width));
    const eh = Math.max(1, Math.ceil(r.height));
    const off = (Math.abs(r.left) > 0.01 || Math.abs(r.top) > 0.01) ? [r.left, r.top] : null;
    const hash = b.tuple[3];
    const [padL, padT, padR, padB] = overflows[i].map((side, k) => Math.max(side, b.tuple[4 + k]));
    const slotW = Math.min(MAX_SIDE, ew + padL + padR);
    const slotH = Math.min(MAX_SIDE, eh + padT + padB);
    const [pL, pR] = clampPads(padL, padR, Math.max(0, slotW - ew));
    const [pT, pB] = clampPads(padT, padB, Math.max(0, slotH - eh));
    const slot = document.createElement("div");
    slot.style.position = "absolute";
    slot.style.width = slotW + "px";
    slot.style.height = slotH + "px";
    slot.style.overflow = "hidden";
    b.wrap.style.left = (pL - (off ? off[0] : 0)) + "px";
    b.wrap.style.top = (pT - (off ? off[1] : 0)) + "px";
    slot.appendChild(b.wrap);
    items.push({ slot, hash, ew, eh, slotW, slotH, pL, pT, pR, pB, off });
  }
  measureEl.textContent = "";

  // Sort by ACTUAL measured slotH desc, slotW desc for ultra-dense shelf packing!
  items.sort((a, b) => (b.slotH - a.slotH) || (b.slotW - a.slotW));

  // Best-fit multi-page shelf packing (tries existing open shelves on active pages before opening a new page!)
  const openPages = []; // { shelves: [{ y, h, x }], usedY, usedW, usedH, nodes, placements }
  for (let i = 0; i < items.length; i++) {
    const it = items[i];
    let placed = false;
    const makePlacement = (cx, cy) => {
      const pl = { hash: it.hash, src: [cx, cy, it.slotW, it.slotH], elem: [it.ew, it.eh], pad: [it.pL, it.pT, it.pR, it.pB] };
      if (it.off) pl.off = it.off;
      return pl;
    };
    const oversized = it.slotW > ATLAS_W || it.slotH > ATLAS_H;
    // Try fitting onto an existing shelf of any non-oversized open page (packing onto ATLAS_W x ATLAS_H!)
    for (let pi = 0; pi < openPages.length && !placed && !oversized; pi++) {
      const pg = openPages[pi];
      if (pg.oversized) continue;
      for (let si = 0; si < pg.shelves.length; si++) {
        const sh = pg.shelves[si];
        if (it.slotH <= sh.h && sh.x + it.slotW + GAP <= ATLAS_W) {
          const cx = sh.x, cy = sh.y;
          it.slot.style.left = cx + "px";
          it.slot.style.top = cy + "px";
          pg.nodes.push(it.slot);
          pg.placements.push(makePlacement(cx, cy));
          sh.x += it.slotW + GAP;
          pg.usedW = Math.max(pg.usedW, cx + it.slotW);
          pg.usedH = Math.max(pg.usedH, cy + it.slotH);
          placed = true;
          break;
        }
      }
      if (!placed && pg.usedY + it.slotH <= ATLAS_H) {
        const cx = GAP + it.slotW <= ATLAS_W ? GAP : 0;
        const cy = pg.usedY;
        it.slot.style.left = cx + "px";
        it.slot.style.top = cy + "px";
        pg.nodes.push(it.slot);
        pg.placements.push(makePlacement(cx, cy));
        pg.shelves.push({ y: cy, h: it.slotH, x: cx + it.slotW + GAP });
        pg.usedY += it.slotH + GAP;
        pg.usedW = Math.max(pg.usedW, cx + it.slotW);
        pg.usedH = Math.max(pg.usedH, cy + it.slotH);
        placed = true;
      }
    }
    if (!placed) {
      const pg = { shelves: [], usedY: GAP, usedW: 0, usedH: 0, nodes: [], placements: [], oversized };
      const cx = GAP + it.slotW <= ATLAS_W ? GAP : 0;
      const cy = GAP + it.slotH <= ATLAS_H ? GAP : 0;
      it.slot.style.left = cx + "px";
      it.slot.style.top = cy + "px";
      pg.nodes.push(it.slot);
      pg.placements.push(makePlacement(cx, cy));
      pg.shelves.push({ y: cy, h: it.slotH, x: cx + it.slotW + GAP });
      pg.usedY = cy + it.slotH + GAP;
      pg.usedW = cx + it.slotW;
      pg.usedH = cy + it.slotH;
      openPages.push(pg);
    }
  }
  for (let pi = 0; pi < openPages.length; pi++) {
    const pg = openPages[pi];
    pg.clipW = Math.max(2, (Math.ceil(pg.usedW) + 1) & ~1);
    pg.clipH = Math.max(2, (Math.ceil(pg.usedH) + 1) & ~1);
  }
  PACKED_PAGES = openPages;
  return PACKED_PAGES.length;
};

window.__mountBatchPage = async (pageIdx) => {
  atlasEl.textContent = "";
  const pg = PACKED_PAGES[pageIdx];
  if (!pg) return { placements: [], clipW: 2, clipH: 2 };
  const frag = document.createDocumentFragment();
  for (let i = 0; i < pg.nodes.length; i++) frag.appendChild(pg.nodes[i]);
  atlasEl.appendChild(frag);
  setAtlasSize(Math.max(ATLAS_W, pg.clipW), Math.max(ATLAS_H, pg.clipH));
  await imagesReady(atlasEl);
  const res = { placements: pg.placements, clipW: pg.clipW, clipH: pg.clipH };
  PACKED_PAGES[pageIdx] = null; // release DOM nodes immediately after screenshot
  return res;
};
</script></body></html>`;
}

// Pages are canvas sized. A layer larger than the canvas gets a larger page for its one screenshot.
// Oversized screenshots are serialized so multiple pages do not hold giant framebuffers at once.
let oversizedShotTail = Promise.resolve();
export async function captureAtlasPage(cdp, clipW, clipH, width, height, onReset = null) {
  const grow = clipW > width || clipH > height;
  const runCapture = async () => {
    const metrics = (w, h) => cdp.send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });
    if (grow) await metrics(Math.max(width, clipW), Math.max(height, clipH));
    let ok = false;
    try {
      const { data } = await cdp.send("Page.captureScreenshot", {
        format: "png",
        optimizeForSpeed: true,
        captureBeyondViewport: false,
        clip: { x: 0, y: 0, width: clipW, height: clipH, scale: 1 },
      });
      ok = true;
      return data;
    } finally {
      if (grow) {
        const reset = async () => {
          await metrics(width, height);
          if (onReset) await onReset();
        };
        if (ok) await reset();
        else await reset().catch(() => {});
      }
    }
  };
  if (!grow) return runCapture();
  const next = oversizedShotTail.then(runCapture, runCapture);
  oversizedShotTail = next.catch(() => {});
  return next;
}

// Full-canvas frames are about 1 MB each, so a minute of video leaves gigabytes behind. Keeps the
// newest 4 GiB for quick re-exports. A running export may still read anything used in the last hour.
export async function pruneFrames(dir, maxBytes = 4 * 1024 ** 3, inUseMs = 3_600_000) {
  let names;
  try {
    names = await readdir(dir);
  } catch (err) {
    if (err?.code === "ENOENT") return;
    throw err;
  }
  const files = [];
  for (const name of names) {
    const file = path.join(dir, name);
    const info = await stat(file).catch(() => null);
    if (info?.isFile()) files.push({ file, size: info.size, used: info.mtimeMs });
  }
  files.sort((a, b) => b.used - a.used);
  const cutoff = Date.now() - inUseMs;
  let total = 0;
  for (const { file, size, used } of files) {
    if (total + size > maxBytes && used < cutoff) {
      await rm(file, { force: true });
    } else {
      total += size;
    }
  }
}

// Fast multi-page GPU fallback for clips that cannot use VDOM layer decomposition
// (e.g., Canvas/WebGL/Lottie/p5/mix-blend-mode/backdrop-filter/non-hoistable video).
async function renderFallbackChains({
  fallbackClipEntries,
  width,
  height,
  cacheDir,
  fontB64,
  browserPath,
  workers,
  browserSalt,
}) {
  const fallbackDir = path.join(cacheDir, "fallback");
  await mkdir(fallbackDir, { recursive: true });
  await pruneFrames(fallbackDir);
  const frameToPng = new Map(); // timeline_frame -> PathBuf
  if (fallbackClipEntries.length === 0) return frameToPng;
  const startedAt = Date.now();

  const ENTRY = `import Graphic from "graphic";
import { createRoot } from "react-dom/client";
import { flushSync } from "react-dom";
import { errors, exactDrawInputs, prepareFrame, settle } from "./runtime/core.js";
let frameKey = 0;
let lastDrawInputs = null;
window.__render = async (props, canReuse) => {
  errors.length = 0;
  const input = Graphic(props);
  const tree = prepareFrame(input, ++frameKey);
  const drawInputs = exactDrawInputs(input);
  if (canReuse && drawInputs !== null && drawInputs === lastDrawInputs && errors.length === 0) return "reuse";
  flushSync(() => root.render(tree));
  await settle();
  if (errors.length) throw new Error(errors.join(" | "));
  lastDrawInputs = drawInputs;
  return drawInputs !== null ? "comparable" : null;
};
const root = createRoot(document.getElementById("stage"));
`;

  const gpuArgs = [`--window-size=${width},${height}`, "--enable-unsafe-swiftshader", "--disable-frame-rate-limit", "--disable-gpu-vsync"];
  const nBrowsers = Math.min(Math.max(workers, 1), 4, fallbackClipEntries.length);
  const browsers = await Promise.all(
    Array.from({ length: nBrowsers }, () => chromium.launch({ executablePath: browserPath, headless: true, args: gpuArgs })),
  );

  let nextClip = 0;
  try {
    await Promise.all(browsers.map(async (browser) => {
      while (true) {
        const idx = nextClip++;
        if (idx >= fallbackClipEntries.length) break;
        const { clip, jobs } = fallbackClipEntries[idx];
        const res = await build({
          stdin: { contents: ENTRY, resolveDir: here, sourcefile: "entry.tsx", loader: "tsx" },
          bundle: true, write: false, format: "iife", jsx: "automatic", platform: "browser",
          alias: { "plastic/motion": path.join(here, "motion", "index.jsx") },
          minify: false, nodePaths: [path.join(here, "node_modules")],
          define: { "process.env.NODE_ENV": '"production"' }, logLevel: "silent",
          plugins: [{
            name: "clip",
            setup(b) {
              b.onResolve({ filter: /^graphic$/ }, () => ({ path: "graphic", namespace: "clip" }));
              b.onResolve({ filter: RUNTIME_PACKAGES, namespace: "clip" }, (a) => ({
                path: path.join(here, "runtime", (a.path === "@react-three/fiber" ? "r3f" : a.path.split("/")[1]) + ".jsx"),
              }));
              b.onLoad({ filter: /.*/, namespace: "clip" }, async () => {
                const tr = await transform(clip.source, {
                  loader: "tsx", jsx: "automatic",
                  define: {
                    Math: "__plasticMath", Date: "__plasticDate", globalThis: "__plasticGlobal",
                    window: "undefined", document: "undefined", performance: "undefined", fetch: "undefined",
                    setTimeout: "undefined", clearTimeout: "undefined", setInterval: "undefined", clearInterval: "undefined",
                    requestAnimationFrame: "undefined", cancelAnimationFrame: "undefined",
                  },
                });
                return {
                  contents: `const __plasticMath = Object.create(null, Object.getOwnPropertyDescriptors(Math));
Object.defineProperty(__plasticMath, "random", {value: () => { throw new Error("Math.random is not available in code clips"); }});
const __plasticDate = function () { throw new Error("Date is not available in code clips"); };
const __plasticGlobal = Object.freeze(Object.assign(Object.create(null), {Math: __plasticMath, Date: __plasticDate}));
${tr.code}`,
                  loader: "js", resolveDir: here,
                };
              });
            },
          }],
        });
        const assetMap = {};
        for (const [name, a] of Object.entries(clip.assets ?? {})) {
          if (a.is_video) {
            assetMap[name] = { url: BLANK_PNG, width: a.width, height: a.height, kind: "video", duration: a.duration ?? 0 };
          } else {
            const bytes = await readFile(a.path);
            const mime = MIME[path.extname(a.path).toLowerCase()] ?? "image/png";
            assetMap[name] = { url: `data:${mime};base64,${bytes.toString("base64")}`, width: a.width, height: a.height, kind: "image" };
          }
        }
        const js = res.outputFiles[0].text;
        const fonts = userFonts(clip.source);
        const html = `<!doctype html><html><head><meta charset="utf-8"><style>
@font-face{font-family:Inter;src:url(data:font/woff2;base64,${fontB64}) format("woff2");font-weight:100 900}
${fonts.css}
html,body{margin:0;background:transparent;width:${width}px;height:${height}px;overflow:hidden}
body{font-family:Inter,sans-serif;color:white}
#stage{width:${width}px;height:${height}px;position:relative}#stage>*{box-sizing:border-box}
</style></head><body><div id="stage"></div><script>${js.replace(/<\/script/gi, "<\\/script")}</script></body></html>`;

        const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 1 });
        await page.route("**/*", fonts.serve);
        await page.setContent(html);
        await page.evaluate(async () => {
          await document.fonts.load("500 16px Inter");
          await Promise.all([...document.fonts].map((face) => face.load().catch(() => {})));
          await document.fonts.ready;
        });
        const cdp = await page.context().newCDPSession(page);
        await cdp.send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });

        const clipSalt = sha256Hex(`${RENDERER_SALT}|fallback|${browserSalt}|${width}x${height}|${FPS}|${assetsSig(clip.assets)}|${clip.source}`);
        let lastPngPath = null;
        for (const job of jobs) {
          const outPath = path.join(fallbackDir, `${clipSalt}-${Math.round(job.time_secs * 1e6)}.png`);
          if (hasValidPngSignature(outPath)) {
            await utimes(outPath, new Date(), new Date()).catch(() => {});
            frameToPng.set(job.timeline_frame, outPath);
            lastPngPath = outPath;
            continue;
          }
          const props = { time: job.time_secs, frame: frameAt(job.time_secs), fps: FPS, width, height, assets: assetMap };
          const drawResult = await page.evaluate(({ props, canReuse }) => window.__render(props, canReuse), {
            props, canReuse: lastPngPath !== null,
          });
          if (drawResult === "reuse" && lastPngPath) {
            frameToPng.set(job.timeline_frame, lastPngPath);
            continue;
          }
          await page.evaluate(async () => {
            if (document.images.length > 0) {
              await Promise.all([...document.images].map((img) => img.decode().catch(() => {})));
            }
            if (document.querySelector("canvas")) {
              await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
            }
          });
          const { data } = await cdp.send("Page.captureScreenshot", {
            format: "png", optimizeForSpeed: true, captureBeyondViewport: false,
            clip: { x: 0, y: 0, width, height, scale: 1 },
          });
          await atomicWriteFile(outPath, Buffer.from(data, "base64"));
          lastPngPath = outPath;
          frameToPng.set(job.timeline_frame, outPath);
        }
        await page.close();
      }
    }));
  } finally {
    await Promise.all(browsers.map((b) => b.close().catch(() => {})));
  }
  // A long render can leave early frames close to the prune window before Rust decodes them.
  if (Date.now() - startedAt > 60_000) {
    const now = new Date();
    for (const file of new Set(frameToPng.values())) {
      await utimes(file, now, now).catch(() => {});
    }
  }
  return frameToPng;
}

function qf(v, step, exactMode) {
  if (exactMode || step <= 0 || typeof v !== "number" || !Number.isFinite(v)) return v;
  const q = Math.round(v / step) * step;
  return Object.is(q, -0) ? 0 : +q.toFixed(6);
}

function fmtHashNum(v, exactMode, digits = 4) {
  return exactMode ? v.toFixed(digits) : String(v);
}

function buildFrameObj(f, layerPlacements, internAtlas, exactMode) {
  const layers = [];
  const videoHoles = [];
  const hashParts = [f.opaqueBg ? f.opaqueBg.join(",") : "none"];
  for (let vi = 0; vi < f.videoHoles.length; vi++) {
    const vh = f.videoHoles[vi];
    const boxRect = [
      qf(vh.box_rect[0], 0.25, exactMode),
      qf(vh.box_rect[1], 0.25, exactMode),
      qf(vh.box_rect[2], 0.25, exactMode),
      qf(vh.box_rect[3], 0.25, exactMode),
    ];
    const imgRect = [
      qf(vh.img_rect[0], 0.25, exactMode),
      qf(vh.img_rect[1], 0.25, exactMode),
      qf(vh.img_rect[2], 0.25, exactMode),
      qf(vh.img_rect[3], 0.25, exactMode),
    ];
    const borderRadius = qf(vh.border_radius, 0.25, exactMode);
    const opacity = Math.min(1, Math.max(0, qf(vh.opacity, 0.004, exactMode)));
    const ring = vh.ring
      ? [
        qf(vh.ring[0], 0.004, exactMode),
        qf(vh.ring[1], 0.004, exactMode),
        qf(vh.ring[2], 0.004, exactMode),
        Math.min(1, Math.max(0, qf(vh.ring[3], 0.004, exactMode))),
        qf(vh.ring[4], 0.25, exactMode),
      ]
      : null;
    const shadow = vh.shadow
      ? [
        qf(vh.shadow[0], 0.25, exactMode),
        qf(vh.shadow[1], 0.25, exactMode),
        qf(vh.shadow[2], 0.25, exactMode),
        qf(vh.shadow[3], 0.25, exactMode),
        qf(vh.shadow[4], 0.004, exactMode),
        qf(vh.shadow[5], 0.004, exactMode),
        qf(vh.shadow[6], 0.004, exactMode),
        Math.min(1, Math.max(0, qf(vh.shadow[7], 0.004, exactMode))),
      ]
      : null;
    videoHoles.push({
      asset_name: vh.asset_name,
      box_rect: boxRect,
      img_rect: imgRect,
      border_radius: borderRadius,
      flip_x: vh.flip_x,
      lut_17: vh.lut_17,
      opacity,
      z_order: vh.z_order,
      ...(ring ? { ring } : {}),
      ...(shadow ? { shadow } : {}),
    });
    hashParts.push(
      `V:${vh.asset_name}:${boxRect.join(",")}:${imgRect.join(",")}:${borderRadius}:${vh.flip_x ? 1 : 0}:${fmtHashNum(opacity, exactMode, 4)}:${vh.z_order}:${ring ? ring.join(",") : ""}:${shadow ? shadow.join(",") : ""}`,
    );
  }
  for (let li = 0; li < f.layerRefs.length; li++) {
    const [hash, posX, posY, parentMatOrNull, localGpu, opacity, blurPx, clipInsetSpec, zOrder, clipRectRaw, maskRadialRaw] = f.layerRefs[li];
    const pl = layerPlacements.get(hash);
    if (!pl) continue;
    const atlasId = internAtlas(pl.atlasPath);
    const effPosX = posX + (pl.off ? pl.off[0] : 0);
    const effPosY = posY + (pl.off ? pl.off[1] : 0);
    const [elemW, elemH] = pl.elem;
    const [padL, padT] = pl.pad;
    const dstW = pl.src[2];
    const dstH = pl.src[3];
    const dstRect = [
      qf(effPosX - padL, 0.25, exactMode),
      qf(effPosY - padT, 0.25, exactMode),
      dstW,
      dstH,
    ];
    const rawMat = resolveLayerMatrix(parentMatOrNull ?? IDENTITY_MAT, localGpu, effPosX, effPosY, elemW, elemH);
    const mat = [
      qf(rawMat[0], 0.00025, exactMode),
      qf(rawMat[1], 0.00025, exactMode),
      qf(rawMat[2], 0.00025, exactMode),
      qf(rawMat[3], 0.00025, exactMode),
      qf(rawMat[4], 0.25, exactMode),
      qf(rawMat[5], 0.25, exactMode),
    ];
    const qOpacity = Math.min(1, Math.max(0, qf(opacity, 0.004, exactMode)));
    const qBlur = Math.max(0, qf(blurPx, 0.15, exactMode));
    const rawClip = resolveClipInset(clipInsetSpec, elemW, elemH, pl.pad);
    const clipInset = rawClip
      ? [
        qf(rawClip[0], 0.25, exactMode),
        qf(rawClip[1], 0.25, exactMode),
        qf(rawClip[2], 0.25, exactMode),
        qf(rawClip[3], 0.25, exactMode),
      ]
      : null;
    const clipRect = clipRectRaw
      ? [
        qf(clipRectRaw[0], 0.25, exactMode),
        qf(clipRectRaw[1], 0.25, exactMode),
        qf(clipRectRaw[2], 0.25, exactMode),
        qf(clipRectRaw[3], 0.25, exactMode),
        qf(clipRectRaw[4], 0.25, exactMode),
      ]
      : null;
    const maskRadial = maskRadialRaw
      ? [
        qf(maskRadialRaw[0], 0.25, exactMode),
        qf(maskRadialRaw[1], 0.25, exactMode),
        qf(maskRadialRaw[2], 0.25, exactMode),
        qf(maskRadialRaw[3], 0.25, exactMode),
        qf(maskRadialRaw[4], 0.001, exactMode),
        qf(maskRadialRaw[5], 0.001, exactMode),
      ]
      : null;
    layers.push({
      atlas_id: atlasId,
      src_rect: pl.src,
      dst_rect: dstRect,
      transform: mat,
      opacity: qOpacity,
      clip_inset: clipInset,
      ...(clipRect ? { clip_rect: clipRect } : {}),
      ...(maskRadial ? { mask_radial: maskRadial } : {}),
      blur_px: qBlur,
      z_order: zOrder,
    });
    // The atlas file name is its content hash: a redrawn atlas (e.g. after a RENDERER_SALT bump)
    // must change state_hash so export resume does not reuse segments encoded from the old pixels.
    hashParts.push(
      `L:${hash}:${path.basename(pl.atlasPath)}:${pl.src.join(",")}:${dstRect.join(",")}:${mat.map((v) => fmtHashNum(v, exactMode, 4)).join(",")}:${fmtHashNum(qOpacity, exactMode, 4)}:${clipInset ? clipInset.map((v) => fmtHashNum(v, exactMode, 2)).join(",") : ""}:${clipRect ? clipRect.join(",") : ""}:${maskRadial ? maskRadial.join(",") : ""}:${fmtHashNum(qBlur, exactMode, 2)}:${zOrder}`,
    );
  }
  return {
    state_hash: stateHash53(hashParts.join("|")),
    opaque_bg: f.opaqueBg,
    video_holes: videoHoles,
    layers,
    fallback_png: null,
  };
}

function makeSpillWriter(filePath) {
  const ws = createWriteStream(filePath, { highWaterMark: 512 * 1024 });
  let buf = "";
  const flushChunk = (str) => new Promise((resolve, reject) => {
    ws.once("error", reject);
    if (ws.write(str)) {
      ws.off("error", reject);
      resolve();
    } else {
      ws.once("drain", () => {
        ws.off("error", reject);
        resolve();
      });
    }
  });
  return {
    path: filePath,
    pushRaw(str) {
      if (!str) return null;
      buf += str;
      if (buf.length >= 256 * 1024) {
        const out = buf;
        buf = "";
        return flushChunk(out);
      }
      return null;
    },
    async close() {
      if (buf.length > 0) {
        const out = buf;
        buf = "";
        await flushChunk(out);
      }
      await new Promise((resolve, reject) => {
        ws.on("error", reject);
        ws.end(resolve);
      });
    },
  };
}

// Prepass children still running, with their spill files. A cancel (SIGINT from Rust), a sibling's
// failure or any exit kills them and removes their spills, so none outlive this process.
const livePrepass = new Set();
function killLivePrepass() {
  for (const run of livePrepass) {
    run.child.kill("SIGKILL");
    for (const p of run.spillPaths) {
      try { unlinkSync(p); } catch {}
    }
  }
}
process.on("exit", killLivePrepass);

// Evaluates user TSX in a child `node --permission` process that may only read tools/code-render:
// no fs writes, child processes, workers, addons or network, and an empty environment. Its NDJSON
// output goes to spill files the parent opens and passes as inherited fds 3.., which bypass the
// permission model by design, so the child can write nowhere else.
async function runSandboxedPrepass(input, spillPrefix, workerIdx) {
  const nOut = input.segments ? input.segments.length : 1;
  const spillPaths = Array.from({ length: nOut }, (_, s) => input.segments
    ? `${spillPrefix}.w${workerIdx}.seg_${String(s).padStart(3, "0")}.ndjson`
    : `${spillPrefix}.w${workerIdx}.flat.ndjson`);
  const fds = spillPaths.map((p) => openSync(p, "w"));
  let run = null;
  try {
    const child = spawn(process.execPath, [
      "--permission",
      `--allow-fs-read=${here}`,
      "--max-old-space-size=192",
      path.join(here, "prepass-worker.mjs"),
    ], { env: {}, stdio: ["pipe", "pipe", "pipe", ...fds] });
    run = { child, spillPaths };
    livePrepass.add(run);
    if (livePrepass.size === 1) for (const sig of ["SIGINT", "SIGTERM"]) process.on(sig, killLivePrepass);
    const out = [];
    const err = [];
    child.stdout.on("data", (c) => out.push(c));
    child.stderr.on("data", (c) => err.push(c));
    const exited = new Promise((resolve, reject) => {
      child.on("error", reject);
      child.on("close", (code, signal) => resolve({ code, signal }));
    });
    child.stdin.on("error", () => {});
    child.stdin.end(JSON.stringify(input));
    const { code, signal } = await exited;
    if (code !== 0) {
      const tail = Buffer.concat(err).toString("utf8").trim().slice(-4000);
      throw new Error(`prepass worker ${workerIdx} failed (${signal ?? `exit ${code}`})${tail ? `: ${tail}` : ""}`);
    }
    const nonEmpty = fds.map((fd) => fstatSync(fd).size > 0);
    await Promise.all(spillPaths.filter((_, i) => !nonEmpty[i]).map((p) => unlink(p).catch(() => {})));
    return { msg: JSON.parse(Buffer.concat(out).toString("utf8")), spillPaths, nonEmpty };
  } catch (error) {
    await Promise.all(spillPaths.map((p) => unlink(p).catch(() => {})));
    throw error;
  } finally {
    for (const fd of fds) closeSync(fd);
    if (run && livePrepass.delete(run) && livePrepass.size === 0) {
      for (const sig of ["SIGINT", "SIGTERM"]) process.off(sig, killLivePrepass);
    }
  }
}

// Timeline-ordered contiguous batching for 99.9% GPU atlas cache locality:
// 1. Full-screen / giant single-page layers get 1-item batches (and dedup across segments via batchKey).
// 2. Non-full-screen layers are sorted strictly chronologically by (chainIdx, time, layerIdx) and
//    packed into contiguous time-window batches (~4 atlas pages per batch) so every layer visible on
//    the same frame lands in the same 1-3 atlases (<= 20 MiB active working set per segment!).
function sortAndBatchLayers(layers, batchSize, canvasArea = 1920 * 1080) {
  const full = [];
  const normal = [];
  const estArea = (l) => (l.estW > 0 && l.estH > 0) ? l.estW * l.estH : 40000;
  const cmpTime = (a, b) =>
    (a.chainIdx - b.chainIdx) ||
    (a.time - b.time) ||
    (a.layerIdx - b.layerIdx) ||
    a.hash.localeCompare(b.hash);

  for (const l of layers) {
    const area = estArea(l);
    if (l.fullScreen || area >= canvasArea * 0.78) full.push(l);
    else normal.push(l);
  }
  full.sort(cmpTime);
  normal.sort(cmpTime);

  const batches = [];
  for (const l of full) batches.push([l]);

  const maxAreaPerBatch = canvasArea * 10;
  let cur = [];
  let curArea = 0;
  for (let i = 0; i < normal.length; i++) {
    const l = normal[i];
    const area = estArea(l);
    if (cur.length > 0 && (cur.length >= batchSize || curArea + area > maxAreaPerBatch)) {
      batches.push(cur);
      cur = [];
      curArea = 0;
    }
    cur.push(l);
    curArea += area;
  }
  if (cur.length > 0) batches.push(cur);
  return batches;
}

async function run(manifest) {
  const t0 = performance.now();
  // `--permission` blocks sockets only on Node versions that know `--allow-net` (25+). Without it,
  // fail so the export falls back to the legacy path instead of running user code with network.
  if (!process.allowedNodeEnvironmentFlags.has("--allow-net")) {
    throw new Error(`FAST_CODE_UNSUPPORTED_NODE: the prepass sandbox needs Node 25 or later, found ${process.version}`);
  }
  const { width, height, cacheDir, clips, jobs, outPlan } = manifest;
  FPS = Number(manifest.fps) || 0;
  const segments = Array.isArray(manifest.segments) && manifest.segments.length > 0 ? manifest.segments : null;
  const hasSegments = segments !== null;
  const skipMergedPlan = Boolean(manifest.skipMergedPlan) && hasSegments;
  const workers = Math.max(1, Number(manifest.workers ?? 2));
  const exactMode = process.env.PLASTIC_CODE_EXACT !== "0";
  const quantizePx = exactMode ? 0 : 0.05;
  const browserInfo = resolveBrowser({ discover: true });
  const browserPath = browserInfo.path;
  const atlasesDir = path.join(cacheDir, "atlases");
  const plansDir = path.join(cacheDir, "plans");
  await Promise.all([mkdir(atlasesDir, { recursive: true }), mkdir(plansDir, { recursive: true })]);

  const segPlanFilename = (planKey, segIdx) => path.join(plansDir, `${planKey}.seg_${String(segIdx).padStart(3, "0")}.json`);

  if (!jobs || jobs.length === 0) {
    const emptyPlan = { atlases: [], frames: {} };
    if (hasSegments) {
      const emptyKey = sha256Hex(`empty|${segments.map((s) => `${s[0]}-${s[1]}`).join(",")}`).slice(0, 16);
      for (let s = 0; s < segments.length; s++) {
        const sp = segPlanFilename(emptyKey, s);
        await atomicWriteFile(sp, JSON.stringify(emptyPlan));
        emit({ event: "segment_ready", seg_idx: s, plan_path: sp });
      }
    }
    if (outPlan && !skipMergedPlan) await atomicWriteFile(outPlan, JSON.stringify(emptyPlan));
    emit({ ok: true, done: true, planPath: skipMergedPlan ? null : (outPlan ?? null), ...(outPlan || skipMergedPlan ? {} : { plan: emptyPlan }), stats: { totalMs: 0, atlases: 0, cacheHits: 0, rendered: 0 } });
    return;
  }

  // 0. Instant whole-plan / segment-plan resume cache check (<200ms when exact same export jobs + clips + atlases exist!)
  // Fonts from `plastic fonts install` that the graphics name, as render.mjs registers them. Their
  // bytes are in the salt, so installing or replacing one never reuses atlases drawn without it.
  const { css: fontFacesCss, serve: serveFonts } = userFonts(clips.map((c) => c.source).join("\n"));
  const browserSalt = sha256Hex(`${RENDERER_SALT}|${width}x${height}|${quantizePx}|${exactMode ? "exact" : "q25"}|${browserPath}|${browserVersionTag(browserPath)}|${fileSig(fontPath)}|${sha256Hex(fontFacesCss)}`).slice(0, 12);
  const planHasher = createHash("sha256");
  planHasher.update(`${browserSalt}|${FPS}|${clips.length}|${jobs.length}|`);
  if (hasSegments) {
    planHasher.update(`segs:${segments.map((s) => `${s[0]}-${s[1]}`).join(",")}|`);
  }
  for (let i = 0; i < clips.length; i++) {
    planHasher.update(clips[i].source);
    planHasher.update("\0");
    planHasher.update(assetsSig(clips[i].assets));
    planHasher.update("\0");
  }
  for (let i = 0; i < jobs.length; i++) {
    const j = jobs[i];
    planHasher.update(`${j.timeline_frame},${j.clip_idx},${j.time_secs};`);
  }
  const planKey = planHasher.digest("hex").slice(0, 32);
  const cachedPlanPath = path.join(plansDir, `${planKey}.plan.json`);
  const cachedMetaPath = path.join(plansDir, `${planKey}.meta.json`);
  const cachedSegsMetaPath = path.join(plansDir, `${planKey}.segs.meta.json`);

  if (hasSegments && existsSync(cachedSegsMetaPath)) {
    try {
      const meta = JSON.parse(readFileSync(cachedSegsMetaPath, "utf8"));
      if (
        Array.isArray(meta.segPlans) &&
        meta.segPlans.length === segments.length &&
        meta.segPlans.every((sp) => existsSync(sp.planPath))
      ) {
        const allAtlases = new Set();
        const allFallbacks = new Set();
        let allValid = true;
        for (const sp of meta.segPlans) {
          for (const a of sp.atlases ?? []) allAtlases.add(a);
          if ((meta.fallbackChains ?? 0) > 0 && !Array.isArray(sp.fallbackPngs)) {
            allValid = false;
            break;
          }
          for (const f of sp.fallbackPngs ?? []) allFallbacks.add(f);
        }
        for (const p of allAtlases) {
          if (!allValid || !hasValidPngSignature(p)) { allValid = false; break; }
        }
        for (const p of allFallbacks) {
          if (!allValid || !hasValidPngSignature(p)) { allValid = false; break; }
        }
        if (allValid && (skipMergedPlan || !outPlan || existsSync(cachedPlanPath))) {
          const now = new Date();
          for (const p of allFallbacks) {
            await utimes(p, now, now).catch(() => {});
          }
          for (const sp of meta.segPlans) {
            emit({ event: "segment_ready", seg_idx: sp.segIdx, plan_path: sp.planPath });
          }
          if (!skipMergedPlan && outPlan && outPlan !== cachedPlanPath && existsSync(cachedPlanPath)) {
            const tmp = `${outPlan}.tmp.${process.pid}`;
            await copyFile(cachedPlanPath, tmp);
            await rename(tmp, outPlan);
          }
          const totalMs = performance.now() - t0;
          emit({ event: "progress", done: jobs.length, total: jobs.length, phase: "done" });
          emit({
            ok: true,
            done: true,
            planPath: skipMergedPlan ? null : (outPlan ?? cachedPlanPath),
            stats: {
              totalMs: +totalMs.toFixed(1),
              transpileMs: 0,
              prepassMs: 0,
              chromeInitMs: 0,
              chromeRenderMs: 0,
              assembleMs: 0,
              totalJobs: jobs.length,
              uniqueChains: meta.uniqueChains ?? 0,
              fallbackChains: meta.fallbackChains ?? 0,
              uniqueLayers: meta.uniqueLayers ?? 0,
              totalAtlases: allAtlases.size,
              renderedAtlasPages: 0,
              cacheHitBatches: meta.totalBatches ?? 0,
              totalBatches: meta.totalBatches ?? 0,
              planCacheHit: true,
              browserPath,
            },
          });
          return;
        }
      }
    } catch {
      // Fall through to normal path on corrupt segment cache
    }
  } else if (!hasSegments && existsSync(cachedPlanPath) && existsSync(cachedMetaPath)) {
    try {
      const meta = JSON.parse(readFileSync(cachedMetaPath, "utf8"));
      const fallbacks = Array.isArray(meta.fallbackPngs) ? meta.fallbackPngs : ((meta.fallbackChains ?? 0) > 0 ? null : []);
      if (
        Array.isArray(meta.atlases) &&
        fallbacks !== null &&
        meta.atlases.every((p) => hasValidPngSignature(p)) &&
        fallbacks.every((p) => hasValidPngSignature(p))
      ) {
        const now = new Date();
        for (const p of fallbacks) {
          await utimes(p, now, now).catch(() => {});
        }
        if (outPlan && outPlan !== cachedPlanPath) {
          const tmp = `${outPlan}.tmp.${process.pid}`;
          await copyFile(cachedPlanPath, tmp);
          await rename(tmp, outPlan);
        }
        const totalMs = performance.now() - t0;
        emit({ event: "progress", done: jobs.length, total: jobs.length, phase: "done" });
        emit({
          ok: true,
          done: true,
          planPath: outPlan ?? cachedPlanPath,
          ...(outPlan ? {} : { plan: JSON.parse(readFileSync(cachedPlanPath, "utf8")) }),
          stats: {
            totalMs: +totalMs.toFixed(1),
            transpileMs: 0,
            prepassMs: 0,
            chromeInitMs: 0,
            chromeRenderMs: 0,
            assembleMs: 0,
            totalJobs: jobs.length,
            uniqueChains: meta.uniqueChains ?? 0,
            fallbackChains: meta.fallbackChains ?? 0,
            uniqueLayers: meta.uniqueLayers ?? 0,
            totalAtlases: meta.atlases.length,
            renderedAtlasPages: 0,
            cacheHitBatches: meta.totalBatches ?? 0,
            totalBatches: meta.totalBatches ?? 0,
            planCacheHit: true,
            browserPath,
          },
        });
        return;
      }
    } catch {
      // Fall through to normal path on corrupt plan cache
    }
  }

  emit({ event: "progress", done: 0, total: jobs.length, phase: "prepass" });

  // 1. Deduplicate identical TSX sources (+ image asset signatures) across clips (e.g. 135 -> 15 chains!)
  const imageCache = new Map(); // path -> { dataUrl, sha }
  async function loadImageAsset(filePath) {
    if (imageCache.has(filePath)) return imageCache.get(filePath);
    const bytes = await readFile(filePath);
    const mime = MIME[path.extname(filePath).toLowerCase()] ?? "image/png";
    const entry = {
      dataUrl: `data:${mime};base64,${bytes.toString("base64")}`,
      sha: createHash("sha256").update(bytes).digest("hex").slice(0, 16),
    };
    imageCache.set(filePath, entry);
    return entry;
  }

  const chainMap = new Map(); // dedupKey -> chain
  const clipToChain = new Array(clips.length);

  for (let ci = 0; ci < clips.length; ci++) {
    const clip = clips[ci];
    const imageUrls = {};
    const imageHashes = [];
    const assetsMeta = {};
    for (const [name, a] of Object.entries(clip.assets ?? {})) {
      assetsMeta[name] = { is_video: !!a.is_video, width: a.width, height: a.height, duration: a.duration ?? 0 };
      if (!a.is_video && a.path) {
        const img = await loadImageAsset(a.path);
        imageUrls[name] = img.dataUrl;
        imageHashes.push(`${name}=${img.sha}`);
      }
    }
    imageHashes.sort();
    const imageHashSalt = imageHashes.join(",");
    const assetShape = Object.entries(assetsMeta).sort(([a], [b]) => a.localeCompare(b))
      .map(([k, v]) => `${k}:${v.is_video ? "v" : "i"}:${v.width}x${v.height}`).join("|");
    const dedupKey = `${clip.source}\0${assetShape}\0${imageHashSalt}`;

    let chain = chainMap.get(dedupKey);
    if (!chain) {
      const findings = lint(clip.source);
      if (findings.length > 0) throw new Error(findings.join("\n"));
      const fastEligible = !hasUnsupportedFastImport(clip.source);
      chain = {
        chainIdx: chainMap.size,
        source: clip.source,
        assetsMeta,
        imageUrls,
        imageHashSalt,
        fastEligible,
        compiledCode: null,
        jobs: [],
        clipIndices: [],
      };
      chainMap.set(dedupKey, chain);
    }
    chain.clipIndices.push(ci);
    clipToChain[ci] = chain;
  }

  for (const job of jobs) {
    const chain = clipToChain[job.clip_idx];
    if (chain) chain.jobs.push(job);
  }

  const fastChains = [...chainMap.values()].filter((c) => c.fastEligible && c.jobs.length > 0);
  const fallbackChainSet = new Set([...chainMap.values()].filter((c) => !c.fastEligible && c.jobs.length > 0));

  // 2. Transpile every unique fast TSX chain ONCE via esbuild.transform
  const tTranspile0 = performance.now();
  await Promise.all(fastChains.map(async (c) => {
    const tr = await transform(c.source, {
      loader: "tsx",
      jsx: "transform",
      jsxFactory: "jsx",
      jsxFragment: "Fragment",
      format: "cjs",
      define: {
        Math: "__plasticMath",
        Date: "__plasticDate",
        globalThis: "__plasticGlobal",
        window: "undefined",
        document: "undefined",
        performance: "undefined",
        fetch: "undefined",
        setTimeout: "undefined",
        clearTimeout: "undefined",
        setInterval: "undefined",
        clearInterval: "undefined",
        requestAnimationFrame: "undefined",
        cancelAnimationFrame: "undefined",
      },
    });
    c.compiledCode = tr.code;
  }));
  const transpileMs = performance.now() - tTranspile0;

  // 3. Pure-Node VDOM Pre-Pass across <=4 bounded worker_threads BEFORE launching Chrome!
  //    Running pre-pass first and terminating workers before Chrome spawns prevents
  //    Node (~500 MiB) + Chrome (~1.8-2.2 GiB) memory stacking, keeping combined footprint <= 2.2-2.5 GiB!
  const tPre0 = performance.now();
  const numPreWorkers = Math.min(Math.max(1, fastChains.length), Math.min(4, os.cpus().length));
  const buckets = Array.from({ length: numPreWorkers }, () => []);
  const sortedChains = [...fastChains].sort((a, b) => b.jobs.length - a.jobs.length);
  for (const c of sortedChains) {
    let best = 0;
    for (let i = 1; i < buckets.length; i++) {
      const si = buckets[i].reduce((s, x) => s + x.jobs.length, 0);
      const sb = buckets[best].reduce((s, x) => s + x.jobs.length, 0);
      if (si < sb) best = i;
    }
    buckets[best].push({
      chainIdx: c.chainIdx,
      compiledCode: c.compiledCode,
      assetsMeta: c.assetsMeta,
      imageHashSalt: c.imageHashSalt,
      jobs: c.jobs,
    });
  }

  // Helper to locate segment index for a timeline_frame
  function findSegIdx(tf) {
    for (let s = 0; s < segments.length; s++) {
      if (tf >= segments[s][0] && tf < segments[s][1]) return s;
    }
    return tf < segments[0][0] ? 0 : segments.length - 1;
  }

  const uniqueLayers = new Map(); // hash -> layerDesc
  const spillPathsToClean = [];
  const spillPrefix = path.join(plansDir, `${planKey}.pre.${process.pid}`);
  const segSpillFileLists = hasSegments ? Array.from({ length: segments.length }, () => []) : null;
  const segLayerHashes = hasSegments ? Array.from({ length: segments.length }, () => new Set()) : null;
  const flatSpillFileList = !hasSegments ? [] : null;

  // Kick off bundle build + font read + Chrome browser launch in parallel with prepass!
  const isHeadlessShell = browserPath.includes("headless-shell");
  let fontB64Promise = (fastChains.length > 0 || fallbackChainSet.size > 0)
    ? readFile(fontPath).then((b) => b.toString("base64"))
    : Promise.resolve(null);
  let decomposeBundlePromise = fastChains.length > 0 ? buildDecomposeBundle() : Promise.resolve("");

  const gpuArgs = [
    `--window-size=${width},${height}`,
    "--enable-unsafe-swiftshader",
    "--disable-frame-rate-limit",
    "--disable-gpu-vsync",
    "--disable-gpu-shader-disk-cache",
    "--js-flags=--max-old-space-size=128",
    "--disable-extensions",
    "--disable-background-networking",
    "--disable-background-timer-throttling",
    "--disable-renderer-backgrounding",
    "--disable-ipc-flooding-protection",
    "--disable-component-update",
    "--disable-dev-shm-usage",
    "--disable-sync",
    "--no-first-run",
    "--disable-default-apps",
    "--mute-audio",
  ];
  // Pre-launch Chrome AND fully initialize all 4 pages + Inter font + compiled chains IN PARALLEL
  // with Node prepass so `chromeInitMs` drops from ~3.5s -> ~0.1s!
  let prewarmedPoolPromise = (fastChains.length > 0 && jobs.length > 256 && !process.env.PLASTIC_CODE_POOL)
    ? (async () => {
        const [decomposeBundle, fontB64, browsers] = await Promise.all([
          decomposeBundlePromise,
          fontB64Promise,
          Promise.all(Array.from({ length: 2 }, () => chromium.launch({ executablePath: browserPath, headless: true, args: gpuArgs }))),
        ]);
        const chainInitPayload = {
          chains: fastChains.map((c) => ({
            chainIdx: c.chainIdx,
            compiledCode: c.compiledCode,
            assetsMeta: c.assetsMeta,
            imageUrls: c.imageUrls,
          })),
        };
        const shellHtml = buildShellHtml({ width, height, atlasWidth: width, atlasHeight: height, fontB64, fontFacesCss, decomposeBundle, chainInitPayload });
        const pages = (await Promise.all(browsers.map((b) =>
          Promise.all(Array.from({ length: 2 }, async () => {
            const p = await b.newPage({ viewport: { width, height }, deviceScaleFactor: 1 });
            await p.route("**/*", serveFonts);
            const cdp = await p.context().newCDPSession(p);
            await cdp.send("Emulation.setDeviceMetricsOverride", {
              width,
              height,
              deviceScaleFactor: 1,
              mobile: false,
            });
            await cdp.send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
            await p.setContent(shellHtml);
            await p.evaluate(async () => {
              await document.fonts.load("500 16px Inter");
              await Promise.all([...document.fonts].map((face) => face.load().catch(() => {})));
              await document.fonts.ready;
              if (window.__predecodeImages) await window.__predecodeImages();
            });
            return { p, cdp };
          })),
        ))).flat();
        return { browsers, pages };
      })()
    : null;

  // Release original raw clip sources on fastChains once transpiled (frees ~4MB+ before Chrome)
  for (const c of fastChains) c.source = null;

  try {
    if (fastChains.length > 0) {
      await Promise.all(
        buckets.filter((b) => b.length > 0).map((bucket, workerIdx) =>
          runSandboxedPrepass({ chains: bucket, width, height, quantizePx, segments, fps: FPS }, spillPrefix, workerIdx).then((res) => {
            for (const fb of res.msg.fallbackChains) {
              const c = fastChains.find((x) => x.chainIdx === fb.chainIdx);
              if (c) fallbackChainSet.add(c);
            }
            for (const l of res.msg.uniqueLayers) {
              if (!uniqueLayers.has(l.hash)) uniqueLayers.set(l.hash, l);
            }
            spillPathsToClean.push(...res.spillPaths.filter((_, i) => res.nonEmpty[i]));
            if (hasSegments) {
              for (let s = 0; s < segments.length; s++) {
                const hs = res.msg.segHashes[s];
                if (hs && hs.length > 0) {
                  const set = segLayerHashes[s];
                  for (let j = 0; j < hs.length; j++) set.add(hs[j]);
                }
                if (res.nonEmpty[s]) segSpillFileLists[s].push(res.spillPaths[s]);
              }
            } else if (res.nonEmpty[0]) {
              flatSpillFileList.push(res.spillPaths[0]);
            }
          })),
      );
    }
    // The browser fallback cannot draw bound video (it would paint a blank frame), so let the
    // caller fall back to the legacy export path instead.
    const videoFallback = [...fallbackChainSet].find((c) => Object.values(c.assetsMeta).some((m) => m.is_video));
    if (videoFallback) {
      throw new Error(`FAST_CODE_UNSUPPORTED_VIDEO_FALLBACK: a code clip with a bound video asset needs the browser fallback (${videoFallback.fastEligible ? "unhoistable video or unsupported markup" : "unsupported import"})`);
    }
  } catch (err) {
    if (prewarmedPoolPromise) {
      const pre = await prewarmedPoolPromise.catch(() => null);
      if (pre) await Promise.all(pre.browsers.map((b) => b.close().catch(() => {})));
    }
    await Promise.all(spillPathsToClean.map((p) => unlink(p).catch(() => {})));
    throw err;
  }
  const prepassMs = performance.now() - tPre0;
  // Reclaim temporary prepass structures BEFORE Chrome rendering starts so Node stays <250 MiB.
  // Chains the prepass rejected keep their jobs: the browser fallback below renders them.
  for (const c of fastChains) if (!fallbackChainSet.has(c)) c.jobs = [];
  if (typeof globalThis.gc === "function") {
    globalThis.gc();
  }
  let chromeInitMs = 0;

  async function launchChromePool(neededChainIdxs, uncachedCount) {
    const tInit0 = performance.now();
    if (prewarmedPoolPromise && uncachedCount >= 4) {
      const pool = await prewarmedPoolPromise;
      prewarmedPoolPromise = null;
      chromeInitMs = performance.now() - tInit0;
      return pool;
    }
    let poolBrowsers = 1;
    let poolPagesPerBrowser = 1;
    if (process.env.PLASTIC_CODE_POOL) {
      const m = /^(\d+)x(\d+)$/i.exec(process.env.PLASTIC_CODE_POOL.trim());
      if (m) {
        poolBrowsers = Math.min(3, Math.max(1, parseInt(m[1], 10)));
        poolPagesPerBrowser = Math.min(6, Math.max(1, parseInt(m[2], 10)));
      }
    } else if (uncachedCount <= 1 || jobs.length <= 32) {
      poolBrowsers = 1;
      poolPagesPerBrowser = 1;
    } else if (jobs.length <= 256) {
      poolBrowsers = 1;
      poolPagesPerBrowser = Math.min(2, uncachedCount);
    } else if (isHeadlessShell) {
      poolBrowsers = Math.min(Math.max(workers, 2), 3, uncachedCount);
      poolPagesPerBrowser = 2;
    } else {
      // 2 full Google Chrome browsers × 2 pages = 4 pages across 2 independent Chrome GPU processes!
      // Optimal 2x2 throughput (chromeInitMs=0ms, 5.6s render) while keeping Chrome <= 2.5 GiB!
      poolBrowsers = Math.min(2, uncachedCount);
      poolPagesPerBrowser = uncachedCount <= poolBrowsers ? 1 : 2;
    }

    if (prewarmedPoolPromise) {
      const pre = await prewarmedPoolPromise.catch(() => null);
      prewarmedPoolPromise = null;
      if (pre) await Promise.all(pre.browsers.map((b) => b.close().catch(() => {})));
    }
    let atlasWidth = width;
    const atlasHeight = height;
    const [decomposeBundle, fontB64] = await Promise.all([decomposeBundlePromise, fontB64Promise]);
    const chainInitPayload = {
      chains: fastChains.filter((c) => neededChainIdxs.has(c.chainIdx)).map((c) => ({
        chainIdx: c.chainIdx,
        compiledCode: c.compiledCode,
        assetsMeta: c.assetsMeta,
        imageUrls: c.imageUrls,
      })),
    };
    const shellHtml = buildShellHtml({ width, height, atlasWidth, atlasHeight, fontB64, fontFacesCss, decomposeBundle, chainInitPayload });
    const browsers = await Promise.all(
      Array.from({ length: poolBrowsers }, () => chromium.launch({ executablePath: browserPath, headless: true, args: gpuArgs })),
    );
    const pages = (await Promise.all(browsers.map((b) =>
      Promise.all(Array.from({ length: poolPagesPerBrowser }, async () => {
        const p = await b.newPage({ viewport: { width: atlasWidth, height: atlasHeight }, deviceScaleFactor: 1 });
        await p.route("**/*", serveFonts);
        const cdp = await p.context().newCDPSession(p);
        await cdp.send("Emulation.setDeviceMetricsOverride", {
          width: atlasWidth,
          height: atlasHeight,
          deviceScaleFactor: 1,
          mobile: false,
        });
        await cdp.send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
        await p.setContent(shellHtml);
        await p.evaluate(async () => {
          await document.fonts.load("500 16px Inter");
          await Promise.all([...document.fonts].map((face) => face.load().catch(() => {})));
          await document.fonts.ready;
          if (window.__predecodeImages) await window.__predecodeImages();
        });
        return { p, cdp };
      })),
    ))).flat();
    chromeInitMs = performance.now() - tInit0;
    return { browsers, pages };
  }

  const fallbackIdxSet = new Set([...fallbackChainSet].map((c) => c.chainIdx));

  // Pre-collect fallback jobs per segment (if any)
  const fallbackClipEntries = [];
  const segFallbackFrames = hasSegments ? Array.from({ length: segments.length }, () => new Set()) : null;
  for (const chain of fallbackChainSet) {
    const byClip = new Map();
    for (const j of chain.jobs) {
      if (!byClip.has(j.clip_idx)) byClip.set(j.clip_idx, []);
      byClip.get(j.clip_idx).push(j);
      if (hasSegments) segFallbackFrames[findSegIdx(j.timeline_frame)].add(j.timeline_frame);
    }
    for (const [ci, clipJobs] of byClip) {
      fallbackClipEntries.push({ clip: clips[ci], jobs: clipJobs });
    }
  }

  let chromeRenderMs = 0;
  let chromePrepMs = 0;
  let chromeMountMs = 0;
  let chromeShotMs = 0;
  let chromeWriteMs = 0;
  let renderedAtlasPages = 0;
  let cacheHitBatches = 0;
  let totalBatches = 0;
  let totalUniqueLayers = 0;

  if (hasSegments) {
    // 4S. Segment-Ordered Global-Dedup Batching + Content-Addressed Atlas Cache Check!
    // Every unique layer hash is rendered AT MOST ONCE across all segments (zero cross-segment
    // Chrome duplication!) while still emitting each segment the instant its needed batches finish!
    const SEG_BATCH_SIZE = 600;
    const segLayerPlacements = Array.from({ length: segments.length }, () => new Map());
    const segRemainingBatches = new Array(segments.length).fill(0);
    const segPlanResults = new Array(segments.length).fill(null); // { segIdx, planPath, atlases }
    const uncachedBatches = [];
    const pendingByBatchKey = new Map(); // batchKey -> batch entry
    const globalCachedPlacement = new Map(); // hash -> placement record (already on disk)
    const globalPendingBatch = new Map(); // hash -> pending batch entry (already queued by earlier segment)

    const segNeededHashes = Array.from({ length: segments.length }, (_, s) => new Set(segLayerHashes[s]));
    for (let s = 0; s < segments.length; s++) {
      const segNewLayers = [];
      const placementsMap = segLayerPlacements[s];
      for (const h of segLayerHashes[s]) {
        const cachedRec = globalCachedPlacement.get(h);
        if (cachedRec) {
          placementsMap.set(h, cachedRec);
          continue;
        }
        const pendBatch = globalPendingBatch.get(h);
        if (pendBatch) {
          if (!pendBatch.segIdxs.includes(s)) {
            pendBatch.segIdxs.push(s);
            segRemainingBatches[s]++;
          }
          continue;
        }
        const l = uniqueLayers.get(h);
        if (l && !fallbackIdxSet.has(l.chainIdx)) segNewLayers.push(l);
      }
      segLayerHashes[s].clear();
      totalUniqueLayers += segNewLayers.length;
      const segBatchLimit = s === 0 ? 200 : SEG_BATCH_SIZE;
      const batches = sortAndBatchLayers(segNewLayers, segBatchLimit, width * height);
      for (const batch of batches) {
        const batchKey = sha256Hex(`${browserSalt}|seg|${batch.map((l) => l.hash).join(",")}`).slice(0, 32);
        const metaPath = path.join(atlasesDir, `${batchKey}.batch.json`);
        let hit = false;
        if (existsSync(metaPath)) {
          try {
            const meta = JSON.parse(readFileSync(metaPath, "utf8"));
            if (Array.isArray(meta.pages) && meta.pages.length > 0 && meta.pages.every((pg) => hasValidPngSignature(path.join(atlasesDir, pg.file)))) {
              for (const pg of meta.pages) {
                const atlasPath = path.join(atlasesDir, pg.file);
                for (const pl of pg.placements) {
                  const rec = { atlasPath, src: pl.src, elem: pl.elem, pad: pl.pad, off: pl.off };
                  placementsMap.set(pl.hash, rec);
                  globalCachedPlacement.set(pl.hash, rec);
                }
              }
              hit = true;
              cacheHitBatches++;
              totalBatches++;
            }
          } catch {
            // Re-render on corrupt metadata
          }
        }
        if (!hit) {
          const existing = pendingByBatchKey.get(batchKey);
          if (existing) {
            if (!existing.segIdxs.includes(s)) {
              existing.segIdxs.push(s);
              segRemainingBatches[s]++;
            }
            for (const l of batch) globalPendingBatch.set(l.hash, existing);
          } else {
            const entry = { segIdxs: [s], batchKey, metaPath, items: batch };
            pendingByBatchKey.set(batchKey, entry);
            for (const l of batch) globalPendingBatch.set(l.hash, entry);
            uncachedBatches.push(entry);
            segRemainingBatches[s]++;
            totalBatches++;
          }
        }
      }
    }
    uniqueLayers.clear();
    globalCachedPlacement.clear();
    globalPendingBatch.clear();
    pendingByBatchKey.clear();

    const segAssemblePromises = [];
    const segEmitted = new Array(segments.length).fill(false);
    const segPendingWrites = Array.from({ length: segments.length }, () => []);

    async function assembleAndEmitSegment(s, fallbackPngMap) {
      if (segEmitted[s]) return;
      segEmitted[s] = true;
      if (segPendingWrites[s].length > 0) {
        await Promise.all(segPendingWrites[s]);
        segPendingWrites[s].length = 0;
      }
      const placementsMap = segLayerPlacements[s];
      const atlasPathToId = new Map();
      const segAtlases = [];
      function internAtlas(atlasPath) {
        let id = atlasPathToId.get(atlasPath);
        if (id === undefined) {
          id = segAtlases.length;
          atlasPathToId.set(atlasPath, id);
          segAtlases.push(atlasPath);
        }
        return id;
      }
      for (const pl of placementsMap.values()) internAtlas(pl.atlasPath);

      const segPlanDest = segPlanFilename(planKey, s);
      const segPlanTmp = `${segPlanDest}.tmp.${process.pid}`;
      const ws = createWriteStream(segPlanTmp, { highWaterMark: 512 * 1024 });
      const writeChunk = (str) => new Promise((resolve, reject) => {
        ws.once("error", reject);
        if (ws.write(str)) {
          ws.off("error", reject);
          resolve();
        } else {
          ws.once("drain", () => {
            ws.off("error", reject);
            resolve();
          });
        }
      });

      await writeChunk(`{"atlases":${JSON.stringify(segAtlases)},"frames":{`);
      let firstFrame = true;
      let buf = "";
      const spillFiles = segSpillFileLists[s] ?? [];
      for (const spillPath of spillFiles) {
        if (!spillPath || !existsSync(spillPath)) continue;
        try {
          const rl = createInterface({ input: createReadStream(spillPath, { encoding: "utf8", highWaterMark: 512 * 1024 }), crlfDelay: Infinity });
          for await (const line of rl) {
            if (!line) continue;
            const f = JSON.parse(line);
            const frameObj = buildFrameObj(f, placementsMap, internAtlas, exactMode);
            buf += `${firstFrame ? "" : ","}${JSON.stringify(String(f.timeline_frame))}:${JSON.stringify(frameObj)}`;
            firstFrame = false;
            if (buf.length >= 256 * 1024) {
              await writeChunk(buf);
              buf = "";
            }
          }
        } finally {
          await unlink(spillPath).catch(() => {});
        }
      }
      segSpillFileLists[s] = [];
      const segFallbackPngs = new Set();
      if (fallbackPngMap && segFallbackFrames[s].size > 0) {
        for (const tf of segFallbackFrames[s]) {
          const pngPath = fallbackPngMap.get(tf);
          if (!pngPath) continue;
          segFallbackPngs.add(pngPath);
          const frameObj = {
            state_hash: stateHash53(`FB:${pngPath}`),
            opaque_bg: null,
            video_holes: [],
            layers: [],
            fallback_png: pngPath,
          };
          buf += `${firstFrame ? "" : ","}${JSON.stringify(String(tf))}:${JSON.stringify(frameObj)}`;
          firstFrame = false;
        }
      }
      buf += "}}";
      await writeChunk(buf);
      await new Promise((resolve, reject) => {
        ws.on("error", reject);
        ws.end(resolve);
      });
      await rename(segPlanTmp, segPlanDest);
      placementsMap.clear();
      segNeededHashes[s].clear();
      segPlanResults[s] = { segIdx: s, planPath: segPlanDest, atlases: segAtlases, fallbackPngs: [...segFallbackPngs] };
      emit({ event: "segment_ready", seg_idx: s, plan_path: segPlanDest });
    }

    // Emit any segments that are ALREADY ready (0 code frames or 100% cache hit & no fallback) immediately!
    for (let s = 0; s < segments.length; s++) {
      if (segRemainingBatches[s] === 0 && segFallbackFrames[s].size === 0) {
        segAssemblePromises.push(assembleAndEmitSegment(s, null));
      }
    }

    // 5S. Render uncached batches strictly in segment order 0, 1, 2, ... across the bounded Chrome pool!
    if (uncachedBatches.length > 0) {
      const neededChainIdxs = new Set();
      for (const b of uncachedBatches) {
        for (const l of b.items) neededChainIdxs.add(l.chainIdx);
      }
      const { browsers, pages } = await launchChromePool(neededChainIdxs, uncachedBatches.length);
      const tRender0 = performance.now();
      let nextBatchIdx = 0;
      let completedBatches = cacheHitBatches;
      let lastProgressAt = performance.now();
      try {
        await Promise.all(pages.map(async ({ p, cdp }) => {
            while (true) {
              const bi = nextBatchIdx++;
              if (bi >= uncachedBatches.length) break;
              const batch = uncachedBatches[bi];
              const tuples = batch.items.map((l) => [
                l.chainIdx, l.time, l.layerIdx, l.hash,
                l.pad[0], l.pad[1], l.pad[2], l.pad[3], l.fullScreen ? 1 : 0,
              ]);
              const tPrep0 = performance.now();
              const pageCount = await p.evaluate((sl) => window.__prepareBatch(sl), tuples);
              chromePrepMs += performance.now() - tPrep0;
              const batchPages = [];
              const pngWrites = [];

              for (let pi = 0; pi < pageCount; pi++) {
                const tMnt0 = performance.now();
                const { placements, clipW, clipH } = await p.evaluate((idx) => window.__mountBatchPage(idx), pi);
                chromeMountMs += performance.now() - tMnt0;
                if (!placements || placements.length === 0) continue;
                const tSh0 = performance.now();
                const data = await captureAtlasPage(cdp, clipW, clipH, width, height, () => p.evaluate(() => window.__clearAtlasPage()));
                chromeShotMs += performance.now() - tSh0;
                const tWr0 = performance.now();
                const pngBuf = Buffer.from(data, "base64");
                const atlasHash = sha256Hex(pngBuf).slice(0, 32);
                const fileName = `${atlasHash}.png`;
                const atlasPath = path.join(atlasesDir, fileName);
                if (!hasValidPngSignature(atlasPath)) {
                  pngWrites.push(atomicWriteFile(atlasPath, pngBuf));
                  if (pngWrites.length >= 16) {
                    await Promise.all(pngWrites);
                    pngWrites.length = 0;
                  }
                }
                chromeWriteMs += performance.now() - tWr0;
                renderedAtlasPages++;
                batchPages.push({ file: fileName, placements });
                for (const pl of placements) {
                  const rec = { atlasPath, src: pl.src, elem: pl.elem, pad: pl.pad, off: pl.off };
                  for (const s of batch.segIdxs) {
                    if (segNeededHashes[s].has(pl.hash)) {
                      segLayerPlacements[s].set(pl.hash, rec);
                    }
                  }
                }
              }

              const tWr1 = performance.now();
              const batchWriteDone = (async () => {
                if (pngWrites.length > 0) await Promise.all(pngWrites);
                await atomicWriteFile(batch.metaPath, JSON.stringify({ pages: batchPages }));
              })();
              for (const s of batch.segIdxs) segPendingWrites[s].push(batchWriteDone);
              chromeWriteMs += performance.now() - tWr1;
              completedBatches++;
              for (const s of batch.segIdxs) {
                segRemainingBatches[s]--;
                if (segRemainingBatches[s] === 0 && segFallbackFrames[s].size === 0) {
                  segAssemblePromises.push(assembleAndEmitSegment(s, null));
                }
              }
            const now = performance.now();
            if (now - lastProgressAt >= 250) {
              lastProgressAt = now;
              const frac = completedBatches / Math.max(1, totalBatches);
              emit({ event: "progress", done: Math.floor(frac * jobs.length), total: jobs.length, phase: "atlas" });
            }
          }
        }));
      } finally {
        // Close Chrome IMMEDIATELY to release RAM before Rust ramps to 8 video segments!
        await Promise.all(browsers.map((b) => b.close().catch(() => {})));
      }
      chromeRenderMs = performance.now() - tRender0;
    } else if (prewarmedPoolPromise) {
      const pre = await prewarmedPoolPromise.catch(() => null);
      prewarmedPoolPromise = null;
      if (pre) await Promise.all(pre.browsers.map((b) => b.close().catch(() => {})));
    }

    // 6S. Render any fallback clips (if any) and emit remaining segments
    if (fallbackClipEntries.length > 0) {
      const fontB64 = await fontB64Promise;
      const fallbackPngMap = await renderFallbackChains({
        fallbackClipEntries, width, height, cacheDir, fontB64, browserPath, workers, browserSalt,
      });
      for (let s = 0; s < segments.length; s++) {
        if (!segEmitted[s]) {
          segAssemblePromises.push(assembleAndEmitSegment(s, fallbackPngMap));
        }
      }
    }

    const tAssemble0 = performance.now();
    await Promise.all(segAssemblePromises);
    await Promise.all(spillPathsToClean.map((p) => unlink(p).catch(() => {})));

    // Write compact segment-cache metadata for <0.2s warm-cache instant hits!
    const allAtlasSet = new Set();
    for (const sp of segPlanResults) {
      for (const a of sp.atlases) allAtlasSet.add(a);
    }
    await atomicWriteFile(cachedSegsMetaPath, JSON.stringify({
      segPlans: segPlanResults,
      uniqueChains: chainMap.size,
      fallbackChains: fallbackChainSet.size,
      uniqueLayers: totalUniqueLayers,
      totalBatches,
    }));

    // Optional merged outPlan (skipped when caller uses streaming segment_ready!)
    if (!skipMergedPlan && outPlan) {
      const mergedAtlasToId = new Map();
      const mergedAtlases = [];
      const mergedFrames = {};
      for (const sp of segPlanResults) {
        const segPlan = JSON.parse(readFileSync(sp.planPath, "utf8"));
        const remap = segPlan.atlases.map((a) => {
          let id = mergedAtlasToId.get(a);
          if (id === undefined) {
            id = mergedAtlases.length;
            mergedAtlasToId.set(a, id);
            mergedAtlases.push(a);
          }
          return id;
        });
        for (const [k, fr] of Object.entries(segPlan.frames)) {
          for (const l of fr.layers) l.atlas_id = remap[l.atlas_id];
          mergedFrames[k] = fr;
        }
      }
      const mergedStr = JSON.stringify({ atlases: mergedAtlases, frames: mergedFrames });
      await atomicWriteFile(cachedPlanPath, mergedStr);
      if (outPlan !== cachedPlanPath) {
        const tmpOut = `${outPlan}.tmp.${process.pid}`;
        await copyFile(cachedPlanPath, tmpOut);
        await rename(tmpOut, outPlan);
      }
    }

    const assembleMs = performance.now() - tAssemble0;
    const totalMs = performance.now() - t0;
    emit({ event: "progress", done: jobs.length, total: jobs.length, phase: "done" });
    emit({
      ok: true,
      done: true,
      planPath: skipMergedPlan ? null : (outPlan ?? null),
      stats: {
        totalMs: +totalMs.toFixed(1),
        transpileMs: +transpileMs.toFixed(1),
        prepassMs: +prepassMs.toFixed(1),
        chromeInitMs: +chromeInitMs.toFixed(1),
        chromeRenderMs: +chromeRenderMs.toFixed(1),
        chromePrepMs: +chromePrepMs.toFixed(1),
        chromeMountMs: +chromeMountMs.toFixed(1),
        chromeShotMs: +chromeShotMs.toFixed(1),
        chromeWriteMs: +chromeWriteMs.toFixed(1),
        assembleMs: +assembleMs.toFixed(1),
        totalJobs: jobs.length,
        uniqueChains: chainMap.size,
        fallbackChains: fallbackChainSet.size,
        uniqueLayers: totalUniqueLayers,
        totalAtlases: allAtlasSet.size,
        renderedAtlasPages,
        cacheHitBatches,
        totalBatches,
        planCacheHit: false,
        browserPath,
      },
    });
    return;
  }

  // --- Non-segmented mode (backwards-compatible run_fast_code_export when segments is empty) ---
  const activeUniqueLayers = [...uniqueLayers.values()].filter((l) => !fallbackIdxSet.has(l.chainIdx));
  uniqueLayers.clear();
  totalUniqueLayers = activeUniqueLayers.length;

  const BATCH_SIZE = 384;
  const batches = sortAndBatchLayers(activeUniqueLayers, BATCH_SIZE, width * height);
  totalBatches = batches.length;

  const layerPlacements = new Map(); // hash -> { atlasPath, src, elem, pad, off }
  const uncachedBatches = [];

  for (const batch of batches) {
    const batchKey = sha256Hex(`${browserSalt}|${batch.map((l) => l.hash).join(",")}`).slice(0, 32);
    const metaPath = path.join(atlasesDir, `${batchKey}.batch.json`);
    let hit = false;
    if (existsSync(metaPath)) {
      try {
        const meta = JSON.parse(readFileSync(metaPath, "utf8"));
        if (Array.isArray(meta.pages) && meta.pages.length > 0 && meta.pages.every((pg) => hasValidPngSignature(path.join(atlasesDir, pg.file)))) {
          for (const pg of meta.pages) {
            const atlasPath = path.join(atlasesDir, pg.file);
            for (const pl of pg.placements) {
              layerPlacements.set(pl.hash, { atlasPath, src: pl.src, elem: pl.elem, pad: pl.pad, off: pl.off });
            }
          }
          hit = true;
          cacheHitBatches++;
        }
      } catch {
        // Corrupt/partial metadata -> re-render cleanly
      }
    }
    if (!hit) {
      uncachedBatches.push({ batchKey, metaPath, items: batch });
    }
  }

  if (uncachedBatches.length > 0) {
    const neededChainIdxs = new Set();
    for (const b of uncachedBatches) {
      for (const l of b.items) neededChainIdxs.add(l.chainIdx);
    }
    const { browsers, pages } = await launchChromePool(neededChainIdxs, uncachedBatches.length);
    const tRender0 = performance.now();
    let nextBatchIdx = 0;
    let completedBatches = cacheHitBatches;
    let lastProgressAt = performance.now();
    try {
      await Promise.all(pages.map(async ({ p, cdp }) => {
          while (true) {
            const bi = nextBatchIdx++;
            if (bi >= uncachedBatches.length) break;
            const batch = uncachedBatches[bi];
            const tuples = batch.items.map((l) => [
              l.chainIdx, l.time, l.layerIdx, l.hash,
              l.pad[0], l.pad[1], l.pad[2], l.pad[3], l.fullScreen ? 1 : 0,
            ]);
            const pageCount = await p.evaluate((sl) => window.__prepareBatch(sl), tuples);
            const batchPages = [];
            const pngWrites = [];

            for (let pi = 0; pi < pageCount; pi++) {
              const { placements, clipW, clipH } = await p.evaluate((idx) => window.__mountBatchPage(idx), pi);
              if (!placements || placements.length === 0) continue;
              const data = await captureAtlasPage(cdp, clipW, clipH, width, height, () => p.evaluate(() => window.__clearAtlasPage()));
              const pngBuf = Buffer.from(data, "base64");
              const atlasHash = sha256Hex(pngBuf).slice(0, 32);
              const fileName = `${atlasHash}.png`;
              const atlasPath = path.join(atlasesDir, fileName);
              if (!hasValidPngSignature(atlasPath)) {
                pngWrites.push(atomicWriteFile(atlasPath, pngBuf));
                if (pngWrites.length >= 16) {
                  await Promise.all(pngWrites);
                  pngWrites.length = 0;
                }
              }
              renderedAtlasPages++;
              batchPages.push({ file: fileName, placements });
              for (const pl of placements) {
                layerPlacements.set(pl.hash, { atlasPath, src: pl.src, elem: pl.elem, pad: pl.pad, off: pl.off });
              }
            }

            if (pngWrites.length > 0) await Promise.all(pngWrites);
            await atomicWriteFile(batch.metaPath, JSON.stringify({ pages: batchPages }));
            completedBatches++;
          const now = performance.now();
          if (now - lastProgressAt >= 250) {
            lastProgressAt = now;
            const frac = completedBatches / Math.max(1, totalBatches);
            emit({ event: "progress", done: Math.floor(frac * jobs.length), total: jobs.length, phase: "atlas" });
          }
        }
      }));
    } finally {
      await Promise.all(browsers.map((b) => b.close().catch(() => {})));
    }
    chromeRenderMs = performance.now() - tRender0;
  }

  const fontB64 = fallbackClipEntries.length > 0 ? await fontB64Promise : null;
  const fallbackPngMap = await renderFallbackChains({
    fallbackClipEntries, width, height, cacheDir, fontB64, browserPath, workers, browserSalt,
  });

  // 7. Stream-assemble final FastCodeExportPlan directly to disk
  const tAssemble0 = performance.now();
  const atlasPathToId = new Map();
  const atlases = [];
  function internAtlas(atlasPath) {
    let id = atlasPathToId.get(atlasPath);
    if (id === undefined) {
      id = atlases.length;
      atlasPathToId.set(atlasPath, id);
      atlases.push(atlasPath);
    }
    return id;
  }
  for (const pl of layerPlacements.values()) internAtlas(pl.atlasPath);

  const planDest = cachedPlanPath;
  const planTmp = `${planDest}.tmp.${process.pid}`;
  const ws = createWriteStream(planTmp, { highWaterMark: 1024 * 1024 });
  const writeChunk = (str) => new Promise((resolve, reject) => {
    ws.once("error", reject);
    if (ws.write(str)) {
      ws.off("error", reject);
      resolve();
    } else {
      ws.once("drain", () => {
        ws.off("error", reject);
        resolve();
      });
    }
  });

  await writeChunk(`{"atlases":${JSON.stringify(atlases)},"frames":{`);
  let firstFrame = true;
  let buf = "";

  for (const spillPath of flatSpillFileList) {
    if (!spillPath || !existsSync(spillPath)) continue;
    try {
      const rl = createInterface({ input: createReadStream(spillPath, { encoding: "utf8", highWaterMark: 1024 * 1024 }), crlfDelay: Infinity });
      for await (const line of rl) {
        if (!line) continue;
        const f = JSON.parse(line);
        const frameObj = buildFrameObj(f, layerPlacements, internAtlas, exactMode);
        buf += `${firstFrame ? "" : ","}${JSON.stringify(String(f.timeline_frame))}:${JSON.stringify(frameObj)}`;
        firstFrame = false;
        if (buf.length >= 512 * 1024) {
          await writeChunk(buf);
          buf = "";
        }
      }
    } finally {
      await unlink(spillPath).catch(() => {});
    }
  }

  for (const [tf, pngPath] of fallbackPngMap) {
    const frameObj = {
      state_hash: stateHash53(`FB:${pngPath}`),
      opaque_bg: null,
      video_holes: [],
      layers: [],
      fallback_png: pngPath,
    };
    buf += `${firstFrame ? "" : ","}${JSON.stringify(String(tf))}:${JSON.stringify(frameObj)}`;
    firstFrame = false;
  }

  buf += "}}";
  await writeChunk(buf);
  await new Promise((resolve, reject) => {
    ws.on("error", reject);
    ws.end(resolve);
  });
  await rename(planTmp, planDest);
  await atomicWriteFile(cachedMetaPath, JSON.stringify({
    atlases,
    fallbackPngs: [...new Set(fallbackPngMap.values())],
    uniqueChains: chainMap.size,
    fallbackChains: fallbackChainSet.size,
    uniqueLayers: activeUniqueLayers.length,
    totalBatches: batches.length,
  }));
  if (outPlan && outPlan !== planDest) {
    const tmpOut = `${outPlan}.tmp.${process.pid}`;
    await copyFile(planDest, tmpOut);
    await rename(tmpOut, outPlan);
  }
  const assembleMs = performance.now() - tAssemble0;
  const totalMs = performance.now() - t0;

  emit({ event: "progress", done: jobs.length, total: jobs.length, phase: "done" });
  emit({
    ok: true,
    done: true,
    planPath: outPlan ?? planDest,
    ...(outPlan ? {} : { plan: JSON.parse(readFileSync(planDest, "utf8")) }),
    stats: {
      totalMs: +totalMs.toFixed(1),
      transpileMs: +transpileMs.toFixed(1),
      prepassMs: +prepassMs.toFixed(1),
      chromeInitMs: +chromeInitMs.toFixed(1),
      chromeRenderMs: +chromeRenderMs.toFixed(1),
      assembleMs: +assembleMs.toFixed(1),
      totalJobs: jobs.length,
      uniqueChains: chainMap.size,
      fallbackChains: fallbackChainSet.size,
      uniqueLayers: activeUniqueLayers.length,
      totalAtlases: atlases.length,
      renderedAtlasPages,
      cacheHitBatches,
      totalBatches: batches.length,
      planCacheHit: false,
      browserPath,
    },
  });
}

async function main() {
  const manifestFlagIdx = process.argv.indexOf("--manifest");
  let raw;
  if (manifestFlagIdx !== -1 && process.argv[manifestFlagIdx + 1]) {
    raw = await readFile(process.argv[manifestFlagIdx + 1], "utf8");
  } else {
    const chunks = [];
    for await (const ch of process.stdin) chunks.push(ch);
    raw = Buffer.concat(chunks).toString("utf8");
  }
  const manifest = JSON.parse(raw);
  await run(manifest);
}

// Node resolves links in import.meta.url but not in argv, so compare real paths.
if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    emit({ ok: false, error: err instanceof Error ? err.stack || err.message : String(err) });
    process.exit(1);
  });
}
