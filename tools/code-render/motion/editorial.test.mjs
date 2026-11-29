import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { barEntrance, editorialCue, editorialExit, editorialFrame, editorialTiming, formulaLabel, integerFigure, rankBeat, rankCaption } from "./editorial.mjs";
import { codeDiffPhase, codeFill, codeInk, codeLine, codeWrap, diffRows, sourceRows } from "./code/editorial.mjs";
import { FadeIn } from "./animations.mjs";
import { Circle } from "./shapes.mjs";
import { timeline } from "./timeline.mjs";

test("editorial code wraps whole graphemes and pins unchanged lines", () => {
  const before = sourceRows("\tconst café = '👩‍💻';\r\nreturn café;");
  const after = sourceRows("const café = 1;\nreturn café;");
  assert.equal(before[0].stops[1], 4);
  assert(before[0].cells.includes("👩‍💻"));
  const chunks = codeWrap(before[0], 8);
  assert(chunks.length > 1);
  assert(chunks.every(([a, b]) => before[0].stops[b] - before[0].stops[a] <= 8));
  const [changed, unchanged] = diffRows(before, after);
  assert.equal(changed.before.cue, "−");
  assert.equal(changed.after.cue, "+");
  assert.equal(unchanged.fixed.row.text, "return café;");
  assert.equal(unchanged.afterNumber, 2);
  const [call] = sourceRows("const boards = await Promise.all(");
  const lines = codeWrap(call, 29, 2).map(([a, b]) => call.cells.slice(a, b).join("").trim());
  assert.equal(lines.at(-1), "Promise.all(");
});

test("editorial layout and token edits invalidate cached frames", async () => {
  const hash = createHash("sha256");
  for (const file of ["code/editorial-syntax.mjs", "code/editorial.mjs", "editorial-layout.jsx", "editorial.mjs", "scene.jsx"]) {
    hash.update(file + "\0").update(await readFile(new URL(file, import.meta.url))).update("\0");
  }
  const stamp = "Editorial source digest: " + hash.digest("hex");
  const entry = await readFile(new URL("index.jsx", import.meta.url), "utf8");
  assert(entry.includes("// " + stamp), `Update motion/index.jsx to: // ${stamp}`);
});

test("v2 code preserves syntax across wraps, tabs, and whole graphemes", () => {
  const [row] = sourceRows("\tconst result = load(42, 'café 👩‍💻'); // memo", "ts");
  const { leading, runs } = codeLine(row, 0, row.length);
  assert.equal(leading, 4);
  assert.equal(runs.map(run => run.text).join(""), "const result = load(42, 'café 👩‍💻'); // memo");
  for (const [text, role] of [
    ["const", "keyword"], ["load", "callable"], ["42", "constant"],
    ["👩‍💻", "string"], ["memo", "comment"], ["=", "plain"],
  ]) assert(runs.some(run => run.role === role && run.text.includes(text)), `${text}: ${role}`);
  const wrapped = codeWrap(row, 14, 2).map(([from, to]) => codeLine(row, from, to).runs).flat();
  assert(wrapped.some(run => run.role === "string" && run.text.includes("👩‍💻")));
  const emoji = row.cells.indexOf("👩‍💻");
  assert.deepEqual(codeLine(row, emoji, emoji + 1, true).runs, [{ role: "plain", text: "…" }]);
  const source = "def board():\n    return 42 # cached";
  assert.equal(sourceRows(source, "python")[0].roles[0], "keyword");
  assert.equal(sourceRows(source, "ts")[0].roles[0], "name");
});

test("v2 grammar scopes distinguish functions and methods from names and types", () => {
  const roles = (source, language) => Object.fromEntries(sourceRows(source, language)
    .flatMap(row => codeLine(row, 0, row.length).runs)
    .map(({ text, role }) => [text, role]));
  const ts = roles(`const board: Board = Board.load("Central", 42, true); // memo
async function lookup(stop: string) { return cache.get(stop); }`, "ts");
  for (const [role, tokens] of Object.entries({
    keyword: ["const", "async", "function", "return"],
    callable: ["load", "lookup", "get"],
    name: ["board", "Board", "stop", "string", "cache"],
    string: ['"Central"'],
    constant: ["42", "true"],
    comment: ["memo"],
  })) for (const token of tokens) assert.equal(ts[token], role, token);
  const python = roles(`class Board:
    def lookup(self): return load(42)`, "python");
  assert.equal(python.Board, "name");
  assert.equal(python.lookup, "callable");
  assert.equal(python.load, "callable");
  for (const [language, source, type, method] of [
    ["rust", "fn lookup(board: Board) -> u32 { board.load(42) }", "u32", "load"],
    ["go", "func lookup(board Board) int { return board.Load(42) }", "int", "Load"],
    ["swift", "func lookup(board: Board) -> Int { return board.load(42) }", "Int", "load"],
  ]) {
    const tokens = roles(source, language);
    assert.equal(tokens.board, "name", language);
    assert.equal(tokens[type], "name", language);
    assert.equal(tokens.lookup, "callable", language);
    assert.equal(tokens[method], "callable", language);
  }
});

test("all v2 code ink clears WCAG AA on the panel and every row fill", () => {
  const luminance = hex => hex.slice(1).match(/../g).map((pair, i) => {
    const srgb = parseInt(pair, 16) / 255;
    const linear = srgb <= 0.04045 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4;
    return linear * [0.2126, 0.7152, 0.0722][i];
  }).reduce((sum, value) => sum + value, 0);
  assert.notEqual(codeFill.added, codeFill.removed);
  assert.equal(new Set(Object.values(codeInk)).size, Object.keys(codeInk).length);
  for (const [role, ink] of Object.entries(codeInk)) {
    for (const [state, fill] of Object.entries(codeFill)) {
      const a = luminance(ink), b = luminance(fill);
      const contrast = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
      assert(contrast >= 4.5, `${role} on ${state}: ${contrast.toFixed(2)}:1`);
    }
  }
});

test("v2 diff removes old syntax before adding new syntax, without dimmed holds", () => {
  for (const [time, after, showChanges] of [
    [1.9, false, true], [1.96, false, false], [2, true, false], [2.04, true, true], [2.367, true, true],
  ]) assert.deepEqual(codeDiffPhase(time, 4), { after, showChanges });
  const [same] = diffRows(sourceRows("// memo"), sourceRows("// memo\nlet n = 2;"));
  assert.equal(same.fixed.row.text, same.afterRow.text);
  assert.equal(same.fixed.number, same.afterNumber);
});

test("native portrait framing clears phone chrome and preserves type floors", () => {
  const f = editorialFrame(1080, 1920);
  assert.equal(f.h, 1920);
  const phone = 390 / f.w;
  assert(f.left * phone >= 20 && f.left * phone <= 24);
  assert(f.top * phone >= 120 && (f.h - f.bottom) * phone >= 120);
  assert(f.type.code.fontSize * phone >= 16 && f.type.body.fontSize * phone >= 16);
  assert(f.type.code.fontSize * f.type.code.lineHeight * phone >= 21);
  assert(f.type.axis.fontSize >= 44 && f.type.label.fontSize >= 46 && f.type.title.fontSize >= 64);
  assert(Object.values(f.type).every(role => role.fontVariantNumeric === "tabular-nums"));
});

test("rank and values never disagree, including immediately on either side of a commit", () => {
  const series = [{ label: "Harbor", values: [420, 520, 610] },
    { label: "Crosstown", values: [365, 565, 640] }];
  for (let frame = 0; frame < 180; frame++) {
    const { step, rows } = rankBeat(series, frame / 30, 6);
    assert(rows[0].value >= rows[1].value, `bad rank at frame ${frame}`);
    for (const row of rows) assert.equal(row.value, series[row.i].values[step]);
  }
  assert.equal(rankBeat(series, 1.9 - 1e-4, 6).rows[0].label, "Harbor");
  assert.equal(rankBeat(series, 1.9, 6).rows[0].label, "Crosstown");
  assert.deepEqual(rankBeat(series, 1.9, 6).rows.map(row => row.change), [1, -1]);
  assert.deepEqual(rankBeat(series, 0, 6).rows.map(row => row.change), [0, 0]);
  assert.equal(rankCaption(1, 3, ["16:00", "18:00", "20:00"], "boardings per hour"), "18:00 · boardings per hour");
  assert.equal(rankCaption(1, 3), "Step 2 of 3");
  assert(rankBeat(series, 2.28, 6).rows.every(row => row.highlight > 0));
  assert(rankBeat(series, 2.35, 6).rows.every(row => row.highlight === 0));
});

test("bars reveal before showing the final value, with a 90 ms stagger", () => {
  assert.equal(barEntrance(0.08, 1).reveal, 0);
  assert(barEntrance(0.08, 0).reveal > 0);
  assert.equal(barEntrance(0.42, 0).reveal, 1);
  assert.equal(barEntrance(0.42, 0).valueOpacity, 0);
  assert(barEntrance(0.49, 0).valueOpacity > 0);
  assert.equal(barEntrance(0.49, 1).valueOpacity, 0);
  assert.equal(barEntrance(0.61, 0).valueOpacity, 1);
});

test("formula titles use math glyphs without changing the operators", () => {
  assert.equal(formulaLabel("3 + 2 * sin(x)"), String.raw`f(x) = 3+2\,\sin\left(x\right)`);
  assert.equal(formulaLabel("sqrt((x+1)^2) + 2 * 3 - x^-2"), String.raw`f(x) = \sqrt{\left(x+1\right)^{2}}+2\times 3-x^{-2}`);
});

test("entrances resolve before the hold and exits remain visible before the end", () => {
  const t = editorialTiming;
  assert.equal(editorialCue(0, 4).opacity, 0);
  assert.equal(editorialExit(0, 4), 0, "first frame establishes the backdrop");
  assert(t.easeOut(0.25) > 0.65);
  assert.equal(editorialCue(t.enter, 4).opacity, 1);
  assert.equal(editorialCue(4 - t.exit, 4).opacity, 1);
  assert(editorialCue(3.9, 4).opacity < 1 && editorialCue(3.9, 4).opacity > 0);
  assert.equal(editorialCue(4, 4).opacity, 0);
  assert.equal(editorialExit(4, 4), 1, "exit removes the backdrop with the content");
  assert.equal(integerFigure(14561.9), "14,562");
  const mark = Circle();
  const scene = timeline(timeline => timeline.play(FadeIn(mark), t.enter, { ease: "editorialOut" }));
  assert.equal(scene.at(t.enter * 0.25).objects[0].fade, t.easeOut(0.25));
  assert.equal(scene.at(t.enter).objects[0].fade, 1);
});
