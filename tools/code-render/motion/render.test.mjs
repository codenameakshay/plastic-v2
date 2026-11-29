import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { browserSelection } from "../capture.mjs";

const example = new URL("example.tsx", import.meta.url);
const outlines = new URL("golden/outlines.tsx", import.meta.url);
const goldens = new URL("golden/frames.json", import.meta.url);
const sha256 = bytes => createHash("sha256").update(bytes).digest("hex");

async function withRenderer(t, body) {
  // Use the lockfile's headless shell, not a system Chrome that can update overnight.
  const browser = browserSelection({ ...process.env, PLASTIC_CHROME: undefined }, []);
  assert(browser.present && browser.revision === "1255",
    "Install the pinned shell first: node node_modules/playwright-core/cli.js install chromium-headless-shell");
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-motion-render-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const renderer = fileURLToPath(new URL("../render.mjs", import.meta.url));
  const child = spawn(process.execPath, [renderer], {
    env: { ...process.env, TMPDIR: dir, PLASTIC_CHROME: browser.path },
    stdio: ["pipe", "pipe", "inherit"],
  });
  const exited = once(child, "exit");
  t.signal.addEventListener("abort", () => child.kill("SIGINT"), { once: true });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  async function reply() {
    const line = await lines.next();
    assert(!line.done, "renderer exited without a reply");
    const response = JSON.parse(line.value);
    assert.equal(response.ok, true, response.error ?? JSON.stringify(response));
    return response;
  }
  async function ask(request) {
    child.stdin.write(JSON.stringify(request) + "\n");
    return reply();
  }
  try {
    assert.equal((await reply()).ready, true);
    await body({
      async open(file, width, height) {
        const source = await readFile(file, "utf8");
        await ask({ op: "open", source, width, height });
      },
      async frame(name, time) {
        const out = path.join(dir, name + ".png");
        const response = await ask({ op: "frame", time, out });
        if (response.retries) t.diagnostic(`${name}: ${response.retries} capture retries`);
        return out;
      },
    });
  } finally {
    child.stdin.end();
    assert.deepEqual(await exited, [0, null]);
  }
}

function checkPng(bytes, width, height) {
  assert.equal(bytes.subarray(0, 8).toString("hex"), "89504e470d0a1a0a");
  assert.equal(bytes.readUInt32BE(16), width);
  assert.equal(bytes.readUInt32BE(20), height);
}

test("motion golden frames match PNGs from the pinned export renderer", { timeout: 180_000 }, async t => {
  const cases = [
    [example, {
      intro: 0,
      "draw-grow-fade-move-rotate-transform": 0.35,
      "indicate-peak": 0.5,
      "fill-after-stroke": 0.875,
      "all-primitives": 1,
      "fade-out-shift": 1.75,
      "fade-out-complete": 2.25,
      "camera-pan-zoom": 2.75,
      "camera-end": 3.25,
    }],
    [outlines, {
      "outlines-start": 0,
      "outlines-partial": 0.4,
      "outlines-fill": 0.875,
      "outlines-end": 1,
    }],
  ];
  const expected = JSON.parse(await readFile(goldens, "utf8"));
  const actual = {};
  await withRenderer(t, async ({ open, frame }) => {
    for (const [file, snapshots] of cases) {
      await open(file, 320, 180);
      for (const [name, time] of Object.entries(snapshots)) {
        const png = await readFile(await frame(name, time));
        checkPng(png, 320, 180);
        actual[name] = sha256(png);
      }
    }
  });
  assert.equal(new Set(Object.values(actual)).size, Object.keys(actual).length, "each snapshot must have a distinct pose");
  assert.deepEqual(actual, expected);
});

test("1080p60 motion export captures 60 distinct frames", { timeout: 240_000 }, async t => {
  const width = 1920;
  const height = 1080;
  const fps = 60;
  const enforceBudget = process.env.PLASTIC_CHECK_MOTION_BUDGET === "1";
  const budget = 125; // Offline capture: at most 7.5 seconds per second of source.
  await withRenderer(t, async ({ open, frame }) => {
    await open(example, width, height);
    await frame("warm", 0.5);
    const frames = [];
    const times = [];
    for (let i = 0; i < fps; i++) {
      const start = performance.now();
      frames.push(await frame(String(i), i / fps));
      times.push(performance.now() - start);
    }

    const hashes = new Set();
    for (const file of frames) {
      const png = await readFile(file);
      checkPng(png, width, height);
      hashes.add(sha256(png));
    }
    assert.equal(hashes.size, fps, "all frames must contain a new pose");

    const average = times.reduce((a, b) => a + b, 0) / fps;
    const ordered = times.toSorted((a, b) => a - b);
    const p95 = ordered[Math.ceil(fps * 0.95) - 1];
    t.diagnostic(`${fps} frames at ${width}x${height}: ${average.toFixed(2)} ms/frame mean, ${p95.toFixed(2)} ms p95; budget ${budget} ms mean (${enforceBudget ? "enforced" : "not enforced"})`);
    if (enforceBudget) assert(average <= budget, `mean ${average.toFixed(2)} ms/frame exceeds ${budget} ms/frame`);
  });
});
