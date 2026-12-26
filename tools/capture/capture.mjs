// Screenshot of a web page for `plastic capture`, in a headless Chromium browser.
// node capture.mjs <url> <out.png|out.jpg> [--full-page] [--selector css] [--width 1440] [--height 900] [--scale 2]
//                  [--theme light|dark|force-dark] [--wait seconds] [--fail-on-http-error] [--public-only]
// With --fail-on-http-error, an HTTP >= 400 final page exits 4 and writes nothing.
// With --public-only, the page and all that it loads can come only from public internet addresses.
// Prints {"path","width","height","title","status"} as JSON.
import { createRequire } from "node:module";
import { existsSync, realpathSync } from "node:fs";
import { writeFile } from "node:fs/promises";
import { lookup } from "node:dns/promises";
import { createServer, request } from "node:http";
import { BlockList, connect, isIP } from "node:net";
import { pathToFileURL } from "node:url";

const renderer = new URL("../code-render/", import.meta.url);
const require = createRequire(new URL("package.json", renderer));
const { chromium } = require("playwright-core");

const args = process.argv.slice(2);
const [url, out] = args;
if (!url || !out) {
  console.error("usage: capture.mjs <url> <out> [--full-page] [--selector css] [--width n] [--height n] [--scale n] [--theme t] [--wait s] [--fail-on-http-error]");
  process.exit(2);
}
const opt = (name, fallback) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 ? args[i + 1] : fallback;
};
const width = Number(opt("width", 1440));
const height = Number(opt("height", 900));
const scale = Math.min(4, Math.max(1, Number(opt("scale", 2))));
const theme = opt("theme", "light");
const rawWait = Number(opt("wait", 0));
const wait = Number.isFinite(rawWait) && rawWait > 0 ? rawWait : 0;
const selector = opt("selector", null);
const fullPage = args.includes("--full-page");
// Projects must not get an error page as media; a plain capture keeps it for inspection.
const failOnHttpError = args.includes("--fail-on-http-error");
// Some pages (bare image URLs, bot walls) never answer page.evaluate; never hang the caller.
const overrideLimit = Number(process.env.PLASTIC_CAPTURE_TIMEOUT_SECS);
const limit = Number.isFinite(overrideLimit) && overrideLimit > 0 ? overrideLimit : 120 + wait;
const overrideGotoTimeout = Number(process.env.PLASTIC_CAPTURE_GOTO_TIMEOUT_MS);
const gotoTimeout = Number.isFinite(overrideGotoTimeout) && overrideGotoTimeout > 0 ? overrideGotoTimeout : 45_000;
let browser;
let timedOut = false;
setTimeout(async () => {
  timedOut = true;
  console.error(`capture timed out after ${limit}s; the page never finished rendering`);
  try {
    await within(2000, browser?.close());
  } catch {}
  process.exit(3);
}, limit * 1000).unref();
function within(ms, promise, fallback) {
  if (!promise) return Promise.resolve(fallback);
  let timer;
  let timedOut = false;
  return Promise.race([
    promise.catch((err) => { if (!timedOut) throw err; return fallback; }),
    new Promise((resolve) => {
      timer = setTimeout(() => { timedOut = true; resolve(fallback); }, ms);
      timer.unref();
    }),
  ]).finally(() => clearTimeout(timer));
}

const localResolver = new URL("browser.mjs", renderer);
// A relocated capture script can share the renderer's linked node_modules.
const resolver = existsSync(localResolver) ? localResolver
  : new URL("../browser.mjs", pathToFileURL(`${realpathSync(new URL("node_modules", renderer))}/`));
const { resolveBrowser } = await import(resolver);
/// A proxy that connects only to public addresses. The check is on the address it then uses, so a redirect, a
/// picture in the page or a name that changes its address cannot reach this computer or its network.
async function publicProxy() {
  const closed = new BlockList();
  for (const [net, bits] of [["0.0.0.0", 8], ["10.0.0.0", 8], ["100.64.0.0", 10], ["127.0.0.0", 8], ["169.254.0.0", 16],
    ["172.16.0.0", 12], ["192.0.0.0", 24], ["192.0.2.0", 24], ["192.88.99.0", 24], ["192.168.0.0", 16], ["198.18.0.0", 15],
    ["198.51.100.0", 24], ["203.0.113.0", 24], ["224.0.0.0", 3]]) closed.addSubnet(net, bits);
  const open6 = new BlockList();
  open6.addSubnet("2000::", 3, "ipv6");
  for (const [net, bits] of [["2001:db8::", 32], ["2001::", 32], ["2002::", 16]]) closed.addSubnet(net, bits, "ipv6");
  const isPublic = (address) => isIP(address) === 4 ? !closed.check(address)
    : open6.check(address, "ipv6") && !closed.check(address, "ipv6");
  const find = async (host) => {
    const found = await lookup(host.replace(/^\[|\]$/g, ""), { all: true });
    const usable = found.find(({ address }) => isPublic(address));
    if (!usable || found.some(({ address }) => !isPublic(address))) throw new Error(`${host} is not a public address`);
    return usable.address;
  };
  const server = createServer(async (from, to) => {
    try {
      const target = new URL(from.url);
      const host = await find(target.hostname);
      const onward = request({ host, port: target.port || 80, method: from.method, path: target.pathname + target.search, headers: from.headers },
        (answer) => { to.writeHead(answer.statusCode, answer.rawHeaders); answer.pipe(to); });
      onward.on("error", () => to.destroy());
      from.pipe(onward);
    } catch { to.writeHead(403).end(); }
  });
  server.on("connect", async (from, socket, head) => {
    socket.on("error", () => {});
    try {
      const [, host, port] = from.url.match(/^(.*):(\d+)$/);
      const onward = connect(Number(port), await find(host), () => {
        socket.write("HTTP/1.1 200 OK\r\n\r\n");
        onward.write(head);
        onward.pipe(socket).pipe(onward);
      });
      onward.on("error", () => socket.destroy());
      socket.on("close", () => onward.destroy());
    } catch { socket.end("HTTP/1.1 403 Forbidden\r\n\r\n"); }
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  server.unref();
  // Without this rule the browser goes to its own computer directly.
  return { server: `http://127.0.0.1:${server.address().port}`, bypass: "<-loopback>" };
}

const publicOnly = args.includes("--public-only");
browser = await chromium.launch({
  executablePath: resolveBrowser().path,
  headless: true,
  args: ["--mute-audio", "--hide-scrollbars", ...(publicOnly ? ["--force-webrtc-ip-handling-policy=disable_non_proxied_udp", "--disable-quic"] : [])],
  ...(publicOnly ? { proxy: await publicProxy() } : {}),
});

async function settle(page, delay, budget = 3000) {
  await within(delay + budget + 2000, page.evaluate(async ({ delay, budget }) => {
    const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
    if (delay) await sleep(delay);
    const end = performance.now() + budget;
    while (performance.now() < end && document.getAnimations().some((a) =>
      a.playState === "running" && Number.isFinite(a.effect?.getComputedTiming().endTime))) {
      await sleep(50);
    }
  }, { delay, budget }));
}

const MAX_IMAGE_EDGE = 16384;

async function stitched(page, session, type) {
  const pageHeight = () => page.evaluate(() => document.scrollingElement.scrollHeight);
  const scroll = (y, tile) => page.evaluate(async ({ y, tile, height, cap }) => {
    if (tile) document.documentElement.setAttribute("data-plastic-capture-tile", tile);
    const painted = () => new Promise((resolve) => {
      // Installed Chrome can stop sending paint callbacks on tiny viewports.
      let frame;
      const done = () => {
        clearTimeout(deadline);
        cancelAnimationFrame(frame);
        resolve();
      };
      const deadline = setTimeout(done, 200);
      frame = requestAnimationFrame(() => { frame = requestAnimationFrame(done); });
    });
    const visit = async (top) => {
      window.scrollTo({ top, behavior: "instant" });
      await painted();
      return window.scrollY;
    };
    if (y !== null) return visit(y);

    const root = document.scrollingElement;
    // Tile offsets must be reachable even on pages with mandatory scroll snap.
    root.style.setProperty("scroll-snap-type", "none", "important");
    const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
    // Give intersection observers and lazy content a chance to extend the document.
    for (let top = height; top < cap; top += height) {
      await visit(Math.min(top, cap - height));
      await wait(120);
      const end = performance.now() + 3000;
      while (performance.now() < end && document.getAnimations().some((a) =>
        a.playState === "running" && Number.isFinite(a.effect?.getComputedTiming().endTime))) {
        await wait(50);
      }
      if (window.scrollY + height >= Math.min(root.scrollHeight, cap)) break;
    }
  }, { y, tile, height, cap: MAX_IMAGE_EDGE });
  await scroll(null);
  await scroll(0);
  const docHeight = await pageHeight();
  if (docHeight <= height) {
    return { bytes: await page.screenshot({ type }), imageScale: scale };
  }
  const visibleHeight = Math.min(docHeight, MAX_IMAGE_EDGE);
  // Keep both axes in the browser's safe image range; do not change the CSS viewport.
  const imageScale = Math.min(scale, MAX_IMAGE_EDGE / visibleHeight);
  await session.send("Emulation.setDeviceMetricsOverride", {
    width, height, deviceScaleFactor: imageScale, mobile: false,
  });
  const warning = docHeight > visibleHeight ? `page truncated at ${visibleHeight} CSS pixels` : undefined;
  if (warning) console.error(warning);

  // Page-wide chrome is different from sticky content inside a scroll-driven section.
  // Keep chrome in the opening or closing tile, and leave section-local sticky items alone.
  await page.evaluate(() => {
    for (const el of document.querySelectorAll("body *")) {
      const { position } = getComputedStyle(el);
      if (position !== "fixed" && position !== "sticky") continue;
      const rect = el.getBoundingClientRect();
      if (rect.height >= innerHeight * 0.8) continue;
      const footer = rect.top + rect.height / 2 >= innerHeight / 2;
      if (position === "sticky") {
        if (el.parentElement.getBoundingClientRect().height < document.scrollingElement.scrollHeight / 2) continue;
        const style = getComputedStyle(el);
        const pinned = footer ? Math.abs(rect.bottom - innerHeight + parseFloat(style.bottom)) <= 1
          : Math.abs(rect.top - parseFloat(style.top)) <= 1;
        if (!pinned) continue;
      }
      el.setAttribute("data-plastic-capture-edge", footer ? "end" : "start");
    }
    const rules = document.createElement("style");
    rules.textContent = `
      html:not([data-plastic-capture-tile="start"]) [data-plastic-capture-edge="start"],
      html:not([data-plastic-capture-tile="end"]) [data-plastic-capture-edge="end"] {
        opacity: 0 !important;
      }`;
    document.documentElement.append(rules);
  });

  const mixer = await browser.newPage({ viewport: { width: 1, height: 1 } });
  try {
    // A detached canvas keeps the empty compositor page from allocating a tall layout.
    await mixer.evaluate(({ w, h }) => {
      window.sheet = document.createElement("canvas");
      window.sheet.width = w;
      window.sheet.height = h;
    }, { w: Math.round(width * imageScale), h: Math.round(visibleHeight * imageScale) });

    const last = visibleHeight - height;
    const steps = Math.ceil(last / height);
    let written = 0;
    for (let i = 0; i <= steps; i++) {
      const y = await scroll(Math.round(i * last / steps), i === 0 ? "start" : i === steps ? "end" : "middle");
      // The first traversal gave lazy content time to load. Wait only for
      // active finite animations when visiting a tile again.
      await settle(page, 0);
      const { data } = await session.send("Page.captureScreenshot", { format: "png", optimizeForSpeed: true });
      const end = i === steps ? visibleHeight : (y + height + Math.round((i + 1) * last / steps)) / 2;
      const next = Math.round(end * imageScale);
      await mixer.evaluate(async ({ data, y, height, imageScale, written, next }) => {
        const picture = new Image();
        picture.src = `data:image/png;base64,${data}`;
        await picture.decode();
        const lines = next - written;
        const sourceY = Math.max(0, (written / imageScale - y) * picture.height / height);
        const sourceLines = Math.min(lines * picture.height / (height * imageScale), picture.height - sourceY);
        window.sheet.getContext("2d").drawImage(
          picture, 0, sourceY, picture.width, sourceLines, 0, written, window.sheet.width, lines,
        );
      }, { data, y, height, imageScale, written, next });
      written = next;
    }
    const data = await mixer.evaluate((type) => window.sheet.toDataURL(`image/${type}`, 0.92), type);
    if (data === "data:,") throw new Error("browser could not encode the stitched screenshot");
    return { bytes: Buffer.from(data.split(",")[1], "base64"), imageScale, warning };
  } finally {
    await mixer.close();
  }
}

class PageStatusError extends Error {}

function checkStatus(res) {
  if (failOnHttpError && res && res.status() >= 400) {
    throw new PageStatusError(`${res.url() || url} returned HTTP ${res.status()} ${res.statusText()}`.trim() + "; nothing was captured");
  }
}

try {
  const page = await browser.newPage({
    viewport: { width, height },
    deviceScaleFactor: scale,
    colorScheme: theme === "light" ? "light" : "dark",
    reducedMotion: args.includes("--full-motion") ? "no-preference" : "reduce",
  });
  const session = await page.context().newCDPSession(page);
  if (theme === "force-dark") {
    await session.send("Emulation.setAutoDarkModeOverride", { enabled: true });
  }
  const redirectStatuses = new Set([301, 302, 303, 307, 308]);
  let lastMainResponse = null;
  page.on("response", (res) => {
    if (res.frame() !== page.mainFrame() || !res.request().isNavigationRequest()) return;
    if (redirectStatuses.has(res.status()) && Boolean(res.headers()["location"])) return;
    lastMainResponse = res;
  });
  let gotoTimedOut = false;
  const response = await page.goto(url, { waitUntil: "networkidle", timeout: gotoTimeout }).catch((e) => {
    // Pages that never go network-idle still render; keep what loaded.
    if (String(e).includes("Timeout")) {
      gotoTimedOut = true;
      return null;
    }
    throw e;
  });
  // In project mode an error page is not the page that was asked for; never add it as media.
  const navResponse = lastMainResponse ?? response;
  checkStatus(navResponse);
  if (gotoTimedOut && !navResponse) {
    throw new Error(`${url} timed out before sending a response`);
  }
  for (let attempt = 0; attempt < 3; attempt++) {
    try {
      await settle(page, 500 + wait * 1000);
      break;
    } catch (err) {
      if (!String(err).includes("Execution context was destroyed")) throw err;
      checkStatus(lastMainResponse ?? response);
      await page.waitForLoadState("domcontentloaded", { timeout: gotoTimeout }).catch(() => {});
      checkStatus(lastMainResponse ?? response);
      if (attempt === 2) throw err;
    }
  }
  const finalResponse = lastMainResponse ?? response;
  checkStatus(finalResponse);
  const type = out.toLowerCase().endsWith(".jpg") || out.toLowerCase().endsWith(".jpeg") ? "jpeg" : "png";
  let bytes;
  let imageScale = scale;
  let warning;
  if (selector) {
    const el = await page.$(selector);
    if (!el) throw new Error(`no element matches ${selector}`);
    await el.scrollIntoViewIfNeeded();
    await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() =>
      requestAnimationFrame(resolve))));
    await settle(page, 120);
    bytes = await el.screenshot({ type });
  } else if (fullPage) {
    ({ bytes, imageScale, warning } = await stitched(page, session, type));
  } else {
    bytes = await page.screenshot({ type });
  }
  // Decode on a blank page: the captured site's CSP may block data: images.
  const probe = await browser.newPage();
  let size;
  try {
    size = await probe.evaluate(async ({base64, type}) => {
      const image = new Image();
      image.src = `data:image/${type};base64,${base64}`;
      await image.decode();
      return [image.naturalWidth, image.naturalHeight];
    }, {base64: bytes.toString("base64"), type});
  } finally {
    await probe.close();
  }
  await writeFile(out, bytes);
  const title = await within(3000, page.title(), "");
  console.log(JSON.stringify({ path: out, width: size[0], height: size[1], scale: imageScale, warning, title, status: finalResponse ? finalResponse.status() : null }));
} catch (err) {
  if (err instanceof PageStatusError) {
    console.error(err.message);
    process.exitCode = 4;
  } else if (publicOnly && !timedOut) {
    console.error(`Could not open ${url} on the public internet.`);
    process.exitCode = 4;
  } else if (!timedOut) throw err;
} finally {
  await browser.close().catch(() => {});
  if (timedOut) process.exit(3);
}
