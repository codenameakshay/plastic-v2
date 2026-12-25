// Isomorphic (Node + Browser) general-purpose VDOM layer decomposer,
// video-asset hoister, CSS 2D affine matrix compiler, and bleed estimator.
// Shared identically by prepass-worker.mjs (Node) and fast-export.mjs (in-page Chromium)
// so layer indices and canonical hashes are 100% deterministic across both environments.

export const FRAG = "#frag";
export const VIDEO_PREFIX = "__PLASTIC_VIDEO__:";
export const IMAGE_PREFIX = "__PLASTIC_IMAGE__:";

export function jsx(type, props, ...children) {
  const p = props ? { ...props } : {};
  if (children.length === 1) p.children = children[0];
  else if (children.length > 1) p.children = children;
  return { t: type, p, k: p.key };
}

// GPU-hoistable properties on leaf/wrapper layers
const GPU_PROPS = new Set(["transform", "transformOrigin", "opacity", "filter", "clipPath"]);

// Compositing hazards that force full-frame fallback for a clip
const HAZARD_STYLES = new Set(["mixBlendMode", "backdropFilter", "WebkitBackdropFilter", "isolation"]);
const HAZARD_TAGS = new Set(["canvas", "video", "iframe", "foreignObject"]);

export const IDENTITY_MAT = [1, 0, 0, 1, 0, 0];

// Multiply 2D affine matrices: M = A * B
// Matrix [a, b, c, d, tx, ty] maps (x, y) -> (a*x + c*y + tx, b*x + d*y + ty)
export function matMul(A, B) {
  return [
    A[0] * B[0] + A[2] * B[1],
    A[1] * B[0] + A[3] * B[1],
    A[0] * B[2] + A[2] * B[3],
    A[1] * B[2] + A[3] * B[3],
    A[0] * B[4] + A[2] * B[5] + A[4],
    A[1] * B[4] + A[3] * B[5] + A[5],
  ];
}

export function matAroundOrigin(M, ox, oy) {
  if (ox === 0 && oy === 0) return M;
  return [
    M[0],
    M[1],
    M[2],
    M[3],
    M[4] + ox - (M[0] * ox + M[2] * oy),
    M[5] + oy - (M[1] * ox + M[3] * oy),
  ];
}

function parseAngleRad(tok) {
  const s = tok.trim().toLowerCase();
  if (s.endsWith("deg")) return (parseFloat(s) * Math.PI) / 180;
  if (s.endsWith("rad")) return parseFloat(s);
  if (s.endsWith("turn")) return parseFloat(s) * 2 * Math.PI;
  if (s.endsWith("grad")) return (parseFloat(s) * Math.PI) / 200;
  return NaN;
}

function parseLengthPx(tok) {
  const s = tok.trim().toLowerCase();
  if (s === "0") return 0;
  if (s.endsWith("px")) return parseFloat(s);
  return NaN; // Reject %, em, vw, calc() for GPU hoisting so Chromium handles them natively
}

// Parse a CSS 2D transform string into [a, b, c, d, tx, ty], or return null if unsupported (e.g. 3D or % units)
export function parseCssTransform2D(str) {
  if (str == null) return IDENTITY_MAT;
  const s = String(str).trim();
  if (!s || s === "none") return IDENTITY_MAT;
  let mat = IDENTITY_MAT;
  const re = /([a-zA-Z0-9]+)\(([^)]*)\)/g;
  let lastIndex = 0;
  let m;
  while ((m = re.exec(s)) !== null) {
    if (s.slice(lastIndex, m.index).trim() !== "") return null;
    lastIndex = re.lastIndex;
    const fn = m[1].toLowerCase();
    const args = m[2].split(",").map((x) => x.trim()).filter(Boolean);
    let step = null;
    if (fn === "translate" || fn === "translate3d") {
      if (fn === "translate3d" && args.length >= 3 && parseLengthPx(args[2]) !== 0) return null;
      const tx = parseLengthPx(args[0] ?? "0");
      const ty = args.length >= 2 ? parseLengthPx(args[1]) : 0;
      if (!Number.isFinite(tx) || !Number.isFinite(ty)) return null;
      step = [1, 0, 0, 1, tx, ty];
    } else if (fn === "translatex") {
      const tx = parseLengthPx(args[0] ?? "0");
      if (!Number.isFinite(tx)) return null;
      step = [1, 0, 0, 1, tx, 0];
    } else if (fn === "translatey") {
      const ty = parseLengthPx(args[0] ?? "0");
      if (!Number.isFinite(ty)) return null;
      step = [1, 0, 0, 1, 0, ty];
    } else if (fn === "scale" || fn === "scale3d") {
      if (fn === "scale3d" && args.length >= 3 && parseFloat(args[2]) !== 1) return null;
      const sx = parseFloat(args[0]);
      const sy = args.length >= 2 ? parseFloat(args[1]) : sx;
      if (!Number.isFinite(sx) || !Number.isFinite(sy)) return null;
      step = [sx, 0, 0, sy, 0, 0];
    } else if (fn === "scalex") {
      const sx = parseFloat(args[0]);
      if (!Number.isFinite(sx)) return null;
      step = [sx, 0, 0, 1, 0, 0];
    } else if (fn === "scaley") {
      const sy = parseFloat(args[0]);
      if (!Number.isFinite(sy)) return null;
      step = [1, 0, 0, sy, 0, 0];
    } else if (fn === "rotate" || fn === "rotatez") {
      const rad = parseAngleRad(args[0] ?? "");
      if (!Number.isFinite(rad)) return null;
      const c = Math.cos(rad), sn = Math.sin(rad);
      step = [c, sn, -sn, c, 0, 0];
    } else if (fn === "skewx") {
      const rad = parseAngleRad(args[0] ?? "");
      if (!Number.isFinite(rad)) return null;
      step = [1, 0, Math.tan(rad), 1, 0, 0];
    } else if (fn === "skewy") {
      const rad = parseAngleRad(args[0] ?? "");
      if (!Number.isFinite(rad)) return null;
      step = [1, Math.tan(rad), 0, 1, 0, 0];
    } else if (fn === "skew") {
      const rx = parseAngleRad(args[0] ?? "");
      const ry = args.length >= 2 ? parseAngleRad(args[1]) : 0;
      if (!Number.isFinite(rx) || !Number.isFinite(ry)) return null;
      step = [1, Math.tan(ry), Math.tan(rx), 1, 0, 0];
    } else if (fn === "matrix" && args.length === 6) {
      const vals = args.map(parseFloat);
      if (vals.some((v) => !Number.isFinite(v))) return null;
      step = vals;
    } else {
      return null;
    }
    mat = matMul(mat, step);
  }
  if (s.slice(lastIndex).trim() !== "") return null;
  return mat;
}

export function isPureTranslation(M) {
  return Math.abs(M[0] - 1) < 1e-7 && Math.abs(M[1]) < 1e-7 && Math.abs(M[2]) < 1e-7 && Math.abs(M[3] - 1) < 1e-7;
}

// Parse transform-origin into { x: { px, pct }, y: { px, pct } }
export function parseTransformOrigin(origin) {
  const def = { x: { px: 0, pct: 0.5 }, y: { px: 0, pct: 0.5 } };
  if (origin == null) return def;
  const toks = String(origin).trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (toks.length === 0) return def;
  const parseAxis = (t, isY) => {
    if (t === "left" || t === "top") return { px: 0, pct: 0 };
    if (t === "center") return { px: 0, pct: 0.5 };
    if (t === "right" || t === "bottom") return { px: 0, pct: 1 };
    if (t === "0") return { px: 0, pct: 0 };
    if (t.endsWith("%")) {
      const v = parseFloat(t);
      return Number.isFinite(v) ? { px: 0, pct: v / 100 } : null;
    }
    if (t.endsWith("px")) {
      const v = parseFloat(t);
      return Number.isFinite(v) ? { px: v, pct: 0 } : null;
    }
    const v = parseFloat(t);
    if (Number.isFinite(v) && v === 0) return { px: 0, pct: 0 };
    return isY ? null : null;
  };
  const x = parseAxis(toks[0], false);
  const y = toks.length >= 2 ? parseAxis(toks[1], true) : { px: 0, pct: 0.5 };
  if (!x || !y) return null;
  return { x, y };
}

// Parse filter: blur(Xpx) -> number, or null if non-blur / unsupported filter
export function parseBlurFilter(filter) {
  if (filter == null) return 0;
  const s = String(filter).trim();
  if (!s || s === "none") return 0;
  const m = /^blur\(\s*(-?\d+(?:\.\d+)?)\s*(?:px)?\s*\)$/i.exec(s);
  if (!m) return null;
  const v = parseFloat(m[1]);
  return Number.isFinite(v) && v >= 0 ? v : null;
}

// Parse clip-path: inset(T R? B? L?) (returns spec with px/pct for each side, or null if round/polygon/etc.)
export function parseClipInset(clipPath) {
  if (clipPath == null) return null;
  const s = String(clipPath).trim();
  if (!s || s === "none") return null;
  const m = /^inset\(\s*([^)]+)\s*\)$/i.exec(s);
  if (!m || /\bround\b/i.test(m[1])) return null;
  const toks = m[1].trim().split(/\s+/).filter(Boolean);
  if (toks.length < 1 || toks.length > 4) return null;
  const parsePart = (t) => {
    if (t === "0") return { px: 0, pct: 0 };
    if (t.endsWith("%")) {
      const v = parseFloat(t);
      return Number.isFinite(v) ? { px: 0, pct: v / 100 } : null;
    }
    if (t.endsWith("px")) {
      const v = parseFloat(t);
      return Number.isFinite(v) ? { px: v, pct: 0 } : null;
    }
    return null;
  };
  const parts = toks.map(parsePart);
  if (parts.some((p) => !p)) return null;
  const [t, r = t, b = t, l = r] = parts;
  return [t, r, b, l];
}

// Parse any CSS color (#rgb, #rrggbb, rgb(...), rgba(...)) -> [r, g, b, a] in 0..1
export function parseCssColor(str) {
  if (typeof str !== "string") return null;
  const s = str.trim().toLowerCase();
  if (s === "black") return [0, 0, 0, 1];
  if (s === "white") return [1, 1, 1, 1];
  if (s === "transparent") return [0, 0, 0, 0];
  let m = /^#([0-9a-f]{3})$/.exec(s);
  if (m) {
    const h = m[1];
    return [parseInt(h[0] + h[0], 16) / 255, parseInt(h[1] + h[1], 16) / 255, parseInt(h[2] + h[2], 16) / 255, 1];
  }
  m = /^#([0-9a-f]{6})$/.exec(s);
  if (m) {
    const h = m[1];
    return [parseInt(h.slice(0, 2), 16) / 255, parseInt(h.slice(2, 4), 16) / 255, parseInt(h.slice(4, 6), 16) / 255, 1];
  }
  m = /^rgba?\(\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)(?:\s*,\s*(\d+(?:\.\d+)?))?\s*\)$/.exec(s);
  if (m) {
    const a = m[4] !== undefined ? parseFloat(m[4]) : 1;
    if (!Number.isFinite(a)) return null;
    return [parseFloat(m[1]) / 255, parseFloat(m[2]) / 255, parseFloat(m[3]) / 255, Math.min(1, Math.max(0, a))];
  }
  return null;
}

// Parse a single simple CSS box-shadow string (no commas outside color functions) into:
//   { inset: boolean, ox, oy, blur, spread, rgba: [r, g, b, a] } or null if complex/multi-shadow.
function parseSingleBoxShadow(str) {
  if (typeof str !== "string") return null;
  const s = str.trim();
  if (!s || s === "none") return null;
  // Reject multi-shadow (comma outside parentheses)
  let depth = 0;
  for (let i = 0; i < s.length; i++) {
    if (s[i] === "(") depth++;
    else if (s[i] === ")") depth--;
    else if (s[i] === "," && depth === 0) return null;
  }
  let rest = s;
  let inset = false;
  if (/^inset\b/i.test(rest)) {
    inset = true;
    rest = rest.replace(/^inset\b\s*/i, "");
  } else if (/\binset$/i.test(rest)) {
    inset = true;
    rest = rest.replace(/\s*\binset$/i, "");
  } else if (/\binset\b/i.test(rest)) {
    return null;
  }
  // Extract color token (rgba(...), rgb(...), #hex, black, white, transparent)
  const colorRe = /(rgba?\([^)]*\)|#[0-9a-f]{3,6}\b|\b(?:black|white|transparent)\b)/i;
  const cm = colorRe.exec(rest);
  if (!cm) return null;
  const rgba = parseCssColor(cm[1]);
  if (!rgba) return null;
  const numStr = (rest.slice(0, cm.index) + " " + rest.slice(cm.index + cm[0].length)).trim();
  const toks = numStr.split(/\s+/).filter(Boolean);
  if (toks.length < 2 || toks.length > 4) return null;
  const nums = [];
  for (const t of toks) {
    const v = parseLengthPx(t);
    if (!Number.isFinite(v)) return null;
    nums.push(v);
  }
  return {
    inset,
    ox: nums[0],
    oy: nums[1],
    blur: nums[2] ?? 0,
    spread: nums[3] ?? 0,
    rgba,
  };
}

// Parse CSS radial-gradient mask-image:
//   radial-gradient(ellipse RX% RY% at CX% CY%, <opaque> S0%, transparent S1%)
// Returns [cxPx, cyPx, rxPx, ryPx, stop0, stop1] or null.
export function parseRadialMaskGradient(str, boxW, boxH) {
  if (typeof str !== "string") return null;
  const m = /^radial-gradient\(\s*ellipse\s+(\d+(?:\.\d+)?)%\s+(\d+(?:\.\d+)?)%\s+at\s+(\d+(?:\.\d+)?)%\s+(\d+(?:\.\d+)?)%\s*,\s*([^,]+?)\s+(\d+(?:\.\d+)?)%\s*,\s*([^,]+?)\s+(\d+(?:\.\d+)?)%\s*\)$/i.exec(str.trim());
  if (!m) return null;
  const rx = (parseFloat(m[1]) / 100) * boxW;
  const ry = (parseFloat(m[2]) / 100) * boxH;
  const cx = (parseFloat(m[3]) / 100) * boxW;
  const cy = (parseFloat(m[4]) / 100) * boxH;
  const c0 = parseCssColor(m[5]);
  const s0 = parseFloat(m[6]) / 100;
  const c1 = parseCssColor(m[7]);
  const s1 = parseFloat(m[8]) / 100;
  if (!c0 || !c1 || c0[3] < 0.999 || c1[3] > 0.001) return null;
  if (![cx, cy, rx, ry, s0, s1].every(Number.isFinite) || rx <= 0 || ry <= 0 || s1 <= s0) return null;
  return [cx, cy, rx, ry, s0, s1];
}

function matCoversCanvas(M, canvasW, canvasH) {
  // Check that transformed quad M([0,canvasW]x[0,canvasH]) fully covers [0,canvasW]x[0,canvasH]
  if (Math.abs(M[1]) > 1e-6 || Math.abs(M[2]) > 1e-6 || M[0] <= 0 || M[3] <= 0) return false;
  const x0 = M[4];
  const y0 = M[5];
  const x1 = M[0] * canvasW + M[4];
  const y1 = M[3] * canvasH + M[5];
  return x0 <= 0.5 && y0 <= 0.5 && x1 >= canvasW - 0.5 && y1 >= canvasH - 0.5;
}

// Parse a solid opaque CSS color (#rgb, #rrggbb, rgb(...), rgba(..., 1)) -> [r, g, b, 1] in 0..1
export function parseOpaqueColor(bg) {
  const c = parseCssColor(bg);
  if (!c || c[3] < 0.9999) return null;
  return [c[0], c[1], c[2], 1];
}

// Extract 17-entry sRGB LUTs from any <svg><defs><filter id="..."><feComponentTransfer>
function resample17(vals) {
  if (vals.length === 17) return vals;
  if (vals.length === 0) return Array.from({ length: 17 }, (_, i) => i / 16);
  if (vals.length === 1) return Array(17).fill(vals[0]);
  const out = [];
  for (let i = 0; i < 17; i++) {
    const pos = (i / 16) * (vals.length - 1);
    const lo = Math.floor(pos);
    const hi = Math.min(vals.length - 1, lo + 1);
    const frac = pos - lo;
    out.push(vals[lo] + (vals[hi] - vals[lo]) * frac);
  }
  return out;
}

function parseTableValues(str) {
  if (typeof str !== "string") return null;
  const nums = str.trim().split(/[\s,]+/).map(Number);
  if (nums.length < 2 || nums.some((n) => !Number.isFinite(n))) return null;
  return resample17(nums);
}

function collectFilterLuts(node, luts) {
  let hasIds = false;
  const scan = (n) => {
    if (!n || typeof n !== "object") return;
    if (Array.isArray(n)) {
      for (let i = 0; i < n.length; i++) scan(n[i]);
      return;
    }
    const p = n.p;
    if (p) {
      if (p.id != null && p.id !== "") {
        hasIds = true;
        if (n.t === "filter") {
          const kids = flattenKids(p.children);
          for (const c of kids) {
            if (c?.t === "feComponentTransfer") {
              const funcs = flattenKids(c.p?.children);
              let r = null, g = null, b = null;
              for (const f of funcs) {
                if (f?.t === "feFuncR" && f.p?.type === "table") r = parseTableValues(f.p.tableValues);
                if (f?.t === "feFuncG" && f.p?.type === "table") g = parseTableValues(f.p.tableValues);
                if (f?.t === "feFuncB" && f.p?.type === "table") b = parseTableValues(f.p.tableValues);
              }
              if (r && g && b && !luts.has(String(p.id))) luts.set(String(p.id), [r, g, b]);
            }
          }
        }
      }
      if (p.children) scan(p.children);
    }
  };
  scan(node);
  return hasIds;
}

function flattenKids(ch, out = []) {
  if (ch == null || typeof ch === "boolean") return out;
  if (Array.isArray(ch)) {
    for (let i = 0; i < ch.length; i++) flattenKids(ch[i], out);
  } else if (typeof ch === "object" && ch.t === FRAG) {
    flattenKids(ch.p?.children, out);
  } else {
    out.push(ch);
  }
  return out;
}

// Check for compositing hazards anywhere in the VDOM tree
export function detectHazards(node) {
  if (!node || typeof node !== "object") return null;
  if (Array.isArray(node)) {
    for (let i = 0; i < node.length; i++) {
      const h = detectHazards(node[i]);
      if (h) return h;
    }
    return null;
  }
  if (typeof node.t === "string" && HAZARD_TAGS.has(node.t)) return `tag:${node.t}`;
  if (typeof node.t === "function") return "component";
  const st = node.p?.style;
  if (st && typeof st === "object") {
    for (const k of Object.keys(st)) {
      if (HAZARD_STYLES.has(k) && st[k] && st[k] !== "normal" && st[k] !== "none" && st[k] !== "auto") {
        return `style:${k}`;
      }
    }
  }
  return node.p?.children ? detectHazards(node.p.children) : null;
}

function containsVideo(node) {
  if (!node || typeof node !== "object") return false;
  if (Array.isArray(node)) return node.some(containsVideo);
  const p = node.p;
  if (p) {
    if (typeof p.src === "string" && p.src.includes(VIDEO_PREFIX)) return true;
    if (typeof p.srcSet === "string" && p.srcSet.includes(VIDEO_PREFIX)) return true;
    if (typeof p.href === "string" && p.href.includes(VIDEO_PREFIX)) return true;
    if (typeof p.xlinkHref === "string" && p.xlinkHref.includes(VIDEO_PREFIX)) return true;
    if (p.style && Object.values(p.style).some((v) => typeof v === "string" && v.includes(VIDEO_PREFIX))) return true;
  }
  return containsVideo(p?.children);
}

// Extract a general video clipping container (overflow:hidden or full-screen) holding a video <img>,
// optional <svg><defs> LUT filter, and optional inset-ring overlay <div>.
function tryExtractVideoContainer(node, luts, originX, originY, inheritedOpacity, canvasW, canvasH, assets) {
  if (!node || typeof node !== "object" || node.t !== "div") return null;
  const st = node.p?.style;
  if (!st || st.position !== "absolute") return null;
  const L = typeof st.left === "number" ? st.left : (st.inset === 0 ? 0 : NaN);
  const T = typeof st.top === "number" ? st.top : (st.inset === 0 ? 0 : NaN);
  const W = typeof st.width === "number" ? st.width : (st.inset === 0 ? canvasW : NaN);
  const H = typeof st.height === "number" ? st.height : (st.inset === 0 ? canvasH : NaN);
  if (![L, T, W, H].every(Number.isFinite)) return null;
  if (st.transform && st.transform !== "none") return null; // keep exotic transformed video containers on fallback

  const kids = flattenKids(node.p?.children);
  let img = null;
  const overlays = [];
  for (const c of kids) {
    if (c?.t === "img" && typeof c.p?.src === "string" && c.p.src.startsWith(VIDEO_PREFIX)) {
      if (img) return null; // multiple videos in one container -> fallback
      img = c;
    } else if (c?.t === "svg" && (c.p?.width === "0" || c.p?.width === 0) && (c.p?.height === "0" || c.p?.height === 0)) {
      // Zero-size SVG <defs> (e.g. #houseGrade) — already collected in luts
    } else if (c?.t === "div" && c.p?.style?.position === "absolute" && c.p?.style?.inset === 0 && !c.p?.children) {
      overlays.push(c);
    } else {
      return null; // unexpected sibling inside video container -> fallback
    }
  }
  if (!img) return null;

  const ist = img.p?.style || {};
  const assetName = img.p.src.slice(VIDEO_PREFIX.length);
  const parseDim = (v, ref) => {
    if (typeof v === "number" && Number.isFinite(v)) return v;
    if (typeof v === "string") {
      const s = v.trim();
      if (s.endsWith("%")) {
        const p = parseFloat(s.slice(0, -1));
        if (Number.isFinite(p)) return (p / 100) * ref;
      } else if (s.endsWith("px")) {
        const p = parseFloat(s.slice(0, -2));
        if (Number.isFinite(p)) return p;
      }
    }
    return NaN;
  };
  let imgL = Number.isFinite(parseDim(ist.left, W)) ? parseDim(ist.left, W) : 0;
  let imgT = Number.isFinite(parseDim(ist.top, H)) ? parseDim(ist.top, H) : 0;
  let imgW = Number.isFinite(parseDim(ist.width, W)) ? parseDim(ist.width, W) : W;
  let imgH = Number.isFinite(parseDim(ist.height, H)) ? parseDim(ist.height, H) : H;
  const objFit = typeof ist.objectFit === "string" ? ist.objectFit.trim().toLowerCase() : "";
  if (objFit === "cover" || objFit === "contain") {
    const meta = assets?.[assetName];
    const natW = meta?.width;
    const natH = meta?.height;
    if (Number.isFinite(natW) && Number.isFinite(natH) && natW > 0 && natH > 0) {
      const scale = objFit === "cover"
        ? Math.max(imgW / natW, imgH / natH)
        : Math.min(imgW / natW, imgH / natH);
      const drawW = natW * scale;
      const drawH = natH * scale;
      let posX = 0.5, posY = 0.5;
      if (typeof ist.objectPosition === "string") {
        const parts = ist.objectPosition.trim().toLowerCase().split(/\s+/);
        const parsePos = (tok, axis) => {
          if (tok === "left" || tok === "top") return 0;
          if (tok === "right" || tok === "bottom") return 1;
          if (tok === "center") return 0.5;
          if (tok?.endsWith("%")) {
            const p = parseFloat(tok.slice(0, -1));
            if (Number.isFinite(p)) return p / 100;
          }
          return axis;
        };
        if (parts.length >= 1) posX = parsePos(parts[0], 0.5);
        if (parts.length >= 2) posY = parsePos(parts[1], 0.5);
      }
      imgL = imgL + (imgW - drawW) * posX;
      imgT = imgT + (imgH - drawH) * posY;
      imgW = drawW;
      imgH = drawH;
    } else {
      return null; // cannot compute objectFit without natural dimensions -> fallback
    }
  }
  let flipX = false;
  if (ist.transform && ist.transform !== "none") {
    const tr = String(ist.transform).replace(/\s+/g, "").toLowerCase();
    if (tr === "scalex(-1)") flipX = true;
    else return null; // arbitrary video img transform -> fallback
  }
  let lut17 = null;
  if (ist.filter && ist.filter !== "none") {
    const fm = /^url\(\s*['"]?#([^)'"]+)['"]?\s*\)$/i.exec(String(ist.filter).trim());
    if (fm && luts.has(fm[1])) {
      lut17 = luts.get(fm[1]);
    } else {
      return null; // unknown video filter -> fallback
    }
  }
  const borderRadius = typeof st.borderRadius === "number" ? st.borderRadius : 0;
  const boxOpacity = (typeof st.opacity === "number" ? st.opacity : 1) * inheritedOpacity;
  const imgOpacity = typeof ist.opacity === "number" ? ist.opacity : 1;
  const totalOpacity = boxOpacity * imgOpacity;

  // Check if outer boxShadow is visible -> hoist clean single outer drop shadow into VideoHole shader!
  const hasShadow = !!(st.boxShadow && st.boxShadow !== "none" && totalOpacity > 1e-4);
  let shadowSpec = null;
  let shadowNode = null;
  if (hasShadow) {
    const ps = parseSingleBoxShadow(st.boxShadow);
    if (ps && !ps.inset) {
      if (ps.rgba[3] * boxOpacity > 1e-4) {
        shadowSpec = [ps.ox, ps.oy, ps.blur, ps.spread, ps.rgba[0], ps.rgba[1], ps.rgba[2], ps.rgba[3] * boxOpacity];
      }
    } else {
      shadowNode = {
        t: "div",
        p: {
          style: {
            position: "absolute", left: 0, top: 0, width: W, height: H,
            borderRadius, boxShadow: st.boxShadow, background: "transparent",
          },
        },
      };
    }
  }

  // Check if overlay inset ring is visible -> hoist clean single inset ring into VideoHole shader!
  let ringSpec = null;
  const ringNodes = [];
  for (const ov of overlays) {
    const ost = ov.p.style;
    if (ost.boxShadow && ost.boxShadow !== "none") {
      // Skip invisible 0-alpha rings (e.g. rgba(255,255,255,0))
      if (/rgba\(\s*\d+\s*,\s*\d+\s*,\s*\d+\s*,\s*0(?:\.0+)?\s*\)/.test(ost.boxShadow) && !ost.border) continue;
      const ovRadius = ost.borderRadius ?? borderRadius;
      const pr = !ost.border && Math.abs(ovRadius - borderRadius) < 0.01 ? parseSingleBoxShadow(ost.boxShadow) : null;
      if (pr && pr.inset && pr.ox === 0 && pr.oy === 0 && pr.blur === 0 && pr.spread > 0 && !ringSpec) {
        if (pr.rgba[3] * boxOpacity > 1e-4) {
          ringSpec = [pr.rgba[0], pr.rgba[1], pr.rgba[2], pr.rgba[3] * boxOpacity, pr.spread];
        }
        continue;
      }
      ringNodes.push({
        t: "div",
        p: {
          style: {
            position: "absolute", left: 0, top: 0, width: W, height: H,
            borderRadius: ovRadius,
            boxShadow: ost.boxShadow,
            ...(ost.border ? { border: ost.border } : {}),
            background: "transparent",
          },
        },
      });
    }
  }

  return {
    hole: {
      asset_name: assetName,
      box_rect: [originX + L, originY + T, W, H],
      img_rect: [originX + L + imgL, originY + T + imgT, imgW, imgH],
      border_radius: borderRadius,
      flip_x: flipX,
      lut_17: lut17,
      opacity: totalOpacity,
      ring: ringSpec,
      shadow: shadowSpec,
    },
    x: originX + L,
    y: originY + T,
    w: W,
    h: H,
    boxOpacity,
    shadowNode,
    ringNodes,
  };
}

// Compute exact bleed padding needed around a VDOM subtree due to outer boxShadow / textShadow / filter:blur
export function computeBleedPadding(node) {
  let padL = 2, padT = 2, padR = 2, padB = 2;
  function parseShadowList(str, isText) {
    if (typeof str !== "string" || !str || str === "none") return;
    // Split on commas outside parentheses
    const parts = [];
    let depth = 0, start = 0;
    for (let i = 0; i < str.length; i++) {
      if (str[i] === "(") depth++;
      else if (str[i] === ")") depth--;
      else if (str[i] === "," && depth === 0) {
        parts.push(str.slice(start, i));
        start = i + 1;
      }
    }
    parts.push(str.slice(start));
    for (const part of parts) {
      if (!isText && /\binset\b/i.test(part)) continue;
      // Strip color functions rgb(...), rgba(...), hsl(...) before reading px numbers
      const clean = part.replace(/[a-z]+\([^)]*\)/gi, "").replace(/#[0-9a-f]+/gi, "");
      const nums = [...clean.matchAll(/(-?\d+(?:\.\d+)?)\s*(?:px)?/g)].map((m) => parseFloat(m[1]));
      if (nums.length < 2) continue;
      const ox = nums[0] || 0;
      const oy = nums[1] || 0;
      const blur = Math.max(0, nums[2] || 0);
      const spread = isText ? 0 : (nums[3] || 0);
      const radius = Math.ceil(blur * 1.15 + Math.max(0, spread) + 2);
      padL = Math.max(padL, Math.ceil(radius - ox));
      padR = Math.max(padR, Math.ceil(radius + ox));
      padT = Math.max(padT, Math.ceil(radius - oy));
      padB = Math.max(padB, Math.ceil(radius + oy));
    }
  }
  function walk(n) {
    if (!n || typeof n !== "object") return;
    if (Array.isArray(n)) { for (let i = 0; i < n.length; i++) walk(n[i]); return; }
    const st = n.p?.style;
    if (st) {
      if (st.boxShadow) parseShadowList(st.boxShadow, false);
      if (st.textShadow) parseShadowList(st.textShadow, true);
      if (st.filter) {
        const b = parseBlurFilter(st.filter);
        if (b && b > 0) {
          const r = Math.ceil(b * 2.2);
          padL = Math.max(padL, r); padR = Math.max(padR, r);
          padT = Math.max(padT, r); padB = Math.max(padB, r);
        }
      }
    }
    if (n.t === "svg" && (st?.overflow === "visible" || n.p?.overflow === "visible")) {
      padL = Math.max(padL, 6); padR = Math.max(padR, 6);
      padT = Math.max(padT, 6); padB = Math.max(padB, 6);
    }
    if (n.p?.children) walk(n.p.children);
  }
  walk(node);
  return [
    Math.min(56, Math.max(2, padL)),
    Math.min(56, Math.max(2, padT)),
    Math.min(56, Math.max(2, padR)),
    Math.min(56, Math.max(2, padB)),
  ];
}

// Strict positive allowlist for transparent pass-through wrappers:
// ONLY positioning + GPU transform/opacity/filter properties! Any inherited typography/color,
// flex/grid layout, maskImage, padding, background, border, or shadow disqualifies a wrapper.
const WRAPPER_ALLOWED_STYLES = new Set([
  "position", "inset", "left", "top", "width", "height", "overflow",
  "transform", "transformOrigin", "opacity", "filter", "clipPath", "pointerEvents",
]);

const isClipOverflow = (ov) => ov === "hidden" || ov === "clip";
const isSafeOverflow = (ov) => ov == null || ov === "visible" || isClipOverflow(ov);

function isPureWrapper(node, canvasW, canvasH) {
  if (!node || typeof node !== "object") return false;
  if (node.t === FRAG) return true;
  if (node.t !== "div") return false;
  const st = node.p?.style;
  if (!st) return true;
  for (const k of Object.keys(st)) {
    const v = st[k];
    if (v === undefined) continue;
    if (!WRAPPER_ALLOWED_STYLES.has(k)) return false;
  }
  if (!isSafeOverflow(st.overflow)) return false;
  const absInset = st.inset === 0 && (st.position === "absolute" || st.position === "fixed") && st.width == null && st.height == null;
  if (isClipOverflow(st.overflow) && !absInset && !(st.width === canvasW && st.height === canvasH)) return false;
  const ch = node.p?.children;
  if (typeof ch === "string" || typeof ch === "number") return false;
  if (Array.isArray(ch) && ch.some((c) => typeof c === "string" || typeof c === "number")) return false;
  return true;
}

function canSplitContainerStyles(st) {
  if (!isSafeOverflow(st.overflow)) return false;
  // Cannot strip inherited text/color/mask/flex styles from a container when splitting its children!
  for (const k of Object.keys(st)) {
    const v = st[k];
    if (v === undefined) continue;
    if (WRAPPER_ALLOWED_STYLES.has(k)) continue;
    if (k === "background" || k === "backgroundColor" || k === "backgroundImage" ||
        k === "border" || k === "borderRadius" || k === "boxShadow") continue;
    return false;
  }
  return true;
}

function allChildrenAbsolute(node) {
  const ch = node.p?.children;
  if (ch == null || typeof ch === "boolean") return false;
  const list = flattenKids(ch);
  let hasEl = false;
  for (const c of list) {
    if (typeof c !== "object") return false;
    const st = c.p?.style;
    if (!st || st.position !== "absolute") return false;
    hasEl = true;
  }
  return hasEl;
}

const UA_MARGIN_TAGS = new Set([
  "h1", "h2", "h3", "h4", "h5", "h6", "p", "ul", "ol", "dl", "dd",
  "blockquote", "figure", "pre", "hr", "fieldset", "form",
]);

const INLINE_LEVEL_TAGS = new Set([
  "span", "a", "strong", "em", "b", "i", "u", "s", "small", "sub", "sup",
  "code", "kbd", "samp", "var", "mark", "abbr", "cite", "q", "time", "label",
  "img", "svg", "br", "wbr", "input", "button", "select", "textarea",
]);

const BLOCK_FILL_TAGS = new Set([
  "div", "section", "article", "header", "footer", "main", "nav", "aside",
  "h1", "h2", "h3", "h4", "h5", "h6", "p", "ul", "ol", "li", "dl", "dt", "dd",
  "blockquote", "figure", "figcaption", "pre", "form", "fieldset", "address",
]);

function hasUnhoistedGpuStyle(baseStyle) {
  if (!baseStyle) return false;
  return (baseStyle.transform != null && baseStyle.transform !== "none") ||
    (baseStyle.filter != null && baseStyle.filter !== "none") ||
    (baseStyle.clipPath != null && baseStyle.clipPath !== "none") ||
    baseStyle.opacity != null;
}

function hasExplicitAbsPos(st) {
  const hasX = st.left != null || st.right != null || st.inset != null ||
    st.insetInline != null || st.insetInlineStart != null || st.insetInlineEnd != null;
  const hasY = st.top != null || st.bottom != null || st.inset != null ||
    st.insetBlock != null || st.insetBlockStart != null || st.insetBlockEnd != null;
  return hasX && hasY;
}

function isZeroFlowWrapper(node) {
  if (!node || typeof node !== "object" || node.t !== "div") return false;
  const st = node.p?.style;
  if (st) {
    for (const k of Object.keys(st)) {
      if (st[k] === undefined) continue;
      if (k === "position" && st[k] === "static") continue;
      if (k === "pointerEvents") continue;
      return false;
    }
  }
  const kids = flattenKids(node.p?.children);
  return kids.every((c) => {
    if (typeof c !== "object") return false;
    const cst = c.p?.style;
    if (cst?.position === "absolute" || cst?.position === "fixed") return hasExplicitAbsPos(cst);
    return isZeroFlowWrapper(c);
  });
}

function containsAbsoluteDescendant(node) {
  if (!node || typeof node !== "object") return false;
  if (Array.isArray(node)) return node.some(containsAbsoluteDescendant);
  if (node.t === FRAG) return containsAbsoluteDescendant(node.p?.children);
  const st = node.p?.style;
  if (st?.position === "absolute") return true;
  if ((st?.position && st.position !== "static") || (st?.transform && st.transform !== "none") || (st?.filter && st.filter !== "none")) {
    return false;
  }
  return containsAbsoluteDescendant(node.p?.children);
}

// Children that leave their container are drawn at its top left corner. That is right for absolute
// children and for one child in the normal flow. With more, each child's place depends on the ones before it.
function flowsFromCorner(children, parentStyle, canvasW = 0, canvasH = 0) {
  let inFlow = 0;
  const parentAlign = parentStyle?.textAlign;
  const hasAlign = parentAlign != null && parentAlign !== "left" && parentAlign !== "start";
  for (const node of flattenKids(children)) {
    if (node == null || typeof node === "boolean") continue;
    if (typeof node !== "object") return false;
    const st = node.p?.style;
    if (st?.position === "absolute" || st?.position === "fixed") {
      if (inFlow > 0 && !hasExplicitAbsPos(st)) return false;
      continue;
    }
    if (isZeroFlowWrapper(node)) continue;
    inFlow++;
    if (inFlow > 1) return false;
    if (st && Object.keys(st).some((k) => k.startsWith("margin") && st[k])) return false;
    if (st?.float && st.float !== "none") return false;
    if (UA_MARGIN_TAGS.has(node.t) && st?.margin !== 0) return false;
    if (hasAlign) {
      const disp = st?.display;
      const isInline = (typeof disp === "string" && disp.startsWith("inline")) || (!disp && INLINE_LEVEL_TAGS.has(node.t));
      if (isInline) return false;
    }
    if (st?.position === "relative" && (st.right != null || st.bottom != null || hasPctStr(st.left) || hasPctStr(st.top))) {
      return false;
    }
    const establishesCb = !!((st?.position && st.position !== "static") || (st?.transform && st.transform !== "none") || (st?.filter && st.filter !== "none"));
    if (!establishesCb && !isPureWrapper(node, canvasW, canvasH) && containsAbsoluteDescendant(node.p?.children)) {
      return false;
    }
  }
  return true;
}

const ROOT_HARMLESS_STYLES = new Set(["background", "backgroundColor", "boxSizing", "userSelect", "isolation"]);

// The root's paint and inherited text styles survive the split. Any other style, such as a flex
// layout, padding or a perspective, would be lost, so those roots stay in one piece.
function canUnwrapRoot(node, baseStyle, canvasW, canvasH) {
  if (hasUnhoistedGpuStyle(baseStyle)) return false;
  const st = node.p.style;
  if (st.overflow != null && st.overflow !== "hidden" && st.overflow !== "visible" && st.overflow !== "clip") return false;
  for (const k of Object.keys(st)) {
    if (st[k] == null || WRAPPER_ALLOWED_STYLES.has(k) || ROOT_HARMLESS_STYLES.has(k) || INHERITED_ROOT_STYLES.includes(k)) continue;
    if ((k === "display" && st[k] === "block") || (/^(margin|padding)/.test(k) && (st[k] === 0 || st[k] === "0"))) continue;
    return false;
  }
  return flowsFromCorner(node.p.children, st, canvasW, canvasH);
}

// Split hoistable GPU props from a style object, ONLY hoisting props our GPU compositor supports 100% accurately!
function splitHoistableStyle(style) {
  if (!style) return { baseStyle: null, gpu: null };
  let base = null;
  let gpu = null;
  for (const k of Object.keys(style)) {
    const v = style[k];
    if (v === undefined) continue;
    if (k === "opacity" && typeof v === "number") {
      (gpu ??= {}).opacity = v;
      continue;
    }
    if (k === "transform") {
      const m = parseCssTransform2D(v);
      if (m !== null) {
        (gpu ??= {}).mat = m;
        (gpu ??= {}).rawTransform = v;
        continue;
      }
    }
    if (k === "transformOrigin") {
      const orig = parseTransformOrigin(v);
      if (orig !== null) {
        (gpu ??= {}).origin = orig;
        continue;
      }
    }
    if (k === "filter") {
      const blur = parseBlurFilter(v);
      if (blur !== null) {
        (gpu ??= {}).blur = blur;
        continue;
      }
    }
    if (k === "clipPath") {
      const inset = parseClipInset(v);
      if (inset !== null) {
        (gpu ??= {}).clipInset = inset;
        continue;
      }
    }
    (base ??= {})[k] = v;
  }
  // If transformOrigin was hoisted but transform was NOT hoisted, put transformOrigin back on baseStyle!
  if (gpu?.origin && !gpu.mat) {
    (base ??= {}).transformOrigin = style.transformOrigin;
    delete gpu.origin;
    if (Object.keys(gpu).length === 0) gpu = null;
  }
  return { baseStyle: base, gpu };
}

function qNum(v, step) {
  if (step <= 0 || typeof v !== "number" || !Number.isFinite(v)) return v;
  const q = Math.round(v / step) * step;
  return Object.is(q, -0) ? 0 : +q.toFixed(4);
}

// Unit-aware CSS float quantization: ONLY quantize `px` lengths by `step` (e.g. 0.05px);
// keep `em`, `rem`, `%`, and unitless floats fine-grained (<= 0.0005) while collapsing
// scientific-notation decay tails (e.g. `-4.05e-13em` -> `0em`) so settled springs/rolls
// deduplicate cleanly without freezing visible motion!
export function qCssStr(str, step) {
  if (step <= 0 || typeof str !== "string") return str;
  const fineStep = Math.min(step, 0.0005);
  return str.replace(/(-?\d+(?:\.\d+)?e[+-]?\d+|-?\d+\.\d{2,})(px\b)?/gi, (_, num, unit) => {
    const v = parseFloat(num);
    const s = unit ? step : fineStep;
    const q = Math.round(v / s) * s;
    const clean = Object.is(q, -0) ? 0 : +q.toFixed(4);
    return String(clean) + (unit ?? "");
  });
}

const UNITLESS_STYLE_KEYS = new Set([
  "opacity", "lineHeight", "fontWeight", "zIndex", "flex", "flexGrow", "flexShrink",
  "order", "scale", "zoom", "fillOpacity", "strokeOpacity", "stopOpacity",
]);

// Canonical deterministic serialization of a normalized layer VDOM
export function canonicalizeVdom(node, quantizePx = 0) {
  if (node == null || typeof node === "boolean") return "";
  if (typeof node === "string") return JSON.stringify(node);
  if (typeof node === "number") return String(node);
  if (Array.isArray(node)) {
    let out = "[";
    for (let i = 0; i < node.length; i++) {
      if (i) out += ",";
      out += canonicalizeVdom(node[i], quantizePx);
    }
    return out + "]";
  }
  const tag = node.t === FRAG ? "<>" : String(node.t);
  let out = `(${tag}`;
  const props = node.p;
  if (props) {
    const keys = Object.keys(props);
    for (let i = 0; i < keys.length; i++) {
      const k = keys[i];
      if (k === "children" || k === "key") continue;
      const v = props[k];
      if (v === undefined) continue;
      if (k === "style" && v && typeof v === "object") {
        out += " s{";
        const sk = Object.keys(v);
        for (let j = 0; j < sk.length; j++) {
          const pk = sk[j];
          const pv = v[pk];
          if (pv === undefined) continue;
          if (typeof pv === "number") {
            const numStep = UNITLESS_STYLE_KEYS.has(pk) ? Math.min(quantizePx, 0.002) : quantizePx;
            out += `${pk}:${qNum(pv, numStep)};`;
          } else if (typeof pv === "string") out += `${pk}:${qCssStr(pv, quantizePx)};`;
          else out += `${pk}:${pv};`;
        }
        out += "}";
      } else {
        out += ` ${k}=${JSON.stringify(v)}`;
      }
    }
    if (props.children !== undefined) {
      out += ">" + canonicalizeVdom(props.children, quantizePx);
    }
  }
  return out + ")";
}

function numVal(v, fallback = 0) {
  if (typeof v === "number") return v;
  if (typeof v === "string") {
    const m = /^(-?\d+(?:\.\d+)?)px$/.exec(v.trim());
    if (m) return parseFloat(m[1]);
  }
  return fallback;
}

function resolvePctPx(v, ref) {
  if (typeof v !== "string") return null;
  const m = /^(\d+(?:\.\d+)?)%$/.exec(v.trim());
  if (!m) return null;
  const p = parseFloat(m[1]);
  return Number.isFinite(p) ? (p / 100) * ref : null;
}

function hasPctStr(v) {
  return typeof v === "string" && v.includes("%");
}

function isAutoSize(v) {
  return v == null || v === "" || v === "auto" || v === "fit-content";
}

function isStretchAuto(v) {
  return v == null || v === "" || v === "auto";
}

function isVerticalWritingMode(st) {
  return typeof st?.writingMode === "string" && /vertical|sideways/i.test(st.writingMode);
}

const UNRESOLVED_PCT_W_KEYS = [
  "maxWidth", "minWidth",
  "padding", "paddingLeft", "paddingRight", "paddingTop", "paddingBottom",
  "paddingInline", "paddingInlineStart", "paddingInlineEnd",
  "paddingBlock", "paddingBlockStart", "paddingBlockEnd",
  "margin", "marginLeft", "marginRight", "marginTop", "marginBottom",
  "marginInline", "marginInlineStart", "marginInlineEnd",
  "marginBlock", "marginBlockStart", "marginBlockEnd",
];

// Compose a single layer's final canvas-space affine matrix given its known/measured (posX, posY, elemW, elemH)
export function resolveLayerMatrix(parentMat, localGpu, posX, posY, elemW, elemH) {
  if (!localGpu || !localGpu.mat) return parentMat;
  const M = localGpu.mat;
  if (isPureTranslation(M)) {
    return matMul(parentMat, M);
  }
  const orig = localGpu.origin ?? { x: { px: 0, pct: 0.5 }, y: { px: 0, pct: 0.5 } };
  const ox = posX + orig.x.px + orig.x.pct * elemW;
  const oy = posY + orig.y.px + orig.y.pct * elemH;
  return matMul(parentMat, matAroundOrigin(M, ox, oy));
}

// True when the transformed box hides nothing a viewer could see: all four canvas corners lie inside it.
function boxCoversCanvas(M, x, y, w, h, canvasW, canvasH) {
  if (w <= 0 || h <= 0) return false;
  const det = M[0] * M[3] - M[1] * M[2];
  if (Math.abs(det) < 1e-9) return false;
  const eps = 0.01;
  return [[0, 0], [canvasW, 0], [0, canvasH], [canvasW, canvasH]].every(([cx, cy]) => {
    const dx = cx - M[4], dy = cy - M[5];
    const bx = (M[3] * dx - M[2] * dy) / det - x, by = (-M[1] * dx + M[0] * dy) / det - y;
    return bx >= -eps && by >= -eps && bx <= w + eps && by <= h + eps;
  });
}

// Parse a single uniform border-radius into px, or null when elliptical/per-corner/non-px.
function parseUniformRadius(v, w, h) {
  if (v == null || v === "" || v === 0 || v === "0") return 0;
  if (typeof v === "number") return Number.isFinite(v) && v >= 0 ? v : null;
  if (typeof v === "string") {
    const s = v.trim();
    if (s === "0") return 0;
    let m = /^(\d+(?:\.\d+)?)px$/.exec(s);
    if (m) return parseFloat(m[1]);
    m = /^(\d+(?:\.\d+)?)%$/.exec(s);
    if (m) {
      const p = parseFloat(m[1]);
      if (p === 0) return 0;
      if (Math.abs(w - h) < 1e-4) return (p / 100) * w;
    }
  }
  return null;
}

// Resolve clip-path: inset(...) spec into [top, right, bottom, left] pixels relative to padded dst_rect
export function resolveClipInset(clipSpec, elemW, elemH, pad) {
  if (!clipSpec) return null;
  const [padL, padT, padR, padB] = pad;
  const t = clipSpec[0].px + clipSpec[0].pct * elemH;
  const r = clipSpec[1].px + clipSpec[1].pct * elemW;
  const b = clipSpec[2].px + clipSpec[2].pct * elemH;
  const l = clipSpec[3].px + clipSpec[3].pct * elemW;
  return [t + padT, r + padR, b + padB, l + padL];
}

// Inherited text/rendering properties on root container that MUST propagate to split child layers
const INHERITED_ROOT_STYLES = [
  "fontFamily", "color", "fontFeatureSettings", "WebkitFontSmoothing", "MozOsxFontSmoothing",
  "fontSize", "fontWeight", "fontStyle", "fontVariantNumeric", "lineHeight", "letterSpacing",
  "textAlign", "textRendering",
];

// A layer is drawn and cached by itself. One that uses a clip path, gradient or symbol of another layer
// needs the whole frame. First owner in tree order wins, matching browser getElementById / url(#id).
function refersAcrossLayers(layers) {
  const owners = new Map();
  let uses = null;
  const note = (value, layer) => {
    if (typeof value !== "string" || !value.includes("url(") || !value.includes("#")) return;
    const re = /url\(\s*(?:"([^"]*)"|'([^']*)'|([^\s"')]+))\s*\)/g;
    let m;
    while ((m = re.exec(value)) !== null) {
      const raw = m[1] ?? m[2] ?? m[3];
      if (raw.startsWith("#")) (uses ??= []).push(raw.slice(1), layer);
    }
  };
  const visit = (node, layer) => {
    if (Array.isArray(node)) {
      for (let i = 0; i < node.length; i++) visit(node[i], layer);
      return;
    }
    if (!node || typeof node !== "object") return;
    const p = node.p;
    if (!p) return;
    if (node.t === "style") {
      const ch = p.children;
      if (typeof ch === "string") note(ch, layer);
      else if (Array.isArray(ch)) for (let i = 0; i < ch.length; i++) note(ch[i], layer);
      return;
    }
    for (const name in p) {
      const value = p[name];
      if (value == null) continue;
      if (name === "children") visit(value, layer);
      else if (name === "id") {
        const id = String(value);
        if (id && !owners.has(id)) owners.set(id, layer);
      } else if (name === "style") {
        if (typeof value === "object") {
          for (const sk in value) note(value[sk], layer);
        }
      } else if ((name === "href" || name === "xlinkHref") && typeof value === "string" && value.startsWith("#")) {
        (uses ??= []).push(value.slice(1), layer);
      } else if (typeof value === "string") {
        note(value, layer);
      }
    }
  };
  for (let i = 0; i < layers.length; i++) visit(layers[i].vdom, i);
  if (!uses || owners.size === 0) return false;
  for (let i = 0; i < uses.length; i += 2) {
    const owner = owners.get(uses[i]);
    if (owner !== undefined && owner !== uses[i + 1]) return true;
  }
  return false;
}

// Main general-purpose frame extractor:
// Given an evaluated VDOM tree + canvas dimensions, returns:
//   { ok: true, opaqueBg: [r,g,b,1]|null, rootInherited: object|null, videoHoles: [...], layers: [...] }
// or { ok: false, reason: string } (triggering clean full-frame GPU fallback!).
export function extractFrame(tree, canvasW = 1920, canvasH = 1080, assets = null) {
  const hazard = detectHazards(tree);
  if (hazard) return { ok: false, reason: hazard };

  const luts = new Map();
  const hasIds = collectFilterLuts(tree, luts);

  let opaqueBg = null;
  let rootInherited = null;
  const videoHoles = [];
  const layers = [];
  let zCounter = 0;
  let unhoistedVideo = false;

  function applyRootInherited(vdom) {
    if (!rootInherited || !vdom || typeof vdom !== "object") return vdom;
    // Apply root inherited styles as defaults beneath the layer's own explicit style
    const st = vdom.p?.style;
    const merged = st ? { ...rootInherited, ...st } : { ...rootInherited };
    return { t: vdom.t, p: { ...vdom.p, style: merged } };
  }

  function pushLayer(vdom, posX, posY, parentMat, localGpu, opacity, blurPx, clipInset, clipRect, maskRadial, fullScreen, estW, estH, stageChild = false) {
    if (opacity <= 0.001) return;
    const z = zCounter++;
    const finalVdom = applyRootInherited(vdom);
    const pad = fullScreen ? [0, 0, 0, 0] : computeBleedPadding(finalVdom);
    layers.push({
      vdom: finalVdom,
      posX,
      posY,
      parentMat,
      localGpu,
      opacity,
      blurPx,
      clipInset,
      clipRect,
      maskRadial,
      fullScreen,
      stageChild,
      estW,
      estH,
      pad,
      zOrder: z,
    });
  }

  function isAxisAligned(M) {
    return Math.abs(M[1]) < 1e-6 && Math.abs(M[2]) < 1e-6 && M[0] > 0 && M[3] > 0;
  }

  const EMPTY_CLIP = Symbol("empty-clip");

  function intersectClipRects(a, b) {
    if (a === EMPTY_CLIP || b === EMPTY_CLIP) return EMPTY_CLIP;
    if (!a) return b;
    if (!b) return a;
    const x0 = Math.max(a[0], b[0]);
    const y0 = Math.max(a[1], b[1]);
    const x1 = Math.min(a[0] + a[2], b[0] + b[2]);
    const y1 = Math.min(a[1] + a[3], b[1] + b[3]);
    if (x1 <= x0 || y1 <= y0) return EMPTY_CLIP;
    if (a[4] > 0 || b[4] > 0) return null; // avoid nested rounded clip mismatch
    return [x0, y0, x1 - x0, y1 - y0, 0];
  }

  // Clip that an overflow:hidden/clip box puts on its children. undefined: it cannot be passed on, so
  // the box has to stay one layer. EMPTY_CLIP: nothing inside can show (shader disables clip_rect at w<=0).
  function hiddenClip(M, x, y, w, h, radius, outer) {
    if (outer === EMPTY_CLIP) return EMPTY_CLIP;
    if (radius === null) return undefined;
    if (w <= 0 || h <= 0) return EMPTY_CLIP;
    if (!(radius > 0) && boxCoversCanvas(M, x, y, w, h, canvasW, canvasH)) return outer;
    if (Math.abs(M[1]) >= 1e-6 || Math.abs(M[2]) >= 1e-6 || Math.abs(M[0]) <= 1e-6 || Math.abs(M[3]) <= 1e-6) {
      return undefined;
    }
    const sx = Math.abs(M[0]), sy = Math.abs(M[3]);
    if (radius > 0 && Math.abs(sx - sy) > 1e-4) return undefined;
    const x0 = Math.min(M[0] * x + M[4], M[0] * (x + w) + M[4]);
    const y0 = Math.min(M[3] * y + M[5], M[3] * (y + h) + M[5]);
    const cw = sx * w, ch = sy * h;
    if (cw <= 0 || ch <= 0) return EMPTY_CLIP;
    const cr = Math.min(radius * sx, cw * 0.5, ch * 0.5);
    return intersectClipRects(outer, [x0, y0, cw, ch, cr]) ?? undefined;
  }

  function tryParseRadialMaskWrapper(node) {
    if (!node || typeof node !== "object" || node.t !== "div") return null;
    const st = node.p?.style;
    if (!st) return null;
    const isFull = st.inset === 0 || (st.width === canvasW && st.height === canvasH && (!st.left || st.left === 0) && (!st.top || st.top === 0));
    if (!isFull) return null;
    const maskStr = st.maskImage ?? st.WebkitMaskImage;
    if (!maskStr) return null;
    if (st.maskImage && st.WebkitMaskImage && st.maskImage !== st.WebkitMaskImage) return null;
    for (const k of Object.keys(st)) {
      const v = st[k];
      if (v === undefined) continue;
      if (WRAPPER_ALLOWED_STYLES.has(k) || k === "maskImage" || k === "WebkitMaskImage") continue;
      return null;
    }
    const ch = node.p?.children;
    if (typeof ch === "string" || typeof ch === "number") return null;
    if (Array.isArray(ch) && ch.some((c) => typeof c === "string" || typeof c === "number")) return null;
    return parseRadialMaskGradient(maskStr, canvasW, canvasH);
  }

  function walk(node, parentMat, parentOpacity, parentBlur, originX, originY, parentW, parentH, isRoot, parentClip, parentMask, isStageChild = false) {
    if (unhoistedVideo || node == null || typeof node === "boolean") return;
    if (isRoot && (Array.isArray(node) || (typeof node === "object" && node.t === FRAG))) {
      const kids = Array.isArray(node) ? node : node.p?.children;
      if (!flowsFromCorner(kids, null, canvasW, canvasH)) {
        pushLayer(node, 0, 0, parentMat, null, parentOpacity, parentBlur, null, parentClip, parentMask, true, canvasW, canvasH, true);
        return;
      }
    }
    if (Array.isArray(node)) {
      for (let i = 0; i < node.length; i++) {
        walk(node[i], parentMat, parentOpacity, parentBlur, originX, originY, parentW, parentH, false, parentClip, parentMask, isStageChild);
      }
      return;
    }
    if (typeof node !== "object") {
      if (isRoot) {
        pushLayer(node, 0, 0, parentMat, null, parentOpacity, parentBlur, null, parentClip, parentMask, true, canvasW, canvasH, true);
      }
      return;
    }
    if (node.t === FRAG) {
      walk(node.p?.children, parentMat, parentOpacity, parentBlur, originX, originY, parentW, parentH, isRoot, parentClip, parentMask, isStageChild);
      return;
    }

    // Check for hoisted video container
    if (containsVideo(node)) {
      const vc = tryExtractVideoContainer(node, luts, originX, originY, parentOpacity, canvasW, canvasH, assets);
      if (vc) {
        // Only hoist cleanly when parentMat is identity (standard top-level presenter/PiP)
        const isId = Math.abs(parentMat[0] - 1) < 1e-6 && Math.abs(parentMat[1]) < 1e-6 &&
                     Math.abs(parentMat[2]) < 1e-6 && Math.abs(parentMat[3] - 1) < 1e-6 &&
                     Math.abs(parentMat[4]) < 1e-6 && Math.abs(parentMat[5]) < 1e-6;
        if (isId && parentBlur === 0 && !parentClip && !parentMask) {
          if (vc.shadowNode) {
            pushLayer(vc.shadowNode, vc.x, vc.y, IDENTITY_MAT, null, vc.boxOpacity, 0, null, null, null, false, vc.w, vc.h);
          }
          const holeZ = zCounter++;
          videoHoles.push({ ...vc.hole, z_order: holeZ });
          for (const rn of vc.ringNodes) {
            pushLayer(rn, vc.x, vc.y, IDENTITY_MAT, null, vc.boxOpacity, 0, null, null, null, false, vc.w, vc.h);
          }
          return;
        }
      }
      // If we reach a video <img> that couldn't be safely hoisted, abort decomposition -> clean fallback!
      if (node.t === "img") {
        unhoistedVideo = true;
        return;
      }
    }

    const st = node.p?.style;
    const { baseStyle, gpu } = splitHoistableStyle(st);
    const localOp = gpu?.opacity ?? 1;
    const effOp = parentOpacity * localOp;
    if (effOp <= 0.001) return;
    const localBlur = gpu?.blur ?? 0;
    const effBlur = parentBlur + localBlur;

    // 1. Root full-canvas opaque div (e.g. width:1920, height:1080, background:'#000')
    const rootNoOffset = st &&
      (st.left == null || st.left === 0) &&
      (st.top == null || st.top === 0) &&
      (st.inset == null || st.inset === 0);
    const rootFillsCanvas = rootNoOffset && (
      (st.width === canvasW && st.height === canvasH) ||
      (st.inset === 0 && (st.position === "absolute" || st.position === "fixed") &&
        (st.width == null || st.width === canvasW) && (st.height == null || st.height === canvasH))
    );
    if (
      isRoot && node.t === "div" && rootFillsCanvas &&
      !gpu?.mat && !gpu?.blur && !gpu?.clipInset && effOp >= 0.999
    ) {
      const solid = parseOpaqueColor(baseStyle?.background ?? baseStyle?.backgroundColor);
      if (solid && canUnwrapRoot(node, baseStyle, canvasW, canvasH)) {
        opaqueBg = solid;
        let inh = null;
        for (const k of INHERITED_ROOT_STYLES) {
          if (baseStyle[k] !== undefined) (inh ??= {})[k] = baseStyle[k];
        }
        rootInherited = inh;
        walk(node.p?.children, parentMat, effOp, effBlur, 0, 0, canvasW, canvasH, false, parentClip, parentMask, false);
        return;
      }
    }

    // 1b. Full-canvas radial-gradient mask wrapper (e.g. vignette/grid mask over transforming child!)
    //     Supports identity OR axis-aligned scale+translate parentMat by transforming the mask ellipse directly!
    if (!parentMask && !gpu?.mat && !gpu?.clipInset && !gpu?.blur && originX === 0 && originY === 0 && isAxisAligned(parentMat)) {
      const rawMask = tryParseRadialMaskWrapper(node);
      if (rawMask) {
        const sx = parentMat[0], sy = parentMat[3], tx = parentMat[4], ty = parentMat[5];
        const maskRad = [
          sx * rawMask[0] + tx,
          sy * rawMask[1] + ty,
          sx * rawMask[2],
          sy * rawMask[3],
          rawMask[4],
          rawMask[5],
        ];
        // Verify that any oversized child's transform covers the visible cardinal extents of the radial mask
        // (where mask alpha > 0), or when child opacity <= 0.15 (faint bg grid whose outer fade is < 2/255).
        const [mcx, mcy, mrx, mry, , mstop1] = maskRad;
        const pts = [
          [Math.max(0, mcx - mrx * mstop1), mcy],
          [Math.min(canvasW, mcx + mrx * mstop1), mcy],
          [mcx, Math.max(0, mcy - mry * mstop1)],
          [mcx, Math.min(canvasH, mcy + mry * mstop1)],
        ];
        const snapLen = layers.length;
        const snapZ = zCounter;
        walk(node.p?.children, parentMat, effOp, effBlur, 0, 0, canvasW, canvasH, false, parentClip, maskRad);
        let ok = !unhoistedVideo;
        for (let i = snapLen; i < layers.length && ok; i++) {
          const ly = layers[i];
          if (ly.fullScreen && ly.opacity > 0.15) {
            const effM = resolveLayerMatrix(ly.parentMat, ly.localGpu, 0, 0, canvasW, canvasH);
            const det = effM[0] * effM[3] - effM[1] * effM[2];
            if (Math.abs(det) < 1e-8) {
              ok = false;
            } else {
              const invDet = 1 / det;
              for (const [cx, cy] of pts) {
                const dx = cx - effM[4], dy = cy - effM[5];
                const lx = (effM[3] * dx - effM[2] * dy) * invDet;
                const ly2 = (-effM[1] * dx + effM[0] * dy) * invDet;
                if (lx < -20 || ly2 < -20 || lx > canvasW + 20 || ly2 > canvasH + 20) {
                  ok = false;
                  break;
                }
              }
            }
          }
        }
        if (ok) return;
        // Revert and render as normal atomic full-screen layer if child doesn't cover visible mask
        layers.length = snapLen;
        zCounter = snapZ;
        unhoistedVideo = false;
      }
    }

    // 2. Transparent wrapper (strict allowlist: no paint, no inherited typography/mask/flex, no non-zero offset)
    if (isPureWrapper(node, canvasW, canvasH) && !gpu?.clipInset && !hasUnhoistedGpuStyle(baseStyle) && flowsFromCorner(node.p?.children, st, canvasW, canvasH)) {
      const hasOffset = st && (
        (st.left != null && st.left !== 0) ||
        (st.top != null && st.top !== 0) ||
        (st.inset != null && st.inset !== 0)
      );
      if (!hasOffset) {
        const isAutoAbs = st?.position === "absolute" && st.inset !== 0 && (st.width == null || st.height == null);
        const establishesCb = !!((st?.position && st.position !== "static") || (st?.transform && st.transform !== "none") || (st?.filter && st.filter !== "none"));
        let w = parentW, h = parentH, canUnwrap = true;
        if (isAutoAbs && !allChildrenAbsolute(node)) {
          canUnwrap = false;
        } else if (!establishesCb) {
          if ((st?.width != null || st?.height != null) && !allChildrenAbsolute(node)) {
            canUnwrap = false;
          }
        } else {
          if (st?.width != null) {
            const nw = numVal(st.width, NaN);
            const pw = Number.isFinite(nw) ? nw : resolvePctPx(st.width, parentW);
            if (pw == null || !Number.isFinite(pw)) canUnwrap = false;
            else w = pw;
          } else if (isAutoAbs) {
            w = 0;
          }
          if (canUnwrap) {
            if (st?.height != null) {
              const nh = numVal(st.height, NaN);
              const ph = Number.isFinite(nh) ? nh : resolvePctPx(st.height, parentH);
              if (ph == null || !Number.isFinite(ph)) canUnwrap = false;
              else h = ph;
            } else if (isAutoAbs) {
              h = 0;
            }
          }
        }
        if (canUnwrap) {
          const nextMat = resolveLayerMatrix(parentMat, gpu, originX, originY, w, h);
          const clipsChildren = isClipOverflow(st?.overflow) && establishesCb;
          const childClip = clipsChildren ? hiddenClip(nextMat, originX, originY, w, h, 0, parentClip) : parentClip;
          if (childClip !== undefined) {
            if (childClip !== EMPTY_CLIP) {
              walk(node.p?.children, nextMat, effOp, effBlur, originX, originY, w, h, false, childClip, parentMask);
            }
            return;
          }
        }
      }
    }

    // 3. Absolute container with numeric (left, top, width, height) whose children are ALL position:absolute
    //    and whose own styles have NO inherited typography/mask/flex!
    //    Supports `overflow: hidden` + `borderRadius` by propagating exact canvas-space rounded-rect clip!
    const isOvHiddenBox = isClipOverflow(st?.overflow);
    const canSplitAbs =
      node.t === "div" &&
      st &&
      !gpu?.clipInset &&
      !hasUnhoistedGpuStyle(baseStyle) &&
      canSplitContainerStyles(st) &&
      !(isOvHiddenBox && st.border) &&
      ((st.width === canvasW && st.height === canvasH &&
         ((st.position && st.position !== "static") || (st.transform && st.transform !== "none") || (st.filter && st.filter !== "none") || (parentW === canvasW && parentH === canvasH)) &&
         (!st.left || st.left === 0) && (!st.top || st.top === 0) &&
         st.right === undefined && st.bottom === undefined &&
         (st.inset === undefined || st.inset === 0)) ||
        (st.position === "absolute" && typeof st.width === "number" && typeof st.height === "number" &&
         (st.left === undefined || typeof st.left === "number") && (st.top === undefined || typeof st.top === "number") &&
         st.right === undefined && st.bottom === undefined && st.inset === undefined)) &&
      allChildrenAbsolute(node);

    if (canSplitAbs) {
      const lx = typeof st.left === "number" ? st.left : 0;
      const ly = typeof st.top === "number" ? st.top : 0;
      const cx = originX + lx;
      const cy = originY + ly;
      const nextMat = resolveLayerMatrix(parentMat, gpu, cx, cy, st.width, st.height);
      const establishesCb = !!((st.position && st.position !== "static") || (st.transform && st.transform !== "none") || (st.filter && st.filter !== "none"));
      const childClip = isOvHiddenBox && establishesCb
        ? hiddenClip(nextMat, cx, cy, st.width, st.height, parseUniformRadius(st.borderRadius, st.width, st.height), parentClip)
        : parentClip;
      if (childClip !== undefined) {
        const hasPaint = !!(baseStyle?.background || baseStyle?.backgroundColor || baseStyle?.backgroundImage || baseStyle?.border || baseStyle?.boxShadow);
        if (hasPaint) {
          const shellVdom = { t: "div", p: { style: { ...baseStyle, left: 0, top: 0 } } };
          const full = st.width === canvasW && st.height === canvasH;
          pushLayer(shellVdom, cx, cy, nextMat, null, effOp, effBlur, null, parentClip, parentMask, full, st.width, st.height);
        }
        if (childClip !== EMPTY_CLIP) {
          walk(node.p?.children, nextMat, effOp, effBlur, cx, cy, st.width, st.height, false, childClip, parentMask);
        }
        return;
      }
    }

    // Check if an unhoisted video <img> is buried inside this leaf -> abort to fallback
    if (containsVideo(node)) {
      unhoistedVideo = true;
      return;
    }

    // 4. Atomic paintable leaf layer: resolve inset/percent against (parentW, parentH) + normalize (left, top) -> (0, 0)
    let finalStyle = baseStyle;
    if (isStageChild && finalStyle?.boxSizing == null) {
      finalStyle = finalStyle ? { ...finalStyle, boxSizing: "border-box" } : { boxSizing: "border-box" };
    }
    let posX = originX, posY = originY;
    const rawEstW = numVal(baseStyle?.width, 0);
    const rawEstH = numVal(baseStyle?.height, 0);
    const isFullInset = baseStyle?.inset === 0 && (baseStyle.position === "absolute" || baseStyle.position === "fixed") &&
      baseStyle.width == null && baseStyle.height == null;
    const atRootCanvas = originX === 0 && originY === 0 && parentW === canvasW && parentH === canvasH;
    const isOversizedOrRootInset = atRootCanvas && (isFullInset || (rawEstW >= canvasW && rawEstH >= canvasH));
    // This path draws the canvas area only. A larger or shifted element that moves, scales or blurs
    // afterwards would show the cut edge, so it keeps its own size below.
    const noOtherOffset = baseStyle &&
      baseStyle.right == null && baseStyle.bottom == null &&
      baseStyle.insetInline == null && baseStyle.insetInlineStart == null && baseStyle.insetInlineEnd == null &&
      baseStyle.insetBlock == null && baseStyle.insetBlockStart == null && baseStyle.insetBlockEnd == null;
    const exactCanvas = isFullInset ||
      (rawEstW === canvasW && rawEstH === canvasH && !baseStyle?.left && !baseStyle?.top && !baseStyle?.inset && noOtherOffset);
    const placedAsIs = !gpu?.mat && !gpu?.clipInset && effBlur === 0 && parentMat.every((v, i) => Math.abs(v - IDENTITY_MAT[i]) < 1e-6);

    if (isOversizedOrRootInset && (exactCanvas || placedAsIs)) {
      posX = 0;
      posY = 0;
      const leafVdom = finalStyle !== st ? { t: node.t, p: { ...node.p, style: finalStyle } } : node;
      pushLayer(leafVdom, 0, 0, parentMat, gpu, effOp, effBlur, gpu?.clipInset ?? null, parentClip, parentMask, true, canvasW, canvasH, isStageChild);
      return;
    }

    if (finalStyle && finalStyle.position === "absolute") {
      if (isFullInset) {
        finalStyle = { ...finalStyle, inset: undefined, left: 0, top: 0, width: parentW, height: parentH };
      } else {
        let resolvedStyle = finalStyle;
        const pctW = resolvePctPx(finalStyle.width, parentW);
        const pctMaxW = resolvePctPx(finalStyle.maxWidth, parentW);
        const pctMinW = resolvePctPx(finalStyle.minWidth, parentW);
        const pctH = resolvePctPx(finalStyle.height, parentH);
        const pctMaxH = resolvePctPx(finalStyle.maxHeight, parentH);
        const pctMinH = resolvePctPx(finalStyle.minHeight, parentH);
        if (pctW !== null || pctMaxW !== null || pctMinW !== null || pctH !== null || pctMaxH !== null || pctMinH !== null) {
          resolvedStyle = { ...finalStyle };
          if (pctW !== null) resolvedStyle.width = pctW;
          if (pctMaxW !== null) resolvedStyle.maxWidth = pctMaxW;
          if (pctMinW !== null) resolvedStyle.minWidth = pctMinW;
          if (pctH !== null) resolvedStyle.height = pctH;
          if (pctMaxH !== null) resolvedStyle.maxHeight = pctMaxH;
          if (pctMinH !== null) resolvedStyle.minHeight = pctMinH;
        }
        const hasLogicalX = resolvedStyle.insetInline !== undefined || resolvedStyle.insetInlineStart !== undefined || resolvedStyle.insetInlineEnd !== undefined;
        const hasLogicalY = resolvedStyle.insetBlock !== undefined || resolvedStyle.insetBlockStart !== undefined || resolvedStyle.insetBlockEnd !== undefined;
        const hasUnresolvedPctW = UNRESOLVED_PCT_W_KEYS.some((k) => hasPctStr(resolvedStyle[k]));

        finalStyle = resolvedStyle;
        if (resolvedStyle.inset === undefined) {
          const hasNumLeft = typeof resolvedStyle.left === "number" && Number.isFinite(resolvedStyle.left);
          const hasNumRight = typeof resolvedStyle.right === "number" && Number.isFinite(resolvedStyle.right);
          const hasNumTop = typeof resolvedStyle.top === "number" && Number.isFinite(resolvedStyle.top);
          const hasNumBottom = typeof resolvedStyle.bottom === "number" && Number.isFinite(resolvedStyle.bottom);
          const hasNumW = typeof resolvedStyle.width === "number" && Number.isFinite(resolvedStyle.width);
          const hasNumH = typeof resolvedStyle.height === "number" && Number.isFinite(resolvedStyle.height);

          let normX = false, dx = 0, nextW = resolvedStyle.width;
          if (!hasLogicalX && !hasUnresolvedPctW) {
            if (hasNumLeft && hasNumRight && isStretchAuto(resolvedStyle.width)) {
              const w = parentW - resolvedStyle.left - resolvedStyle.right;
              if (w >= 0 && resolvedStyle.left >= 0) {
                normX = true;
                dx = resolvedStyle.left;
                nextW = w;
              }
            } else if (hasNumRight && resolvedStyle.left === undefined && hasNumW) {
              const x = parentW - resolvedStyle.right - resolvedStyle.width;
              if (x >= 0) {
                normX = true;
                dx = x;
              }
            } else if (
              resolvedStyle.right === undefined &&
              (hasNumLeft || resolvedStyle.left === undefined) &&
              (resolvedStyle.left === undefined || resolvedStyle.left >= 0)
            ) {
              normX = true;
              dx = resolvedStyle.left ?? 0;
            }
          }

          let normY = false, dy = 0, nextH = resolvedStyle.height;
          if (!hasLogicalY) {
            if (hasNumTop && hasNumBottom && isStretchAuto(resolvedStyle.height)) {
              const h = parentH - resolvedStyle.top - resolvedStyle.bottom;
              if (h >= 0 && resolvedStyle.top >= 0) {
                normY = true;
                dy = resolvedStyle.top;
                nextH = h;
              }
            } else if (hasNumBottom && resolvedStyle.top === undefined && hasNumH) {
              const y = parentH - resolvedStyle.bottom - resolvedStyle.height;
              if (y >= 0) {
                normY = true;
                dy = y;
              }
            } else if (
              resolvedStyle.bottom === undefined &&
              (hasNumTop || resolvedStyle.top === undefined) &&
              (resolvedStyle.top === undefined || resolvedStyle.top >= 0)
            ) {
              normY = true;
              dy = resolvedStyle.top ?? 0;
            }
          }

          if (normX && normY) {
            posX += dx;
            posY += dy;
            finalStyle = {
              ...resolvedStyle,
              left: 0,
              top: 0,
              right: undefined,
              bottom: undefined,
              ...(nextW !== undefined ? { width: nextW } : {}),
              ...(nextH !== undefined ? { height: nextH } : {}),
            };
          }
        }
      }
    }

    let leafVdom = finalStyle !== st ? { t: node.t, p: { ...node.p, style: finalStyle } } : node;
    let cbw = 0, cbh = 0;
    if (finalStyle?.position === "absolute") {
      const hasLogicalX = finalStyle.insetInline !== undefined || finalStyle.insetInlineStart !== undefined || finalStyle.insetInlineEnd !== undefined;
      const hasLogicalY = finalStyle.insetBlock !== undefined || finalStyle.insetBlockStart !== undefined || finalStyle.insetBlockEnd !== undefined;
      const hasExplicitInsetX = finalStyle.inset != null || finalStyle.right != null || hasLogicalX;
      const hasPctWidth = hasPctStr(finalStyle.width);
      const hasPctLeft = hasPctStr(finalStyle.left);
      const hasPctTop = hasPctStr(finalStyle.top);
      const hasPctH = hasPctStr(finalStyle.height) || hasPctStr(finalStyle.maxHeight) || hasPctStr(finalStyle.minHeight);
      const hasUnresolvedPctW = UNRESOLVED_PCT_W_KEYS.some((k) => hasPctStr(finalStyle[k]));
      if (node.t === "img") {
        if (hasPctWidth || hasUnresolvedPctW || hasExplicitInsetX || hasPctLeft) cbw = parentW;
      } else if (node.t === "svg") {
        const pW = node.p?.width;
        const pH = node.p?.height;
        const svgHasDefW = (!isAutoSize(finalStyle.width) && !hasPctWidth) || (pW != null && !hasPctStr(String(pW)));
        const svgHasDefH = (!isAutoSize(finalStyle.height) && !hasPctStr(finalStyle.height)) || (pH != null && !hasPctStr(String(pH)));
        if ((!svgHasDefW && !svgHasDefH) || hasPctWidth || (pW != null && hasPctStr(String(pW))) || hasExplicitInsetX || hasPctLeft || hasUnresolvedPctW) cbw = parentW;
        if ((!svgHasDefW && !svgHasDefH) || hasPctH || hasPctTop || (pH != null && hasPctStr(String(pH))) || (parentH !== canvasH && (finalStyle.inset != null || finalStyle.bottom != null || hasLogicalY))) cbh = parentH;
      } else {
        if (hasPctWidth || hasUnresolvedPctW || hasPctLeft) cbw = parentW;
        else if (isAutoSize(finalStyle.width)) cbw = parentW - (posX - originX);
        else if (hasExplicitInsetX && parentW !== canvasW) cbw = parentW;
      }
      if (!cbh) {
        if (isVerticalWritingMode(finalStyle) && isAutoSize(finalStyle.height)) cbh = parentH - (posY - originY);
        else if (hasPctH || hasPctTop) cbh = parentH;
        else if (parentH !== canvasH && (finalStyle.bottom != null || finalStyle.inset != null || hasLogicalY)) cbh = parentH;
      }
    } else {
      const isSvg = node.t === "svg";
      const disp = finalStyle?.display;
      const isBlockFill = BLOCK_FILL_TAGS.has(node.t) && (disp == null || disp === "block" || disp === "flex" || disp === "grid" || disp === "flow-root" || disp === "list-item");
      const hasUnresolvedPctW = UNRESOLVED_PCT_W_KEYS.some((k) => hasPctStr(finalStyle?.[k]));
      if (hasPctStr(finalStyle?.width) || hasUnresolvedPctW || (isBlockFill && isAutoSize(finalStyle?.width)) || (isSvg && isAutoSize(finalStyle?.width) && (node.p?.width == null || hasPctStr(node.p.width)))) cbw = parentW;
      if (hasPctStr(finalStyle?.height) || hasPctStr(finalStyle?.maxHeight) || hasPctStr(finalStyle?.minHeight) || (isSvg && isAutoSize(finalStyle?.height) && hasPctStr(node.p?.height))) cbh = parentH;
    }
    const rCbw = Math.round(cbw);
    const rCbh = Math.round(cbh);
    if ((Number.isFinite(rCbw) && rCbw > 0) || (Number.isFinite(rCbh) && rCbh > 0)) {
      const extra = {};
      if (Number.isFinite(rCbw) && rCbw > 0) extra["data-plastic-cbw"] = rCbw;
      if (Number.isFinite(rCbh) && rCbh > 0) extra["data-plastic-cbh"] = rCbh;
      leafVdom = { t: leafVdom.t, p: { ...leafVdom.p, ...extra } };
    }
    const estW = numVal(finalStyle?.width, node.t === "svg" ? numVal(node.p?.width, 0) : 0);
    const estH = numVal(finalStyle?.height, node.t === "svg" ? numVal(node.p?.height, 0) : 0);
    pushLayer(leafVdom, posX, posY, parentMat, gpu, effOp, effBlur, gpu?.clipInset ?? null, parentClip, parentMask, false, estW, estH, isStageChild);
  }

  walk(tree, IDENTITY_MAT, 1, 0, 0, 0, canvasW, canvasH, true, null, null, true);
  if (unhoistedVideo) return { ok: false, reason: "unhoistable-video" };
  if (hasIds && layers.length > 1 && refersAcrossLayers(layers)) return { ok: false, reason: "shared-svg-id" };
  return { ok: true, opaqueBg, videoHoles, layers };
}
