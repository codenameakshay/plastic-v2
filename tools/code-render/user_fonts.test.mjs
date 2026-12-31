import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync } from "node:fs";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { resolveBrowser } from "./capture.mjs";
import { serveUserFonts, userFontFaces } from "./user-fonts.mjs";

test("installed fonts named in the source become web fonts", async () => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-user-fonts-"));
  try {
    await writeFile(path.join(dir, "plastic-PlayfairDisplay-700italic.ttf"), "ttf");
    await writeFile(path.join(dir, "plastic-Poppins-600.ttf"), "ttf");
    await writeFile(path.join(dir, "Other.ttf"), "ttf");
    const css = userFontFaces(`<div style={{ fontFamily: "'Playfair Display', serif" }} />`, dir);
    assert.match(css, /font-family:"Playfair Display";src:url\(https:\/\/fonts\.invalid\/[0-9a-f]{64}\) format\("truetype"\)/);
    assert.match(css, /font-weight:700;font-style:italic/);
    assert.doesNotMatch(css, /Poppins/);
    assert.equal(userFontFaces(`const font = "Inter";`, dir), "");
    assert.equal(userFontFaces(`"Poppins"`, path.join(dir, "missing")), "");
    // Nested quotes inside a font stack must still match the inner family name.
    const nested = userFontFaces(`<div style={{ fontFamily: "Inter, 'Playfair Display', sans-serif" }} />`, dir);
    assert.match(nested, /font-family:"Playfair Display";/);
    // An apostrophe in prose on the same line must not desynchronize quote matching.
    const apostrophe = userFontFaces(`const line = "don't stop", font = "Poppins";`, dir);
    assert.match(apostrophe, /font-family:"Poppins";/);
    // Punctuated text or a slug elsewhere in the file must not overwrite the CSS fontFamily name.
    const punctuated = userFontFaces(`<div style={{ fontFamily: "Poppins, Inter, sans-serif" }}>{"Poppins!"}</div>`, dir);
    assert.match(punctuated, /font-family:"Poppins";/);
    assert.doesNotMatch(punctuated, /font-family:"Poppins!"/);
    const slugged = userFontFaces(`const slug = "playfair-display"; <div style={{ fontFamily: "Playfair Display, Inter" }} />`, dir);
    assert.match(slugged, /font-family:"Playfair Display";/);
    assert.doesNotMatch(slugged, /font-family:"playfair-display"/);
    // URLs and punctuated strings must not cause false positives.
    assert.equal(userFontFaces(`const u = "https://example.com/poppins";`, dir), "");
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

const answer = (url) => {
  let result = "aborted";
  serveUserFonts({ request: () => ({ url: () => url }), abort: () => {}, fulfill: (r) => { result = r; } });
  return result;
};

test("only the addresses in the font rules are answered, with the bytes the rules were written for", async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-user-fonts-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const address = () => /url\((.*?)\)/.exec(userFontFaces(`"Poppins"`, dir))[1];
  await writeFile(path.join(dir, "plastic-Poppins-600.ttf"), "first");
  const first = address();
  await writeFile(path.join(dir, "plastic-Poppins-600.ttf"), "OTTO second");
  const second = address();
  assert.notEqual(second, first, "a replaced font must change the rules, which are part of the export cache key");
  assert.equal(answer(first).body.toString(), "first");
  assert.equal(answer(second).body.toString(), "OTTO second");
  assert.equal(answer(second).contentType, "font/otf");
  assert.equal(answer("https://example.com/font.ttf"), "aborted");
});

const here = path.dirname(fileURLToPath(import.meta.url));
const fonts = ["Georgia", "Courier New"].map((name) => `/System/Library/Fonts/Supplemental/${name}.ttf`);

// Slow font answers must delay the first frame, never draw or measure with a fallback font. A
// screenshot waits for page text by itself, but not for a canvas, which is drawn only once. The
// second weight is needed for the first time in the middle of the graphic.
for (const script of ["render.mjs", "preview.mjs"]) {
  test(`${script} waits for slow fonts`, { timeout: 120_000, skip: !fonts.every(existsSync) && "no TrueType fonts to install" }, async (t) => {
    const dir = await mkdtemp(path.join(tmpdir(), "plastic-slow-fonts-"));
    t.after(() => rm(dir, { recursive: true, force: true }));
    const source = `import { Sketch } from "@plastic/p5";
export default ({ time }) => <div style={{ fontFamily: "Inter, sans-serif", width: 480, height: 270 }}>
  <Sketch draw={(p) => { p.fill(255); p.textSize(40); p.textStyle(time < 1 ? p.NORMAL : p.BOLD); p.text("Hamburgefonstiv", 10, 90); }} />
</div>;`;
    const draw = async (run, installed, slow) => {
      const home = path.join(dir, run);
      mkdirSync(path.join(home, "Library", "Fonts"), { recursive: true });
      if (installed) fonts.forEach((file, i) =>
        copyFileSync(file, path.join(home, "Library", "Fonts", `plastic-Inter-${[400, 700][i]}.ttf`)));
      const child = spawn(process.execPath, [...(slow ? ["--import", path.join(here, "slow_fonts_hook.test.mjs")] : []), path.join(here, script)],
        { env: { ...process.env, HOME: home, PLASTIC_CHROME: resolveBrowser().path }, stdio: ["pipe", "pipe", "inherit"] });
      t.after(() => child.kill());
      const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
      const next = async () => {
        const res = JSON.parse((await lines.next()).value);
        assert.equal(res.ok, true, res.error);
      };
      const ask = (req) => (child.stdin.write(JSON.stringify(req) + "\n"), next());
      await next();
      await ask({ op: "open", source, width: 480, height: 270, assets: {}, previewKey: "a" });
      const frames = [];
      // The second pass shows what the same frames look like when every font has surely arrived.
      for (const time of [0, 1, 0, 1]) {
        if (frames.length === 2) await new Promise((resolve) => setTimeout(resolve, 1500));
        const out = path.join(dir, `${run}-${time}.png`);
        await ask({ op: "frame", time, frame: time * 30, fps: 30, scale: 1, out });
        frames.push(createHash("sha256").update(readFileSync(out)).digest("hex"));
      }
      child.stdin.end();
      return frames;
    };
    const [fallback, prompt, slow] = await Promise.all([draw("none", false), draw("prompt", true), draw("slow", true, true)]);
    assert.notEqual(prompt[0], fallback[0], "the installed font did not change the drawn text");
    assert.notEqual(prompt[1], fallback[1]);
    assert.deepEqual(prompt.slice(0, 2), prompt.slice(2));
    assert.deepEqual(slow, prompt);
  });
}
