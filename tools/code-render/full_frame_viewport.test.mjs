import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

// A red frame with a green bar at the bottom-left. Chrome 158 captured CDP frames 87 px short,
// so the bottom rows came out black and the bar was missing.
const source = `export default function Graphic({ width, height }) {
  return <div style={{ position: "relative", width, height, background: "#ff0000" }}>
    <div style={{ position: "absolute", left: 0, bottom: 0, width: 200, height: 40, background: "#00ff00" }} />
  </div>;
}`;

async function frames(entry, requests, dir) {
  const child = spawn(process.execPath, [fileURLToPath(new URL(entry, import.meta.url))], {
    stdio: ["pipe", "pipe", "inherit"],
    env: { ...process.env, TMPDIR: dir },
  });
  const exited = once(child, "exit");
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const ask = async (request) => {
    if (request) child.stdin.write(JSON.stringify(request) + "\n");
    const line = await lines.next();
    assert(!line.done, `${entry} exited before replying`);
    const reply = JSON.parse(line.value);
    assert.equal(reply.ok, true, reply.error);
    return reply;
  };
  try {
    await ask();
    for (const request of requests) await ask(request);
  } finally {
    child.stdin.end();
    assert.deepEqual(await exited, [0, null]);
  }
}

function rgba(file) {
  const probe = execFileSync("ffprobe", ["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height",
    "-of", "csv=p=0", file], { encoding: "utf8", timeout: 30_000 }).trim().split(",").map(Number);
  const pixels = execFileSync("ffmpeg", ["-nostdin", "-v", "error", "-threads", "1", "-i", file,
    "-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "-"], { timeout: 30_000, maxBuffer: 64 * 1024 * 1024 });
  const [width, height] = probe;
  return { width, height, at: (x, y) => [...pixels.subarray((y * width + x) * 4, (y * width + x) * 4 + 3)] };
}

function assertFullFrame(file, width, height, label) {
  const image = rgba(file);
  assert.deepEqual([image.width, image.height], [width, height], label);
  const bottom = image.height - 1;
  for (const x of [Math.floor(width / 2), width - 1]) {
    assert.deepEqual(image.at(x, bottom), [255, 0, 0], `${label}: bottom row at x=${x} must be red`);
  }
  // The bar is 200x40 CSS px at the bottom-left; scale it for half-size preview frames.
  const scale = width / (label.includes("1920x1080") ? 1920 : 1080);
  assert.deepEqual(image.at(Math.floor(10 * scale), bottom), [0, 255, 0], `${label}: the green bar must reach the bottom row`);
  assert.deepEqual(image.at(Math.floor(10 * scale), Math.floor(bottom - 45 * scale)), [255, 0, 0], `${label}: red above the bar`);
}

for (const [width, height] of [[1920, 1080], [1080, 1920]]) {
  test(`code graphics fill the whole ${width}x${height} frame`, { timeout: 120_000 }, async () => {
    const dir = await mkdtemp(path.join(tmpdir(), "plastic-full-frame-"));
    try {
      const out = (name) => path.join(dir, name);
      await frames("render.mjs", [
        { op: "open", source, width, height },
        { op: "frame", time: 0, out: out("check.fast.png") },
        { op: "frame", time: 0.5, out: out("export.png") },
      ], dir);
      assertFullFrame(out("check.fast.png"), width, height, `fast ${width}x${height}`);
      assertFullFrame(out("export.png"), width, height, `export ${width}x${height}`);

      await frames("preview.mjs", [
        { op: "open", source, width, height, previewKey: `full-frame-${width}x${height}` },
        { op: "frame", time: 0, out: out("preview.png") },
      ], dir);
      assertFullFrame(out("preview.png"), width / 2, height / 2, `preview ${width}x${height}`);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });
}

test("the capture session keeps the page's screen metrics", { timeout: 60_000 }, async () => {
  const { chromium } = await import("playwright-core");
  const { captureSession, resolveBrowser } = await import("./capture.mjs");
  const browser = await chromium.launch({ executablePath: resolveBrowser().path, headless: true });
  try {
    for (const [width, height] of [[1920, 1080], [1080, 1920]]) {
      const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 1 });
      const metrics = () => page.evaluate(() => [innerWidth, innerHeight, devicePixelRatio,
        screen.width, screen.height, screen.orientation.type, screen.orientation.angle]);
      const before = await metrics();
      await captureSession(page, width, height);
      assert.deepEqual(await metrics(), before, `${width}x${height}`);
      await page.close();
    }
  } finally {
    await browser.close();
  }
});
