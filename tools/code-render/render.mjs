import { createInterface } from "node:readline";
import { readFile, writeFile } from "node:fs/promises";
import { totalmem } from "node:os";
import { fileURLToPath } from "node:url";
import { LEGACY_SCOPE } from "../format-ids.mjs";

const RUNTIME_PACKAGES = new RegExp(`^(@react-three/fiber|(@plastic|${LEGACY_SCOPE})/(lottie|p5))$`);
import path from "node:path";
import { build, transform } from "esbuild";
import { chromium, errors } from "playwright-core";
import { captureSession, captureWithin, captureWithRetry, resolveBrowser, retryTimeouts } from "./capture.mjs";
import { warmImageMips } from "./image-mips.mjs";
import { userFonts } from "./user-fonts.mjs";
import { analyze } from "./lint.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fontPath = path.join(here, "..", "..", "assets", "fonts", "InterVariable.woff2");

const ENTRY = `import Graphic from "graphic";
import { createRoot } from "react-dom/client";
import { flushSync } from "react-dom";
import { errors, exactDrawInputs, prepareFrame, settle } from "./runtime/core.js";
let frameKey = 0;
let lastDrawInputs = null;
window.__render = async (props, inspect, canReuse) => {
  errors.length = 0;
  const input = Graphic(props);
  const tree = prepareFrame(input, ++frameKey);
  const drawInputs = inspect ? exactDrawInputs(input) : null;
  if (canReuse && drawInputs !== null && drawInputs === lastDrawInputs && errors.length === 0) return "reuse";
  flushSync(() => root.render(tree));
  await settle();
  if (errors.length) throw new Error(errors.join(" | "));
  lastDrawInputs = drawInputs;
  return drawInputs !== null ? "comparable" : null;
};
const root = createRoot(document.getElementById("stage"));
`;

const MIME = { ".png": "image/png", ".jpg": "image/jpeg", ".jpeg": "image/jpeg", ".webp": "image/webp" };

const BLANK = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

const reply = (obj) => new Promise((resolve) => process.stdout.write(JSON.stringify(obj) + "\n", resolve));
const fail = (err) => ({ ok: false, error: err instanceof Error ? err.message : String(err) });

function drawCheckTimeouts() {
  const seconds = process.env.PLASTIC_DRAW_CHECK_MAX_SECS ?? "90";
  if (!/^\d+(?:\.\d{1,3})?$/.test(seconds) || Number(seconds) < 1 || Number(seconds) > 120) {
    throw new Error("PLASTIC_DRAW_CHECK_MAX_SECS must be a number from 1 to 120 seconds (millisecond precision)");
  }
  const max = Math.round(Number(seconds) * 1000);
  return [Math.min(10_000, Math.floor(max / 3)), Math.min(30_000, Math.floor(max * 2 / 3)), max];
}

class DrawCheckFailure extends Error {
  constructor(error, retries) {
    const message = error instanceof errors.TimeoutError
      ? `${error.message} after ${retries + 1} attempts` : fail(error).error;
    super(message, { cause: error });
    this.retries = retries;
  }
}

let browser, checkTimeouts;
try {
  if (process.argv.includes("--draw-check")) checkTimeouts = drawCheckTimeouts();
  browser = await chromium.launch({
    executablePath: resolveBrowser().path,
    headless: true,
    // GPU raster can make transformed text depend on earlier frames.
    // Use CPU raster for exact captures, while keeping SwiftShader for WebGL.
    // cc never rasters tiles past its tile memory budget (a few hundred MB by default) and draws them
    // transparent, and which tiles miss changes between draws. Many composited layers (MotionBlur copies
    // of a big scene) pass it, so frames dropped content at random. The budget is a cap, not an allocation.
    // Capped at 2 GB (or an eighth of RAM) per worker so two export workers stay inside Plastic's memory
    // budget; 1 GB was enough for 259 layers of 4302x4148. ponytail: a frame that needs more can still drop tiles.
    args: ["--use-angle=swiftshader", "--use-gl=angle", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist",
      "--disable-gpu-rasterization", `--force-gpu-mem-available-mb=${Math.round(Math.min(2048, totalmem() / 8 / 2 ** 20))}`],
  });
} catch (err) {
  await reply(fail(err));
  process.exit(1);
}
await reply({ ok: true, ready: true, ...(checkTimeouts && {
  checkBudgetMs: checkTimeouts.reduce((sum, timeout) => sum + timeout, 0),
}) });

let clip = null;
let checkHistory = [];
let fontB64 = null;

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

async function prepareClip({ source, width, height, assets }) {
  const { findings, drawInputsComparable } = analyze(source, {
    proveDrawInputs: !Object.keys(assets ?? {}).length && process.env.PLASTIC_CODE_SKIP_DUPLICATES !== "0",
  });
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

  return { width, height, assets: assetMap, matteAssets, html, serveFonts: fonts.serve, drawInputsComparable };
}

async function loadPage(spec, signal) {
  const { width, height, html } = spec;
  signal?.throwIfAborted();
  const next = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 1 });
  const pageErrors = [];
  next.on("pageerror", (err) => pageErrors.push(err.message));
  try {
    signal?.throwIfAborted();
    signal?.addEventListener("abort", () => discardPage(next), { once: true });
    await next.route("**/*", spec.serveFonts);
    await next.setContent(html, signal ? { timeout: 0 } : undefined);
    await next.evaluate(async () => {
      await document.fonts.load("500 16px Inter");
      await Promise.all([...document.fonts].map((face) => face.load().catch(() => {})));
      await document.fonts.ready;
    });
    await warmImageMips(next, Object.fromEntries(Object.entries(spec.assets).filter(([, a]) => a.url !== BLANK)));
    if (pageErrors.length) throw new Error(pageErrors.join("\n"));
  } catch (err) {
    discardPage(next);
    throw err;
  }
  return { ...spec, page: next, pageErrors, screenshotSession: undefined, transparent: false, lastCapture: null };
}

function discardPage(page) {
  void page.close().catch(() => {});
}

function useClip(next) {
  if (clip && clip.page !== next.page) discardPage(clip.page);
  clip = next;
}

async function draw({ page, pageErrors }, props, inspect = false, canReuse = false) {
  pageErrors.length = 0;
  const result = await page.evaluate(({ props, inspect, canReuse }) => window.__render(props, inspect, canReuse),
    { props, inspect, canReuse });
  if (result !== "reuse") {
    await page.evaluate(async () => {
      await Promise.all([...document.images].map((img) => img.decode().catch(() => {})));
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    });
  }
  if (pageErrors.length) throw new Error(pageErrors.join("\n"));
  return result;
}

async function frameProps({ time, frame, fps, assets: videoFrames }) {
  if (!clip) throw new Error("no clip is open");
  const assets = { ...clip.assets };
  for (const [name, file] of Object.entries(videoFrames ?? {})) {
    if (assets[name]?.kind !== "video" && !clip.matteAssets?.has(name)) throw new Error(`frame override for ${name}, which is not a video or matted asset`);
    const bytes = await readFile(file);
    assets[name] = { ...assets[name], url: `data:image/png;base64,${bytes.toString("base64")}` };
  }
  return { time, frame, fps, width: clip.width, height: clip.height, assets };
}

async function frame(req) {
  const props = await frameProps(req);
  // Rust's export cache accepts PNGs with either compression level. Ordinary
  // PNG requests (including reference captures) keep the original encoder.
  const fast = typeof req.out === "string" && req.out.endsWith(".fast.png");
  const inspect = fast && clip.drawInputsComparable === true;
  const previous = clip.lastCapture;
  // Do not reuse after an interrupted draw or failed write.
  clip.lastCapture = null;
  let drawResult = await draw(clip, props, inspect, inspect && previous !== null);
  if (drawResult === "reuse") {
    await writeFile(req.out, previous);
    clip.lastCapture = previous;
    return { retries: 0, reused: true };
  }
  const { bytes, retries } = await captureWithRetry(
    [30_000, 60_000, 120_000],
    (timeout) => screenshot(clip, fast, timeout),
    async () => {
      useClip(await loadPage(clip));
      drawResult = await draw(clip, props, inspect);
    },
  );
  await writeFile(req.out, bytes);
  if (drawResult === "comparable") clip.lastCapture = bytes;
  return { retries, reused: false };
}

function screenshot(clip, fast, timeout) {
  if (!fast) {
    // Playwright restores the default background after this capture.
    clip.transparent = false;
    return clip.page.screenshot({ omitBackground: true, type: "png", timeout });
  }
  return captureWithin((async () => {
    const session = clip.screenshotSession ??= await captureSession(clip.page, clip.width, clip.height);
    if (!clip.transparent) {
      await session.send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
      clip.transparent = true;
    }
    const { data } = await session.send("Page.captureScreenshot", {
      format: "png", optimizeForSpeed: true, captureBeyondViewport: false,
      clip: { x: 0, y: 0, width: clip.width, height: clip.height, scale: 1 },
    });
    return Buffer.from(data, "base64");
  })(), timeout, "fast PNG capture timed out");
}

async function dispatch(req) {
    switch (req.op) {
      case "open":
        useClip(await loadPage(await prepareClip(req)));
        checkHistory = [];
        return { ok: true };
      case "frame":
        return { ok: true, ...await frame(req) };
      case "close":
        if (clip) await clip.page.close();
        clip = null;
        checkHistory = [];
        return { ok: true };
      default:
        return { ok: false, error: `unknown op: ${req.op}` };
    }
}

async function drawCheck(req) {
  const capture = async (next, props, signal) => {
    await draw(next, props);
    signal.throwIfAborted();
    return screenshot(next, false, 0);
  };
  const { value, retries } = await retryTimeouts(checkTimeouts ??= drawCheckTimeouts(), async (timeout, retries) => {
    const attempt = new AbortController();
    const signal = attempt.signal;
    try {
      return await captureWithin((async () => {
        if (req.op === "open") return { next: await loadPage(await prepareClip(req), signal) };
        const props = await frameProps(req);
        signal.throwIfAborted();
        const next = retries ? await loadPage(clip, signal) : clip;
        if (!retries) signal.addEventListener("abort", () => discardPage(next.page), { once: true });
        // Recreate the sampled order on the new page. A cold frame alone can hide stateful draws.
        if (retries) {
          for (const prior of checkHistory) await capture(next, prior, signal);
        }
        return { next, props, bytes: await capture(next, props, signal) };
      })(), timeout, `code draw check timed out (${timeout / 1000}s)`);
    } catch (error) {
      attempt.abort();
      throw error;
    }
  }, (error, retries) => new DrawCheckFailure(error, retries));
  useClip(value.next);
  if (value.bytes) {
    await writeFile(req.out, value.bytes);
    checkHistory.push(value.props);
  } else {
    checkHistory = [];
  }
  return { ok: true, retries };
}

async function handle(line) {
  try {
    const req = JSON.parse(line);
    return req.check && (req.op === "open" || req.op === "frame")
      ? await drawCheck(req) : await dispatch(req);
  } catch (err) {
    return { ...fail(err), ...(err instanceof DrawCheckFailure && { retries: err.retries }) };
  }
}

let queue = Promise.resolve();
const rl = createInterface({ input: process.stdin });
rl.on("line", (line) => {
  if (!line.trim()) return;
  queue = queue.then(async () => reply(await handle(line)));
});
rl.on("close", () => {
  queue.then(async () => {
    await browser.close().catch(() => {});
    process.exit(0);
  });
});
