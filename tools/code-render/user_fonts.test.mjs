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
import { userFontFaces, userFonts } from "./user-fonts.mjs";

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

const answer = (serve, url) => {
  let result = "aborted";
  serve({ request: () => ({ url: () => url }), abort: () => {}, fulfill: (r) => { result = r; } });
  return result;
};

test("only the addresses in the font rules are answered, with the bytes the rules were written for", async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-user-fonts-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const load = () => {
    const { css, serve } = userFonts(`"Poppins"`, dir);
    return { url: /url\((.*?)\)/.exec(css)[1], serve };
  };
  await writeFile(path.join(dir, "plastic-Poppins-600.ttf"), "first");
  const first = load();
  await writeFile(path.join(dir, "plastic-Poppins-600.ttf"), "OTTO second");
  const second = load();
  assert.notEqual(second.url, first.url, "a replaced font must change the rules, which are part of the export cache key");
  assert.equal(answer(first.serve, first.url).body.toString(), "first");
  assert.equal(answer(second.serve, second.url).body.toString(), "OTTO second");
  assert.equal(answer(second.serve, second.url).contentType, "font/otf");
  assert.equal(answer(second.serve, first.url), "aborted");
  assert.equal(answer(second.serve, "https://example.com/font.ttf"), "aborted");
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

// Long-lived workers must not retain font buffers from evicted or closed clips.
for (const script of ["render.mjs", "preview.mjs"]) {
  test(`${script} releases font bytes when clips are evicted or closed`, { timeout: 120_000 }, async (t) => {
    const dir = await mkdtemp(path.join(tmpdir(), "plastic-font-memory-"));
    t.after(() => rm(dir, { recursive: true, force: true }));
    const home = path.join(dir, "home");
    const fontDir = path.join(home, "Library", "Fonts");
    mkdirSync(fontDir, { recursive: true });
    const probe = "data:text/javascript," + encodeURIComponent(
      `const report = (tag) => {
         globalThis.gc(); globalThis.gc();
         process.stderr.write(tag + ":" + process.memoryUsage().arrayBuffers + "\\n");
       };
       process.on("SIGUSR2", () => report("OPEN"));
       const exit = process.exit;
       process.exit = (code) => { report("CLOSED"); return exit.call(process, code); };`,
    );
    const child = spawn(process.execPath, ["--expose-gc", "--import", probe, path.join(here, script)], {
      env: { ...process.env, HOME: home, PLASTIC_CHROME: resolveBrowser().path },
      stdio: ["pipe", "pipe", "pipe"],
    });
    t.after(() => child.kill());
    let stderr = "";
    child.stderr.on("data", (chunk) => { stderr += chunk.toString(); });
    const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
    const next = async () => {
      const res = JSON.parse((await lines.next()).value);
      assert.equal(res.ok, true, res.error);
    };
    const ask = (req) => (child.stdin.write(JSON.stringify(req) + "\n"), next());
    await next();
    const payload = Buffer.alloc(8 * 1024 * 1024);
    for (let i = 0; i < 6; i++) {
      payload[0] = i + 1;
      await writeFile(path.join(fontDir, `plastic-MemFont${i}-400.ttf`), payload);
      const source = `export default ({ width }) => <div style={{ width: 64, height: 64, fontFamily: "MemFont${i}, sans-serif" }}>x</div>;`;
      await ask({ op: "open", source, width: 64, height: 64, assets: {}, previewKey: `k-${i}` });
    }
    child.kill("SIGUSR2");
    for (let i = 0; i < 50 && !/OPEN:\d+/.test(stderr); i++) await new Promise((r) => setTimeout(r, 20));
    await ask({ op: "close" });
    child.stdin.end();
    await new Promise((resolve) => child.once("exit", resolve));
    const openMatch = /OPEN:(\d+)/.exec(stderr);
    const closedMatch = /CLOSED:(\d+)/.exec(stderr);
    assert.ok(openMatch && closedMatch, `missing memory probe output:\n${stderr}`);
    const whileOpen = Number(openMatch[1]);
    const afterClose = Number(closedMatch[1]);
    // render.mjs closes replaced pages asynchronously and preview.mjs keeps two pages, so at most
    // two clips' buffers may still be live before close, never all six.
    assert.ok(whileOpen < 3 * payload.length, `retained ${(whileOpen / 1048576).toFixed(1)} MiB of font buffers while open`);
    assert.ok(afterClose < payload.length, `retained ${(afterClose / 1048576).toFixed(1)} MiB of font buffers after close`);
  });
}
