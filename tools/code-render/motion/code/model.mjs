import { clamp } from "../easing.mjs";
import { highlight } from "./highlight.mjs";
import { morphPlan } from "./match.mjs";

export const identity = Symbol("codeBlock");
export const mix = (a, b, u) => a + (b - a) * u;
const sample = (from, to, between) => (u, progress) =>
  progress === 0 ? from : progress === 1 ? to : between(clamp(u));
const document = doc => Object.freeze({ doc });

export function codeBlock(source, {
  lang = "ts", theme = "github-dark", id, x = 0, y = 0, fontSize = 24,
  padding = 20, radius = 12, width = 0, visibleLines, lineNumbers = false, cursor = true,
} = {}) {
  if (![x, y, fontSize, padding, radius, width].every(Number.isFinite) ||
    fontSize <= 0 || padding < 0 || radius < 0 || width < 0) {
    throw new RangeError("CodeBlock geometry must be finite and fontSize must be positive");
  }
  if (visibleLines !== undefined && (!Number.isInteger(visibleLines) || visibleLines < 1)) {
    throw new RangeError("visibleLines must be a positive integer");
  }
  return Object.freeze({
    kind: "code", [identity]: Symbol(), id, lang, theme, x, y, fontSize, padding, radius,
    width, visibleLines, lineNumbers, cursor, content: document(highlight(source, lang, theme)),
    emphasis: () => 1, scroll: 0, callout: null,
  });
}

function action(target, prepare, incoming = false) {
  if (!target?.[identity]) throw new TypeError("this animation requires a codeBlock");
  return Object.freeze({ target, prepare, incoming });
}

export function TypeOn(code, { by = "char" } = {}) {
  if (by !== "char" && by !== "line") throw new RangeError("TypeOn by must be char or line");
  return action(code, ({ content }) => {
    const { doc } = content;
    const at = progress => Object.freeze({ doc, typing: Object.freeze({ by, progress }) });
    return { content: sample(at(0), document(doc), at), visible: () => true };
  }, true);
}

function lineNumber(line) {
  if (!Number.isInteger(line) || line < 1) throw new RangeError("line numbers start at 1");
  return line;
}

function emphasis(code, lines, targetOpacity) {
  const selected = new Set((Array.isArray(lines) ? lines : [lines]).map(lineNumber));
  const opacity = line => targetOpacity(selected.has(line), selected.size);
  return action(code, state => ({
    emphasis: sample(state.emphasis, opacity, u => line => mix(state.emphasis(line), opacity(line), u)),
  }));
}

export const Focus = (code, lines) => emphasis(code, lines, (selected, size) => selected || !size ? 1 : 0.24);
export const Dim = (code, lines = []) => emphasis(code, lines, (selected, size) => selected || !size ? 0.24 : 1);

export function ScrollTo(code, line) {
  const row = lineNumber(line) - 1;
  return action(code, state => {
    const total = state.content.doc.lines.length;
    const to = Math.min(row, Math.max(0, total - (state.visibleLines ?? total)));
    return { scroll: sample(state.scroll, to, u => mix(state.scroll, to, u)) };
  });
}

export function Callout(code, line, text) {
  lineNumber(line);
  if (text !== null && (typeof text !== "string" || /[\r\n]/.test(text))) {
    throw new TypeError("Callout text must be one line or null");
  }
  return action(code, state => {
    const next = text ? Object.freeze({ line, text, opacity: 1 }) : null;
    const prev = state.callout;
    const fade = (note, opacity) => Object.freeze({ ...note, opacity });
    return {
      callout: sample(prev, next, u => {
        if (!prev) return next && fade(next, u);
        if (!next) return fade(prev, 1 - u);
        return u < 0.5 ? fade(prev, 1 - 2 * u) : fade(next, 2 * u - 1);
      }),
    };
  });
}

export function MorphCode(a, b) {
  const to = typeof b === "string" ? document(highlight(b, a?.lang, a?.theme)) : b?.[identity] && b.content;
  if (!to) throw new TypeError("MorphCode destination must be a source string or a codeBlock");
  return action(a, ({ content: from }) => {
    // Match lazily: a hold or an exact endpoint need not build a diff.
    const at = progress => Object.freeze({
      doc: from.doc, morph: Object.freeze({ to: to.doc, tokens: morphPlan(from.doc, to.doc), progress }),
    });
    return { content: sample(document(from.doc), to, at) };
  });
}
