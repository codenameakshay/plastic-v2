import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { timeline } from "../timeline.mjs";
import mono from "./font.mjs";
import editorialMono from "./editorial-font.mjs";
import { codeBlock, Focus, MorphCode, ScrollTo } from "./model.mjs";

test("the bundled font and OFL notice match the pinned JetBrains upstream release", async () => {
  const local = path => readFile(new URL(path, import.meta.url));
  const sha = bytes => createHash("sha256").update(bytes).digest("hex");
  assert.equal(sha(Buffer.from(editorialMono.split(",")[1], "base64")),
    "a9cb1cd82332b23a47e3a1239d25d13c86d16c4220695e34b243effa999f45f2");
  assert.equal(sha(await local("EDITORIAL-FONT-LICENSE.txt")),
    "60d55f23c6ce05a81099a762cb67ca2c9b6ea251c7912720998b4c89ebfd4faa");
  assert.equal(sha(await local("../../../../assets/fonts/InterVariable.woff2")),
    "693b77d4f32ee9b8bfc995589b5fad5e99adf2832738661f5402f9978429a8e3");
  assert.equal(sha(await local("../../../../assets/fonts/Inter-LICENSE.txt")),
    "262481e844521b326f5ecd053e59b98c8b2da78c8ee1bdbb6e8174305e54935a");
});

test("legacy CodeBlock uses exactly the font and OFL notice locked by npm", async () => {
  const local = path => readFile(new URL(path, import.meta.url));
  const pkg = "../../node_modules/@fontsource/jetbrains-mono/";
  const lock = JSON.parse(await local("../../package-lock.json"));
  const font = lock.packages["node_modules/@fontsource/jetbrains-mono"];
  assert.equal(font.version, "5.3.0");
  assert.match(font.integrity, /^sha512-[\w+/]+={0,2}$/);
  assert.equal(font.license, "OFL-1.1");
  assert.deepEqual(await local("FONT-LICENSE.txt"), await local(pkg + "LICENSE"));
  assert.deepEqual(Buffer.from(mono.split(",")[1], "base64"),
    await local(pkg + "files/jetbrains-mono-latin-400-normal.woff2"));
});

test("all bundled languages highlight source in both themes", () => {
  const examples = {
    ts: "const count: number = 42;",
    tsx: "const view = <Title>Note</Title>;",
    js: "const answer = 42;",
    jsx: "const view = <Title>Note</Title>;",
    rust: 'fn main() { println!("hello"); }',
    python: 'def say(): return "hello"',
    go: 'func say() string { return "hello" }',
    swift: 'let message: String = "hello"',
    json: '{"count": 42}',
    bash: 'if [[ -n "$HOME" ]]; then echo "hello"; fi # comment',
    css: ".title { color: #abc; }",
    html: '<div class="title">Note</div>',
    markdown: "# Note\n\nA **bold** word.",
    sql: "SELECT 42 AS count;",
    yaml: 'name: "hello"',
    diff: "@@ -1 +1 @@\n-before\n+after",
  };
  for (const [lang, source] of Object.entries(examples)) {
    const dark = codeBlock(source, { lang, theme: "github-dark" }).content.doc;
    const light = codeBlock(source, { lang, theme: "github-light" }).content.doc;
    for (const doc of [dark, light]) {
      assert.equal(doc.lines.map(line => line.text).join("\n"), source, lang);
      assert(new Set(doc.pieces.map(piece => piece.color)).size > 1, `${lang}/${doc.theme} is highlighted`);
    }
    assert.notEqual(dark.bg, light.bg, lang);
  }
  assert.throws(() => codeBlock("x", { lang: "java" }), RangeError);
  assert.throws(() => codeBlock("x", { theme: "solarized" }), RangeError);
});

test("syntax colors are independent of the wall clock", t => {
  const code = "const first = 123;\nconst second = first.toString();";
  const fast = codeBlock(code).content.doc.pieces;
  let now = Date.now();
  const clock = t.mock.method(Date, "now", () => now += 1_000);
  try {
    const slow = codeBlock(code.replaceAll("\n", "\r\n")).content.doc.pieces;
    assert.deepEqual(slow, fast);
  } finally {
    clock.mock.restore();
  }
});

test("morph shares the longest ordered run of repeated tokens", () => {
  const before = codeBlock("a b a c b");
  const after = codeBlock("b a b a d", { theme: "github-light" });
  const scene = timeline(t => t.play(MorphCode(before, after), 2));
  const { tokens } = scene.at(1).objects[0].content.morph;
  const shared = tokens.filter(token => token.from && token.to);
  assert.deepEqual(shared.map(({ from, to }) => [from.text, to.text]), [
    ["b", "b"], ["a", "a"], ["b", "b"],
  ]);
  assert.deepEqual(shared.map(({ from, to }) => [from.column, to.column]), [[2, 0], [4, 2], [8, 4]]);
  assert.deepEqual(tokens.filter(token => !token.to).map(({ from }) => from.text), ["a", "c"]);
  assert.deepEqual(tokens.filter(token => !token.from).map(({ to }) => to.text), ["a", "d"]);
  assert.equal(scene.at(2).objects[0].content.doc.theme, "github-light");
});

test("morph moves reordered lines intact and fades renamed, added and removed tokens", () => {
  function plan() {
    const before = codeBlock("load(item);\nconst oldName = value;\nsave(item);\nobsolete");
    const after = "save(item);\nconst newName = value;\nload(item);\nreplacement";
    const scene = timeline(t => t.play(MorphCode(before, after), 1));
    scene.at(0.8);
    return scene.at(0.5).objects[0].content.morph.tokens;
  }
  const tokens = plan();
  assert.deepEqual(plan(), tokens);
  for (const [fromLine, toLine, name] of [[0, 2, "load"], [2, 0, "save"]]) {
    const moving = tokens.filter(({ from }) => from?.line === fromLine);
    assert.deepEqual(moving.map(({ from }) => from.text), [name, "(", "item", ")", ";"]);
    assert(moving.every(({ from, to }) => to?.line === toLine && to.text === from.text));
  }
  assert.deepEqual(tokens.filter(({ from, to }) => from?.line === 1 && to?.line === 1)
    .map(({ from }) => from.text), ["const", "=", "value", ";"]);
  assert.deepEqual(tokens.filter(({ to }) => !to).map(({ from }) => from.text), ["oldName", "obsolete"]);
  assert.deepEqual(tokens.filter(({ from }) => !from).map(({ to }) => to.text), ["newName", "replacement"]);
});

test("only source, language and theme affect the shared immutable highlighting", () => {
  const source = "def say(): return 42\nprint(say())";
  const a = codeBlock(source, { lang: "python", fontSize: 12, visibleLines: 1 });
  const b = codeBlock(source, { lang: "python", fontSize: 28, lineNumbers: true });
  const original = structuredClone(a.content.doc);
  assert.equal(a.content.doc, b.content.doc);
  for (const options of [{ lang: "ts" }, { theme: "github-light" }]) {
    const other = codeBlock(source, { lang: "python", ...options });
    assert.notDeepEqual(other.content.doc.pieces, a.content.doc.pieces);
  }
  assert.notEqual(codeBlock(source + "\n# done", { lang: "python" }).content.doc, a.content.doc);
  const scene = timeline(t => {
    t.add(a, b);
    t.play(Focus(a, 1));
    t.play(MorphCode(a, "def say(): return 43"));
  });
  for (const time of [2, 0, 1.5, 0.5]) {
    const [, unrelated] = scene.at(time).objects;
    assert.deepEqual(unrelated.content.doc, original);
    assert.equal(unrelated.emphasis(2), 1);
    assert.equal(unrelated.fontSize, 28);
    assert.equal(unrelated.lineNumbers, true);
  }
  assert.throws(() => { a.content.doc.lines[0].cells[0] = "!"; }, TypeError);
  assert.deepEqual(b.content.doc, original);
});

test("ScrollTo uses one-based lines and stops at the last full viewport", () => {
  const code = codeBlock("one\ntwo\nthree\nfour\nfive", { visibleLines: 2 });
  const scene = timeline(t => t.play(ScrollTo(code, 5), 1));
  assert.equal(scene.at(0).objects[0].scroll, 0);
  assert.equal(scene.at(0.5).objects[0].scroll, 1.5);
  assert.equal(scene.at(1).objects[0].scroll, 3);
  assert.throws(() => ScrollTo(code, 0), RangeError);
});
