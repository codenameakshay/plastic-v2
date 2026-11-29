import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { browserSelection } from "../../capture.mjs";
import { lint } from "../../lint.mjs";
import { motionPalette } from "./style.mjs";

const fixture = name => new URL(`golden/${name}`, import.meta.url);
const exec = promisify(execFile);

test("direct labels replace chart gridlines and one bar takes the accent", { timeout: 90_000 }, async t => {
  await withRenderer(t, async ({ open, frame }) => {
    for (const [labelled, emphasis] of [[true, '"B"'], [false, "1"]]) {
      await open(`
        import { Axes, BarChart, Scene, timeline } from "plastic/motion";
        export default function Graphic({ time }) {
          const axes = Axes({ x: 10, y: 20, width: 180, height: 100, xRange: [0, 3],
            yRange: [0, 10], grid: true, xTicks: 0, yTicks: [5], tickLabels: false });
          const chart = BarChart({ axes, labels: ["A", "B", "C"], values: [4, 7, 8],
            emphasis: ${emphasis}, valueLabels: ${labelled} });
          const scene = timeline(t => { t.add(...axes.shapes, ...chart.shapes); });
          return <Scene scene={scene} time={time} width={200} height={150} />;
        }
      `, 200, 150);
      const { out } = await frame(`emphasis-${labelled}`, 0.8);
      const { stdout } = await exec("ffmpeg", ["-nostdin", "-v", "error", "-i", out,
        "-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "-"], { encoding: "buffer" });
      assert.equal(stdout.length, 200 * 150 * 4);
      const pixel = (x, y) => stdout.subarray((y * 200 + x) * 4, (y * 200 + x) * 4 + 4);
      assert.deepEqual([40, 100, 160].map(x => "#" + pixel(x, 100).subarray(0, 3).toString("hex")),
        [motionPalette.muted, motionPalette.accent, motionPalette.muted]);
      const gridAlpha = Math.max(pixel(70, 69)[3], pixel(70, 70)[3]);
      if (labelled) assert.equal(gridAlpha, 0, "grid remains in the gap between bars");
      else assert(gridAlpha > 0, "the unlabelled chart must still have a grid");
    }
  });
});

async function withRenderer(t, run) {
  const browser = browserSelection({ ...process.env, PLASTIC_CHROME: undefined }, []);
  assert(browser.present && browser.revision === "1255",
    "Install the pinned shell: node node_modules/playwright-core/cli.js install chromium-headless-shell");
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-motion-graphs-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const renderer = fileURLToPath(new URL("../../render.mjs", import.meta.url));
  const child = spawn(process.execPath, [renderer], {
    env: { ...process.env, TMPDIR: dir, PLASTIC_CHROME: browser.path },
    stdio: ["pipe", "pipe", "inherit"],
  });
  const exited = once(child, "exit");
  t.signal.addEventListener("abort", () => child.kill("SIGINT"), { once: true });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  async function response() {
    const line = await lines.next();
    assert(!line.done, "renderer exited without a reply");
    const result = JSON.parse(line.value);
    assert.equal(result.ok, true, result.error);
    return result;
  }
  async function ask(request) {
    child.stdin.write(JSON.stringify(request) + "\n");
    return response();
  }
  try {
    assert.equal((await response()).ready, true);
    await run({
      async open(source, width, height) {
        assert.deepEqual(lint(source), []);
        await ask({ op: "open", source, width, height });
      },
      async frame(name, time) {
        const out = path.join(dir, `${name}.png`);
        const { retries } = await ask({ op: "frame", time, out });
        return { out, retries };
      },
    });
  } finally {
    child.stdin.end();
    assert.deepEqual(await exited, [0, null]);
  }
}

async function hashPng({ out }, width, height) {
  const bytes = await readFile(out);
  assert.equal(bytes.subarray(0, 8).toString("hex"), "89504e470d0a1a0a");
  assert.equal(bytes.readUInt32BE(16), width);
  assert.equal(bytes.readUInt32BE(20), height);
  return createHash("sha256").update(bytes).digest("hex");
}

const cases = [
  ["plot", 320, 180, { "axes-start": 0, "axes-drawing": 0.35, "axes-end": 1,
    "plot-first-run": 1.33, "plot-second-run": 1.75, "plot-end": 2 }],
  ["charts", 480, 300, { "charts-start": 0, "charts-mid": 0.37, "charts-end": 1 }],
  ["annotations", 360, 240, { "secant-start": 0, "annotations-mid": 0.55, "tangent-end": 1 }],
];

test("graph export matches golden frames on a fresh render and shuffled seeks", { timeout: 180_000 }, async t => {
  const expected = JSON.parse(await readFile(fixture("frames.json"), "utf8"));
  const actual = {};
  await withRenderer(t, async ({ open, frame }) => {
    for (const [graphic, width, height, snapshots] of cases) {
      const ordered = Object.entries(snapshots);
      const source = await readFile(fixture(`${graphic}.tsx`), "utf8");
      await open(source, width, height);
      for (const [name, time] of ordered) actual[name] = await hashPng(await frame(name, time), width, height);

      await open(source, width, height);
      const shuffled = [ordered.at(-1), ordered[0], ...ordered.slice(1, -1).reverse(), ordered.at(-1)];
      for (const [i, [name, time]] of shuffled.entries()) {
        assert.equal(await hashPng(await frame(`${name}-seek-${i}`, time), width, height), actual[name], name);
      }
    }
  });
  assert.equal(new Set(Object.values(actual)).size, Object.keys(actual).length, "each golden shows a different pose");
  assert.deepEqual(actual, expected);
});

test("the three graph README examples run as written", { timeout: 90_000 }, async t => {
  const readme = await readFile(new URL("../README.md", import.meta.url), "utf8");
  const graphSection = readme.split("\n## Graphs\n")[1].split(/\n## /, 1)[0];
  const snippets = Array.from(graphSection.matchAll(/^```tsx\n([\s\S]+?)^```$/gm), match => match[1]);
  assert.equal(snippets.length, 3);
  const width = 640;
  const height = 360;
  await withRenderer(t, async ({ open, frame }) => {
    for (const [i, source] of snippets.entries()) {
      await open(source, width, height);
      const start = await hashPng(await frame(`readme-${i}-start`, 0), width, height);
      const end = await hashPng(await frame(`readme-${i}-end`, 2), width, height);
      assert.notEqual(start, end, `graph example ${i + 1} must show motion`);
    }
  });
});

test("1080p60 graph export times 60 distinct plot-plus-axes frames", { timeout: 240_000 }, async t => {
  const [width, height, fps] = [1920, 1080, 60];
  await withRenderer(t, async ({ open, frame }) => {
    await open(await readFile(fixture("plot.tsx"), "utf8"), width, height);
    await frame("warm", 1.5);
    const durations = [];
    const frames = [];
    for (let i = 0; i < fps; i++) {
      const start = performance.now();
      frames.push(await frame(String(i), 1 + i / fps));
      durations.push(performance.now() - start);
    }
    const hashes = await Promise.all(frames.map(file => hashPng(file, width, height)));
    assert.equal(new Set(hashes).size, fps);
    const elapsed = durations.reduce((a, b) => a + b, 0);
    const p95 = durations.toSorted((a, b) => a - b)[Math.ceil(fps * 0.95) - 1];
    const retries = frames.reduce((count, frame) => count + frame.retries, 0);
    t.diagnostic(`${fps} PNGs at ${width}x${height}: ${(elapsed / 1000).toFixed(2)} s total, ` +
      `${(elapsed / fps).toFixed(2)} ms/frame mean, ${p95.toFixed(2)} ms p95, ${retries} capture retries (no budget enforced)`);
  });
});
