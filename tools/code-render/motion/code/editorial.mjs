import { editorialPalette } from "../editorial.mjs";
import { codeInk } from "./editorial-syntax.mjs";
import { highlightEditorial } from "./highlight.mjs";
import { orderedMatches } from "./match.mjs";

export { codeInk };

export const codeFill = Object.freeze({
  panel: editorialPalette.surface,
  focus: "#34312d",
  added: "#34312d",
  removed: "#30363c",
});

const syntaxRoles = new Map(Object.entries(codeInk).map(([role, ink]) => [ink.toUpperCase(), role]));

const plans = new WeakMap();
const files = new Map();
const tokenType = cell => /[\p{L}\p{N}\p{M}_$]/u.test(cell) ? "word" : cell.trim() ? "symbol" : "space";

export function sourceRows(source, language = "ts") {
  const key = JSON.stringify([source, language]);
  const hit = files.get(key);
  if (hit) return hit;
  const rows = highlightEditorial(source, language).lines.map(({ text, stops, cells, pieces: syntax, columns, length }) => {
    const pieces = [], roles = Array(length).fill("plain");
    let previous = null;
    for (const [index, cell] of cells.entries()) {
      const kind = tokenType(cell);
      if (previous && (kind !== previous || kind === "symbol")) pieces.push({ end: index });
      previous = kind;
    }
    for (const piece of syntax) {
      const role = syntaxRoles.get(piece.color.toUpperCase());
      // Most grammars style operators like keywords. Reserve that ink for words.
      if (role && (role !== "keyword" || tokenType(piece.text) === "word")) {
        roles.fill(role, piece.start, piece.end);
      }
    }
    return { text, stops, cells, pieces, roles, columns, length };
  });
  if (files.size >= 64) files.delete(files.keys().next().value);
  files.set(key, rows);
  return rows;
}

export function codeLine(row, from, to, clipped = false) {
  const end = clipped ? Math.max(from, to - 1) : to;
  let first = from;
  while (first < end && row.cells[first].trim() === "") first++;
  const leading = row.stops[first] - row.stops[from];
  const runs = [];
  const append = (role, text) => {
    const last = runs.at(-1);
    if (last?.role === role) last.text += text;
    else runs.push({ role, text });
  };
  for (let i = first; i < end; i++) append(row.roles[i], row.cells[i]);
  if (clipped) append("plain", "…");
  return { leading, runs };
}

export function diffRows(before, after) {
  let next = plans.get(before);
  if (!next) plans.set(before, next = new WeakMap());
  if (next.has(after)) return next.get(after);
  const slots = [];
  let i = 0;
  let j = 0;
  for (const [a, b] of [...orderedMatches(before, after), [before.length, after.length]]) {
    while (i < a || j < b) slots.push({
      before: i < a ? { row: before[i], number: ++i, cue: "−" } : undefined,
      after: j < b ? { row: after[j], number: ++j, cue: "+" } : undefined,
    });
    if (a < before.length) {
      const fixed = { row: before[i], number: ++i };
      slots.push({ fixed, afterRow: after[j], afterNumber: ++j });
    }
  }
  next.set(after, slots);
  return slots;
}

export function codeDiffPhase(time, duration) {
  const swap = duration / 2;
  const gap = Math.min(0.04, duration / 40);
  const after = time >= swap;
  // Leave a short empty beat instead of dimming readable ink on either side.
  return { after, showChanges: after ? time >= swap + gap : time < swap - gap };
}

export function codeWrap(row, columns, continuation = 0) {
  const lines = [];
  let start = 0;
  const limit = () => Math.max(1, columns - (lines.length ? continuation : 0));
  while (row.columns - row.stops[start] > limit()) {
    const available = limit();
    let end = start + 1;
    while (row.stops[end + 1] - row.stops[start] <= available) end++;
    // Keep member access intact. Prefer a break after whitespace, a comma or
    // a call opener; split a single overlong token only as a last resort.
    const preferred = row.pieces.findLast(({ end: at }) => at > start && at <= end &&
      (row.cells[at - 1]?.trim() === "" || [",", "("].includes(row.cells[at - 1])) &&
      row.cells[at]?.trim() !== "");
    const boundary = (preferred ?? row.pieces.findLast(({ end: at }) =>
      at <= end && at > start + available / 2 && row.cells[at - 1] !== "." && row.cells[at] !== "."))?.end;
    const cut = boundary ?? end;
    lines.push([start, cut]);
    start = cut;
    while (row.cells[start]?.trim() === "") start++;
  }
  lines.push([start, row.length]);
  return lines;
}

export function codeWindow(slots, first, last, limit) {
  const start = Math.max(0, Math.min(first - 1, slots.length - limit, last - limit));
  return slots.slice(start, start + limit);
}
