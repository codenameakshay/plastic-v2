// Handwriting reveal: real text shown through a soft, slanted mask that moves left to right.
// The mask edge (where the ink is half visible) is the pen position, so a pen image can sit on
// the ink. Glyph widths come from canvas measureText with the same font string as the text.
// Everything comes from `time` and the props: no state, no randomness.

import { createElement as h } from "react";
import { allowed } from "../runtime/core.js";
import { easings } from "./easing.mjs";

const FEATHER = 0.35; // em, width of the soft edge
const SLANT = 12; // degrees, lean of the edge (cursive and italic lean right)
const GAP_SHARE = 0.15; // time of a space, as a share of an average glyph
const BREAK_SHARE = 1; // time of a line change, as a share of an average glyph
const GLIDE = 0.12; // seconds, the pen glides over a gap this long before the next word

let canvas;
const num = (v, fallback) => typeof v === "number" && Number.isFinite(v) ? v : typeof v === "string" && /^-?[\d.]+px$/.test(v) ? parseFloat(v) : fallback;
const clampSlant = (slant) => Number.isFinite(slant) ? Math.min(60, Math.max(-60, slant)) : SLANT;
const BOX_KEYS = ["position", "left", "top", "right", "bottom", "transform", "transformOrigin", "opacity", "zIndex", "filter"];

function layout(text, style, lineHeight) {
  const size = num(style.fontSize, 16);
  const font = `${style.fontStyle ?? "normal"} ${style.fontWeight ?? 400} ${size}px ${style.fontFamily ?? "Inter, sans-serif"}`;
  const c = (canvas ??= document.createElement("canvas").getContext("2d"));
  // Reset first so an unparseable font string cannot inherit an earlier call's font.
  c.font = "10px sans-serif";
  c.font = font;
  c.letterSpacing = `${num(style.letterSpacing, 0)}px`;
  const given = lineHeight ?? style.lineHeight; // a number below 5 is a multiple of the font size
  const lh = typeof given === "number" ? (given < 5 ? given * size : given) : num(given, 1.3 * size);
  const m = c.measureText("Hg");
  const ascent = m.fontBoundingBoxAscent ?? 0.8 * size, descent = m.fontBoundingBoxDescent ?? 0.2 * size;
  const baseline = (lh - ascent - descent) / 2 + ascent;
  const lines = String(text).split("\n").map((line, n) => {
    const chars = Array.from(line), xs = [0];
    let prefix = "";
    for (const ch of chars) { prefix += ch; xs.push(c.measureText(prefix).width); } // prefixes keep kerning
    return { text: line, chars, xs, width: xs[xs.length - 1], y: n * lh + baseline };
  });
  return { size, lh, lines, width: Math.max(0, ...lines.map((l) => l.width)), height: lines.length * lh };
}

// Ink segments in reading order, one per word: { line, t0, t1, e0, e1, bl, br }. The pen edge runs from
// e0 to e1 (baseline x), a little outside the word so the soft, leaning edge clears all of its ink.
// bl and br are hard limits in the gap on each side of the word: ink of the other words never shows
// through this word's feather, however narrow the space.
function plan(L, start, end, feather, slant, words) {
  const items = [];
  let word = 0;
  L.lines.forEach((line, n) => {
    if (n) items.push({ gap: BREAK_SHARE });
    for (let i = 0; i < line.chars.length;) {
      const blank = /\s/.test(line.chars[i]);
      let j = i + 1;
      while (j < line.chars.length && /\s/.test(line.chars[j]) === blank) j++;
      items.push(blank ? { gap: GAP_SHARE } : { line: n, x0: line.xs[i], x1: line.xs[j], word: word++ });
      i = j;
    }
  });
  const glyphs = L.lines.reduce((s, l) => s + l.chars.length, 0) || 1;
  const avg = L.lines.reduce((s, l) => s + l.width, 0) / glyphs;
  const weight = (it) => it.gap !== undefined ? it.gap * avg : it.x1 - it.x0;
  const sum = items.reduce((s, it) => s + weight(it), 0) || 1;
  const segs = [];
  let t = start;
  for (const it of items) {
    const dt = (end - start) * weight(it) / sum;
    if (it.gap === undefined) {
      const w = words && (words[it.word] ?? words[words.length - 1]);
      segs.push({ line: it.line, x0: it.x0, x1: it.x1, t0: w ? w.start : t, t1: w ? w.end : t + dt });
    }
    t += dt;
  }
  // The edge leans with slant: clear both ascenders and descenders on each side regardless of sign.
  const lean = Math.tan(slant * Math.PI / 180), up = L.lines[0].y + 0.2 * L.size, down = 0.4 * L.size;
  const leftRun = Math.max(up * lean, -down * lean), rightRun = Math.max(down * lean, -up * lean);
  const leftSplit = Math.max(0.3 * lean, -0.8 * lean) * L.size, rightSplit = Math.max(0.8 * lean, -0.3 * lean) * L.size;
  // The hard limit between two words sits in the gap, leaning like the edge: clear of the left word
  // and of the right word. A gap too narrow for both keeps the left word whole.
  const split = (a, b) => Math.max(a.x1 + leftSplit, Math.min((a.x1 + b.x0) / 2, b.x0 - rightSplit));
  segs.forEach((s, k) => {
    const prev = segs[k - 1]?.line === s.line && segs[k - 1], next = segs[k + 1]?.line === s.line && segs[k + 1];
    s.bl = prev ? split(prev, s) : -Infinity;
    s.br = next ? split(s, next) : Infinity;
    s.e0 = (prev ? s.x0 : Math.min(s.x0, 0)) - feather / 2 - leftRun;
    s.e1 = (next ? s.x1 : Math.max(s.x1, L.lines[s.line].width)) + feather / 2 + rightRun;
  });
  return segs;
}

const easeOf = (ease) => typeof ease === "function" ? ease : easings[ease] ?? easings.smooth;
const lerp = (a, b, u) => a + (b - a) * Math.min(1, Math.max(0, u));

// Pen and mask at `time`: { k, line, x, at, writing }. x is the pen on the baseline (px from the left
// of the text). at is the centre of the mask's soft edge; it equals x while a word is being written.
// Between words the pen is lifted: writing is false, and x glides to the next word while the mask holds.
function edge(segs, time, ease) {
  if (!segs.length || time <= segs[0].t0) return { k: 0, line: segs[0]?.line ?? 0, x: segs[0]?.e0 ?? 0, at: segs[0]?.e0 ?? 0, writing: false };
  let k = segs.length - 1;
  while (segs[k].t0 > time) k--;
  const s = segs[k], next = segs[k + 1];
  if (time < s.t1) { const x = lerp(s.e0, s.e1, ease((time - s.t0) / (s.t1 - s.t0))); return { k, line: s.line, x, at: x, writing: true }; }
  if (next && next.line === s.line) {
    const g0 = Math.max(s.t1, next.t0 - GLIDE);
    return { k, line: s.line, at: s.e1, x: time < g0 || !(next.t0 > g0) ? s.e1 : lerp(s.e1, next.e0, (time - g0) / (next.t0 - g0)), writing: false };
  }
  return { k, line: s.line, x: s.e1, at: s.e1, writing: false };
}

// Pen at `time`: { x, y, angle, progress, writing }. x and y are in the WriteOn box: x from the left of
// the text, y on the baseline of the current line, from the top of the box. angle is the slant of the
// edge in degrees. progress runs 0 to 1 from start to end. `writing` is false while the pen is lifted
// between words. Takes the same props as WriteOn.
export function writeOnPen({ time, text, start, end, style = {}, words, ease, lineHeight, slant = SLANT, feather = FEATHER }) {
  const angle = clampSlant(slant);
  const L = layout(text, style, lineHeight), f = Math.max(0, Number.isFinite(feather) ? feather * L.size : FEATHER * L.size);
  const segs = plan(L, start, end, f, angle, words);
  const e = edge(segs, time, easeOf(ease));
  return { x: e.x, y: L.lines[e.line].y, angle,
    progress: end > start ? Math.min(1, Math.max(0, (time - start) / (end - start))) : time >= end ? 1 : 0,
    writing: time > start && time < end && e.writing };
}

// <WriteOn time={time} text="Simti si likhai" start={7.4} end={9.4} style={{ fontFamily: "Marck Script", fontSize: 64, color: "#2b2723" }} />
// The box fits the text. Place it with left/top/transform in `style`; text is left aligned with no padding.
// Before `start` nothing shows (all of it with `hold`); at `end` and after, the plain text shows.
export function WriteOn({ time, text, start, end, style = {}, words, ease, lineHeight, slant = SLANT, feather = FEATHER, hold = false }) {
  const angle = clampSlant(slant);
  const L = layout(text, style, lineHeight);
  const box = {}, own = {};
  for (const k of Object.keys(style)) (BOX_KEYS.includes(k) ? box : own)[k] = style[k];
  const pad = Math.ceil(0.8 * L.size); // room so glyph overhang is not cut by the mask box
  const row = (line, n, mask) => h("div", { key: n, style: { ...own, position: "absolute", left: -pad, top: n * L.lh - pad,
    width: L.width, height: L.lh, padding: pad, margin: 0, boxSizing: "content-box", lineHeight: `${L.lh}px`, textAlign: "left",
    whiteSpace: "pre", ...(mask && { maskImage: mask }) } }, line.text);
  const outer = (rows) => h("div", { style: { position: "relative", ...box, width: L.width, height: L.height } }, rows);
  if (time >= end) return outer(L.lines.map((l, n) => row(l, n)));
  if (!(time > start)) return outer(hold ? L.lines.map((l, n) => row(l, n)) : null);
  const f = Math.max(0, Number.isFinite(feather) ? feather * L.size : FEATHER * L.size);
  const segs = plan(L, start, end, f, angle, words);
  if (!segs.length) return outer(null);
  const e = edge(segs, time, easeOf(ease)), seg = segs[e.k];
  const rad = angle * Math.PI / 180, sin = Math.sin(rad), cos = Math.cos(rad);
  const W = L.width + 2 * pad, H = L.lh + 2 * pad;
  // A CSS gradient at 90+angle degrees has iso-lines leaning with the pen stroke.
  // u maps a baseline x to its place on the gradient line. Opacity by x: 1 left of bl, 0 right of br,
  // and in between a ramp of width f centred on `at` (clear right of at + f/2).
  const u = (x) => (pad + x - W / 2) * cos + (pad + L.lines[e.line].y - e.line * L.lh - H / 2) * sin + (W * Math.abs(cos) + H * Math.abs(sin)) / 2;
  const alpha = (x) => x < seg.bl ? 1 : x >= seg.br ? 0 : f > 0 ? Math.min(1, Math.max(0, (e.at + f / 2 - x) / f)) : x <= e.at ? 1 : 0;
  const anchor = Math.min(seg.e0, Number.isFinite(seg.bl) ? seg.bl : seg.e0, -f) - 1e3;
  const stops = [`rgba(0,0,0,1) ${u(anchor)}px`];
  for (const x of [seg.bl, e.at - f / 2, e.at + f / 2, seg.br].filter(Number.isFinite).sort((a, b) => a - b)) {
    stops.push(`rgba(0,0,0,${alpha(x - 1e-6).toFixed(4)}) ${u(x)}px`, `rgba(0,0,0,${alpha(x + 1e-6).toFixed(4)}) ${u(x)}px`);
  }
  const mask = `linear-gradient(${90 + angle}deg, ${stops.join(", ")})`;
  return outer(L.lines.slice(0, e.line + 1).map((l, n) => row(l, n, n === e.line && mask)));
}

allowed.add(WriteOn);
