// Preview capture is a separate entry point so its changes never invalidate
// the full-resolution export renderer or its disk cache.
import { createInterface } from "node:readline";
import { readFile, writeFile } from "node:fs/promises";
import { totalmem } from "node:os";
import { fileURLToPath } from "node:url";
import { LEGACY_SCOPE } from "../format-ids.mjs";

const RUNTIME_PACKAGES = new RegExp(`^(@react-three/fiber|(@plastic|${LEGACY_SCOPE})/(lottie|p5))$`);
import path from "node:path";
import { build, transform } from "esbuild";
import { chromium } from "playwright-core";
import { captureSession, captureWithRetry, captureWithin, resolveBrowser } from "./capture.mjs";
import { lint } from "./lint.mjs";
import { warmImageMips } from "./image-mips.mjs";
import { userFonts } from "./user-fonts.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fontPath = path.join(here, "..", "..", "assets", "fonts", "InterVariable.woff2");

const ENTRY = `import Graphic from "graphic";
import { createRoot } from "react-dom/client";
import { flushSync } from "react-dom";
import { errors, prepareFrame, settle } from "./runtime/core.js";
let frameKey = 0;
window.__render = async (props, widths) => {
  errors.length = 0;
  const tree = prepareFrame(Graphic(props), ++frameKey);
  flushSync(() => root.render(tree));
  // A reduced camera frame must keep the layout size of the full one in an <img> with no set size.
  // Setting srcset in the same task replaces the src load. Widths, not "0.5x": beside a density the
  // browser also offers src at 1x and picks that. prepareFrame makes new elements for every frame,
  // so there is nothing to undo, and a srcset that is already here belongs to the graphic.
  // ponytail: an unsized CSS background or SVG <image> still uses the reduced size, and so does an <img>
  // with its own srcset; add image-set() if a graphic needs it.
  for (const img of document.images) {
    const url = img.getAttribute("src"), size = widths[url];
    if (size && !img.srcset) { img.sizes = size.full + "px"; img.srcset = url + " " + size.reduced + "w"; }
  }
  await settle();
  if (errors.length) throw new Error(errors.join(" | "));
};
const root = createRoot(document.getElementById("stage"));
`;

const MIME = { ".png": "image/png", ".jpg": "image/jpeg", ".jpeg": "image/jpeg", ".webp": "image/webp" };

const BLANK = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

const reply = (obj) => new Promise((resolve) => process.stdout.write(JSON.stringify(obj) + "\n", resolve));
const fail = (err) => ({ ok: false, error: err instanceof Error ? err.message : String(err) });

let browser;
// The tile memory budget matches render.mjs, so many composited layers do not drop tiles.
const previewFlags = ["--disable-frame-rate-limit", "--disable-gpu-vsync",
  `--force-gpu-mem-available-mb=${Math.round(Math.min(2048, totalmem() / 8 / 2 ** 20))}`];
try {
  browser = await chromium.launch({
    executablePath: resolveBrowser().path,
    headless: true,
    // Leave the compositor on Chrome's default backend. Allow SwiftShader
    // for WebGL fallback instead of forcing every DOM/SVG capture through it.
    args: ["--enable-unsafe-swiftshader", ...previewFlags],
  });
} catch (err) {
  await reply(fail(err));
  process.exit(1);
}
await reply({ ok: true, ready: true });

let page = null;
let clip = null;
let fontB64 = null;
const previewPages = new Map();

async function bundleClip(source) {
  const result = await build({
    stdin: { contents: ENTRY, resolveDir: here, sourcefile: "entry.tsx", loader: "tsx" },
    bundle: true,
    write: false,
    format: "iife",
    jsx: "automatic",
    platform: "browser",
    alias: { "plastic/motion": path.join(here, "motion", "index.jsx") },
    minify: false,
    nodePaths: [path.join(here, "node_modules")],
    define: { "process.env.NODE_ENV": '"production"' },
    logLevel: "silent",
    plugins: [
      {
        name: "clip",
        setup(b) {
          b.onResolve({ filter: /^graphic$/ }, () => ({ path: "graphic", namespace: "clip" }));
          b.onResolve({ filter: RUNTIME_PACKAGES, namespace: "clip" }, (a) => ({
            path: path.join(here, "runtime", (a.path === "@react-three/fiber" ? "r3f" : a.path.split("/")[1]) + ".jsx"),
          }));
          b.onLoad({ filter: /.*/, namespace: "clip" }, async () => {
            const transformed = await transform(source, {
              loader: "tsx",
              jsx: "automatic",
              define: {
                Math: "__plasticMath",
                Date: "__plasticDate",
                globalThis: "__plasticGlobal",
                window: "undefined",
                document: "undefined",
                performance: "undefined",
                fetch: "undefined",
                setTimeout: "undefined",
                clearTimeout: "undefined",
                setInterval: "undefined",
                clearInterval: "undefined",
                requestAnimationFrame: "undefined",
                cancelAnimationFrame: "undefined",
              },
            });
            return {
              contents: `const __plasticMath = Object.create(null, Object.getOwnPropertyDescriptors(Math));
Object.defineProperty(__plasticMath, "random", {value: () => { throw new Error("Math.random is not available in code clips"); }});
const __plasticDate = function () { throw new Error("Date is not available in code clips"); };
const __plasticGlobal = Object.freeze(Object.assign(Object.create(null), {Math: __plasticMath, Date: __plasticDate}));
${transformed.code}`,
              loader: "js",
              resolveDir: here,
            };
          });
        },
      },
    ],
  });
  return result.outputFiles[0].text;
}

async function open({ source, width, height, assets, previewKey }) {
  if (typeof previewKey !== "string" || !previewKey) throw new Error("missing preview cache key");
  if (previewPages.has(previewKey)) {
    clip = previewPages.get(previewKey);
    page = clip.page;
    previewPages.delete(previewKey);
    previewPages.set(previewKey, clip);
    return;
  }
  const findings = lint(source);
  if (findings.length) throw new Error(findings.join("\n"));
  const js = await bundleClip(source);
  fontB64 ??= (await readFile(fontPath)).toString("base64");

  const assetMap = {};
  const matteAssets = new Set();
  for (const [name, a] of Object.entries(assets ?? {})) {
    if (a.kind === "video") {
      assetMap[name] = { url: BLANK, width: a.width, height: a.height, kind: "video", duration: a.duration };
      continue;
    }
    if (a.matte) {
      matteAssets.add(name);
      assetMap[name] = { url: BLANK, width: a.width, height: a.height, kind: "image" };
      continue;
    }
    const bytes = await readFile(a.path);
    const mime = MIME[path.extname(a.path).toLowerCase()] ?? "image/png";
    assetMap[name] = {
      url: `data:${mime};base64,${bytes.toString("base64")}`,
      width: a.width,
      height: a.height,
      kind: "image",
    };
  }

  const fonts = userFonts(source);
  const html = `<!doctype html><html><head><meta charset="utf-8"><style>
@font-face{font-family:Inter;src:url(data:font/woff2;base64,${fontB64}) format("woff2");font-weight:100 900}
${fonts.css}
html,body{margin:0;background:transparent;width:${width}px;height:${height}px;overflow:hidden}
body{font-family:Inter,sans-serif;color:white}
#stage{width:${width}px;height:${height}px;position:relative}
#stage>*{box-sizing:border-box}
</style></head><body><div id="stage"></div><script>${js.replace(/<\/script/gi, "<\\/script")}</script></body></html>`;

  await loadPage({ width, height, assets: assetMap, matteAssets, html, serveFonts: fonts.serve, previewKey });
}

async function loadPage({ width, height, assets, matteAssets, html, serveFonts, previewKey }) {
  const next = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 1 });
  const pageErrors = [];
  let cdp;
  next.on("pageerror", (err) => pageErrors.push(err.message));
  try {
    await next.route("**/*", serveFonts);
    await next.setContent(html);
    await next.evaluate(async () => {
      await document.fonts.load("500 16px Inter");
      await Promise.all([...document.fonts].map((face) => face.load().catch(() => {})));
      await document.fonts.ready;
    });
    await warmImageMips(next, Object.fromEntries(Object.entries(assets).filter(([, a]) => a.url !== BLANK)));
    if (pageErrors.length) throw new Error(pageErrors.join("\n"));
    cdp = await captureSession(next, width, height);
    await cdp.send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
  } catch (err) {
    await next.close().catch(() => {});
    throw err;
  }

  const previous = previewPages.get(previewKey);
  if (previous) void previous.page.close().catch(() => {});
  page = next;
  clip = { page, width, height, assets, matteAssets, pageErrors, cdp, html, serveFonts, previewKey };
  previewPages.set(previewKey, clip);
  if (previewPages.size > 2) {
    const oldest = previewPages.keys().next().value;
    await previewPages.get(oldest).page.close();
    previewPages.delete(oldest);
  }
}

async function draw(props, widths) {
  clip.pageErrors.length = 0;
  // Widths are sent by asset name, so a large data URL crosses to the page once.
  await page.evaluate(([props, widths]) => window.__render(props,
    Object.fromEntries(Object.entries(widths).map(([name, width]) => [props.assets[name].url, width]))), [props, widths]);
  await page.evaluate(async () => {
    await Promise.all([...document.images].map((img) => img.decode().catch(() => {})));
    await document.fonts.ready;
  });
  if (clip.pageErrors.length) throw new Error(clip.pageErrors.join("\n"));
}

async function frame({ time, frame, fps, out, scale = 0.5, assets: videoFrames }) {
  if (!page) throw new Error("no clip is open");
  const assets = { ...clip.assets };
  const widths = {};
  for (const [name, file] of Object.entries(videoFrames ?? {})) {
    if (assets[name]?.kind !== "video" && !clip.matteAssets?.has(name)) throw new Error(`frame override for ${name}, which is not a video or matted asset`);
    const bytes = await readFile(file);
    // Bytes 16 to 19 of a PNG hold its width.
    const width = bytes.readUInt32BE(16), full = assets[name].width;
    // Full quality never shrinks a frame: a narrower one is the file's own size, which exports use too.
    if (scale < 0.5 && width < full) widths[name] = { reduced: width, full };
    assets[name] = { ...assets[name], url: `data:image/png;base64,${bytes.toString("base64")}` };
  }
  const props = { time, frame, fps, width: clip.width, height: clip.height, assets };
  await draw(props, widths);
  const { bytes, retries } = await captureWithRetry(
    // Leave room for drawing inside the 30-second interactive watchdog.
    [3_000, 5_000, 10_000],
    async (timeout) => {
      const { data } = await captureWithin(clip.cdp.send("Page.captureScreenshot", {
        format: "png", optimizeForSpeed: true,
        clip: { x: 0, y: 0, width: clip.width, height: clip.height, scale: Math.min(clip.width, clip.height) < 2 ? 1 : scale },
      }), timeout);
      return Buffer.from(data, "base64");
    },
    async () => {
      await loadPage(clip);
      await draw(props, widths);
    },
  );
  await writeFile(out, bytes);
  return retries;
}

async function handle(line) {
  try {
    const req = JSON.parse(line);
    switch (req.op) {
      case "open":
        await open(req);
        return { ok: true };
      case "frame":
        return { ok: true, retries: await frame(req) };
      case "close":
        for (const cached of previewPages.values()) await cached.page.close();
        previewPages.clear();
        page = null;
        clip = null;
        return { ok: true };
      default:
        return { ok: false, error: `unknown op: ${req.op}` };
    }
  } catch (err) {
    return fail(err);
  }
}

let queue = Promise.resolve();
const rl = createInterface({ input: process.stdin });
rl.on("line", (line) => {
  if (!line.trim()) return;
  queue = queue.then(async () => {
    const timeout = setTimeout(async () => {
      await reply(fail(new Error("preview graphic timed out")));
      process.exit(1);
    }, 30_000);
    try {
      await reply(await handle(line));
    } finally {
      clearTimeout(timeout);
    }
  });
});
rl.on("close", () => {
  queue.then(async () => {
    await browser.close().catch(() => {});
    process.exit(0);
  });
});
