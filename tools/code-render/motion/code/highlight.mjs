import { createHighlighterCoreSync } from "shiki/core";
import { createJavaScriptRegexEngine } from "shiki/engine/javascript";
import ts from "shiki/langs/typescript.mjs";
import tsx from "shiki/langs/tsx.mjs";
import js from "shiki/langs/javascript.mjs";
import jsx from "shiki/langs/jsx.mjs";
import rust from "shiki/langs/rust.mjs";
import python from "shiki/langs/python.mjs";
import go from "shiki/langs/go.mjs";
import swift from "shiki/langs/swift.mjs";
import json from "shiki/langs/json.mjs";
import bash from "shiki/langs/shellscript.mjs";
import css from "shiki/langs/css.mjs";
import html from "shiki/langs/html.mjs";
import markdown from "shiki/langs/markdown.mjs";
import sql from "shiki/langs/sql.mjs";
import yaml from "shiki/langs/yaml.mjs";
import diff from "shiki/langs/diff.mjs";
import dark from "shiki/themes/github-dark.mjs";
import light from "shiki/themes/github-light.mjs";
import { editorialSyntaxTheme } from "./editorial-syntax.mjs";

const grammars = { ts, tsx, js, jsx, rust, python, go, swift, json, bash, css, html, markdown, sql, yaml, diff };
const themes = { "github-dark": dark, "github-light": light };
const segmenter = new Intl.Segmenter("en", { granularity: "grapheme" });
const graphemes = text => Array.from(segmenter.segment(text), entry => entry.segment);
const piece = /[\p{L}\p{N}\p{M}_$]+|\s+|[^]/gu;
const cache = new Map();
const cacheSize = 64;
let highlighter;

// Keep one location for each source character, including a tab or newline.
// Display tabs at four-column stops, without turning them into four type steps.
function layoutLine(tokens, line, start, foreground) {
  if (tokens.length) {
    // Shiki can divide a grapheme between syntax spans. Segment the complete line.
    const text = tokens.map(token => token.content).join("");
    const cells = graphemes(text);
    let column = 0, offset = 0, span = 0;
    const stops = [0];
    const runs = [];
    const pieces = [];
    for (const [i, cell] of cells.entries()) {
      while (span + 1 < tokens.length && offset >= tokens[span + 1].offset - tokens[0].offset) span++;
      const color = tokens[span].color || foreground;
      const width = cell === "\t" ? 4 - column % 4 : 1;
      const display = cell === "\t" ? " ".repeat(width) : cell;
      const prev = runs.at(-1);
      if (prev && prev.color === color) {
        prev.cells.push(display);
      } else {
        runs.push({ column, color, start: i, cells: [display] });
      }
      column += width;
      offset += cell.length;
      stops.push(column);
    }
    for (const run of runs) {
      run.text = run.cells.join("");
      run.end = run.start + run.cells.length;
      // Split styled spans into lexical pieces so punctuation and identifiers
      // can move independently. Snap those boundaries out to whole graphemes.
      let index = run.start, count = 0, begin = run.start;
      for (const match of run.text.matchAll(piece)) {
        const end = match.index + match[0].length;
        while (index < run.end && count < end) count += run.cells[index++ - run.start].length;
        if (index === begin) continue;
        const text = run.cells.slice(begin - run.start, index - run.start).join("");
        if (text.trim()) {
          pieces.push(Object.freeze({
            text, line, start: begin, end: index, column: stops[begin],
            width: stops[index] - stops[begin], color: run.color,
          }));
        }
        begin = index;
      }
    }
    return Object.freeze({
      text, start, length: cells.length, columns: column, stops: Object.freeze(stops),
      cells: Object.freeze(cells), pieces: Object.freeze(pieces),
    });
  }
  const empty = Object.freeze([]);
  return Object.freeze({ text: "", start, length: 0, columns: 0, stops: Object.freeze([0]),
    cells: empty, pieces: empty });
}

export function highlight(code, lang, theme) {
  return highlightWithTheme(code, lang, theme);
}

export function highlightEditorial(code, lang) {
  return highlightWithTheme(code, lang, editorialSyntaxTheme.name, true);
}

function highlightWithTheme(code, lang, theme, editorial = false) {
  if (typeof code !== "string") throw new TypeError("codeBlock requires a source string");
  if (!Object.hasOwn(grammars, lang)) throw new RangeError(`unsupported CodeBlock language: ${lang}`);
  if (!editorial && !Object.hasOwn(themes, theme)) throw new RangeError(`unsupported CodeBlock theme: ${theme}`);
  const key = JSON.stringify([code, lang, theme]);
  if (cache.has(key)) {
    const hit = cache.get(key);
    cache.delete(key);
    cache.set(key, hit);
    return hit;
  }

  highlighter ??= createHighlighterCoreSync({
    engine: createJavaScriptRegexEngine({ forgiving: true }),
    langs: Object.values(grammars), themes: Object.values(themes),
  });
  if (editorial && !highlighter.getLoadedThemes().includes(theme)) {
    highlighter.loadThemeSync(editorialSyntaxTheme);
  }
  // Shiki's default wall-clock cutoff can cache partially colored lines
  // under load. Bound the work by input length instead of elapsed time.
  const { tokens, fg, bg } = highlighter.codeToTokens(code.replace(/\r\n?/g, "\n"), {
    lang, theme, tokenizeTimeLimit: 0, tokenizeMaxLineLength: 16_384,
  });
  let count = 0, columns = 0;
  const lines = tokens.map((tokens, line) => {
    const layout = layoutLine(tokens, line, count, fg);
    count += layout.length + 1;
    columns = Math.max(columns, layout.columns);
    return layout;
  });
  const pieces = lines.flatMap(line => line.pieces);
  const value = Object.freeze({
    lines: Object.freeze(lines), pieces: Object.freeze(pieces), count: Math.max(0, count - 1), columns, fg, bg, theme,
  });
  cache.set(key, value);
  if (cache.size > cacheSize) cache.delete(cache.keys().next().value);
  return value;
}
