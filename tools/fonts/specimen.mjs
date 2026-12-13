// Font specimen sheet for `plastic fonts search --sheet`, in headless Chromium.
// node specimen.mjs <spec.json>
// spec: { renderer: "<dir of tools/code-render>", out: "sheet.png", text: "sample", width: 1400,
//         rows: [{ n: 1, family: "Caveat", file: "/path/Caveat.ttf" | null, text: "optional per-row text" }] }
// One row per font, in order: small "n  Family" on the left, the sample large on the right, black on white.
// Prints {"out","width","height"} as JSON.
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const spec = JSON.parse(readFileSync(process.argv[2], "utf8"));
const require = createRequire(path.join(spec.renderer, "package.json"));
const { chromium } = require("playwright-core");
const { resolveBrowser } = await import(pathToFileURL(path.join(spec.renderer, "browser.mjs")).href);

let browser;
let timedOut = false;
setTimeout(async () => {
  timedOut = true;
  console.error("specimen timed out after 120s");
  try {
    await Promise.race([browser?.close(), new Promise((r) => setTimeout(r, 2000).unref())]);
  } catch {}
  process.exit(3);
}, 120_000).unref();

const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const width = spec.width ?? 1400;
const size = 54;

const faces = [];
const rows = spec.rows.map((row, i) => {
  let style = "";
  if (row.file) {
    // The font bytes ride in the page as a data: URL, so setContent needs no file access.
    const bytes = readFileSync(row.file);
    const opentype = bytes.subarray(0, 4).toString("latin1") === "OTTO";
    const mime = opentype ? "font/otf" : "font/ttf";
    const format = opentype ? "opentype" : "truetype";
    faces.push(`@font-face{font-family:"s${i}";src:url(data:${mime};base64,${bytes.toString("base64")}) format("${format}");}`);
    style = ` style="font-family:'s${i}'"`;
  }
  const note = row.file ? "" : " (not downloaded)";
  return `<div class="row"><div class="name">${row.n}&nbsp;&nbsp;${esc(row.family)}${note}</div>` +
    `<div class="sample"${style}>${esc(row.text ?? spec.text ?? row.family)}</div></div>`;
});

const html = `<!doctype html><meta charset="utf-8"><style>${faces.join("\n")}
html,body{margin:0;background:#fff;color:#000}
.row{display:flex;align-items:center;height:96px;border-bottom:1px solid #ddd;box-sizing:border-box}
.name{flex:none;width:230px;padding-left:16px;font:13px -apple-system,Helvetica,Arial,sans-serif;color:#555}
.sample{flex:1;min-width:0;white-space:nowrap;overflow:hidden;font-size:${size}px;line-height:1.3;padding:0 16px}
</style><body>${rows.join("")}</body>`;

browser = await chromium.launch({
  executablePath: resolveBrowser().path,
  headless: true,
  args: ["--mute-audio", "--hide-scrollbars"],
});
try {
  const page = await browser.newPage({ viewport: { width, height: 400 }, deviceScaleFactor: 1 });
  await page.setContent(html, { waitUntil: "load" });
  await page.evaluate(async ({ n, size }) => {
    const sample = document.querySelectorAll(".sample");
    await Promise.all([...Array(n).keys()].map((i) =>
      document.fonts.load(`${size}px "s${i}"`, sample[i].textContent).catch(() => {})));
    await document.fonts.ready;
  }, { n: spec.rows.length, size });
  await page.screenshot({ path: spec.out, fullPage: true, type: "png" });
  const height = await page.evaluate(() => document.documentElement.scrollHeight);
  console.log(JSON.stringify({ out: spec.out, width, height }));
} catch (err) {
  if (!timedOut) throw err;
} finally {
  await browser.close().catch(() => {});
  if (timedOut) process.exit(3);
}
