import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { copyFile, mkdtemp, readFile, readdir, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { browserSelection } from "../../capture.mjs";
import { lint } from "../../lint.mjs";

const renderer = fileURLToPath(new URL("../../render.mjs", import.meta.url));
const preload = fileURLToPath(new URL("golden/offline.mjs", import.meta.url));
const source = name => readFile(new URL(`golden/${name}.tsx`, import.meta.url), "utf8");
const snapshots = {
  derivation: {
    "tex-static": 0,
    "write-first": 0.12,
    "write-staggered": 0.5,
    "write-fill": 0.93,
    "write-done": 1,
    "match-mid": 1.75,
    "match-done": 2.25,
    "match-chained-mid": 3,
    "match-chained-done": 3.5,
  },
  morph: {
    "shape-start": 0,
    "shape-mid": 0.5,
    "shape-done": 1,
    "compound-mid": 1.5,
    "compound-done": 2,
    "compound-shrink": 2.5,
    "compound-end": 3,
  },
};

async function withRenderer(t, run, { offline = false, checkTrace } = {}) {
  const browser = browserSelection({ ...process.env, PLASTIC_CHROME: undefined }, []);
  assert(browser.present && browser.revision === "1255",
    "Install chromium-headless-shell with the lockfile's playwright-core");
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-motion-tex-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const proof = process.env.PLASTIC_TEX_PROOF_DIR;
  if (proof) assert((await stat(proof)).isDirectory(), "proof directory must already exist");
  const trace = path.join(dir, "offline.jsonl");
  const child = spawn(process.execPath, [...(offline ? ["--import", preload] : []), renderer], {
    env: { ...process.env, TMPDIR: dir, PLASTIC_CHROME: browser.path, PLASTIC_TEX_OFFLINE_TRACE: trace },
    stdio: ["pipe", "pipe", "inherit"],
  });
  const exited = once(child, "exit");
  t.signal.addEventListener("abort", () => child.kill("SIGINT"), { once: true });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  async function reply() {
    const line = await lines.next();
    assert(!line.done, "renderer exited without a reply");
    return JSON.parse(line.value);
  }
  async function ask(request, error) {
    child.stdin.write(JSON.stringify(request) + "\n");
    const result = await reply();
    if (error) {
      assert.equal(result.ok, false, "the renderer accepted invalid TeX");
      assert.match(result.error, error);
    } else {
      assert.equal(result.ok, true, result.error);
    }
    return result;
  }
  let dimensions, next = 0;
  async function openSource(source, width = 480, height = 270) {
    dimensions = [width, height];
    await ask({ op: "open", source, width, height });
  }
  try {
    assert.equal((await reply()).ready, true);
    await run({
      openSource,
      async open(name, ...size) {
        await openSource(await source(name), ...size);
      },
      async frame(time, label) {
        const out = path.join(dir, `${next++}.png`);
        const start = performance.now();
        const { retries } = await ask({ op: "frame", out, time });
        const ms = performance.now() - start;
        const png = await readFile(out);
        assert.equal(png.subarray(0, 8).toString("hex"), "89504e470d0a1a0a");
        assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], dimensions);
        if (proof && label) await copyFile(out, path.join(proof, `${label}.png`));
        return { hash: createHash("sha256").update(png).digest("hex"), ms, retries };
      },
      async rejectFrame(error) {
        const out = path.join(dir, "invalid.png");
        await ask({ op: "frame", out, time: 0 }, error);
        await assert.rejects(stat(out), { code: "ENOENT" });
      },
    });
  } finally {
    child.stdin.end();
    assert.deepEqual(await exited, [0, null]);
  }
  if (offline) {
    const events = (await readFile(trace, "utf8")).trim().split("\n").map(line => JSON.parse(line));
    assert.deepEqual(events.filter(event => event.request), [], "motion requested a network resource");
    assert.equal(events.length, next, "the offline probe must see every capture");
    for (const frame of events) {
      assert(frame.offline && frame.outlines > 0, "the offline frame must render as paths");
      assert.equal(frame.fallbacks, 0, "the frame must not use text, glyph references, or images");
    }
    checkTrace?.(events);
    t.diagnostic(`${next} offline PNGs, zero external requests, direct SVG paths`);
  }
}

test("the renderer cache key tracks equation and path morph code", async () => {
  const digest = createHash("sha256");
  for (const folder of ["morph", "tex"]) {
    const dir = new URL(`../${folder}/`, import.meta.url);
    const files = (await readdir(dir)).filter(name => /\.(jsx|mjs)$/.test(name) && !name.endsWith(".test.mjs"));
    for (const file of files.sort()) {
      digest.update(`${folder}/${file}\0`).update(await readFile(new URL(file, dir))).update("\0");
    }
  }
  const stamp = `// Tex and Morph source digest: ${digest.digest("hex")}`;
  assert((await readFile(new URL("../index.jsx", import.meta.url), "utf8")).includes(stamp), `Update motion/index.jsx to: ${stamp}`);
});

test("lint accepts the Tex, Write, TransformMatchingTex and Morph imports", async () => {
  for (const name of Object.keys(snapshots)) assert.deepEqual(lint(await source(name)), []);
});

test("Tex, Write, matching equations and SVG morphs have deterministic offline golden frames", { timeout: 240_000 }, async t => {
  const actual = {};
  await withRenderer(t, async ({ open, frame }) => {
    for (const [name, poses] of Object.entries(snapshots)) {
      const inOrder = Object.entries(poses);
      await open(name);
      for (const [key, time] of inOrder) actual[key] = (await frame(time, key)).hash;
      await open(name);
      for (const [key, time] of [inOrder.at(-1), inOrder[2], inOrder[0], inOrder[2], ...inOrder.toReversed()]) {
        assert.equal((await frame(time)).hash, actual[key], `${name} seek to ${key}`);
      }
    }
  }, {
    offline: true,
    checkTrace(events) {
      assert.equal(events[0].drawn, 0, "static Tex has no dashed glyphs");
      assert(events[1].drawn > 0 && events[2].outlines > events[1].outlines, "Write draws and staggers glyphs");
      assert.equal(events[4].drawn, 0, "finished equation has no dashed glyphs");
    },
  });
  assert.equal(new Set(Object.values(actual)).size, Object.keys(actual).length, "goldens cover different poses");
  const expected = JSON.parse(await readFile(new URL("golden/frames.json", import.meta.url), "utf8"));
  assert.deepEqual(actual, expected);
});

test("equation and shape morph endpoints are pixel-identical to plain offline renders", { timeout: 120_000 }, async t => {
  const clip = `import { Circle, Morph, Path, Rect, Scene, Tex, Transform, TransformMatchingTex,
    parallel, timeline } from "plastic/motion";
  export default function Graphic({ time, width, height }) {
    const fromMath = { x: 120, y: 100, size: 36, fill: "#fff", stroke: "none" };
    const toMath = { x: 160, y: 110, size: 48, fill: "#f99", stroke: "#fff", strokeWidth: 1 };
    const a = Tex("2x+2x=8", { ...fromMath, isolate: ["2x"] });
    const b = Tex("{{2x}}={{8}}-{{2x}}", toMath);
    const disk = Circle({ x: 325, y: 75, r: 25, fill: "#f99" });
    const box = Rect({ x: 375, y: 65, width: 60, height: 40, rx: 10, fill: "#99f" });
    const style = { x: 270, y: 130, fill: "#99f", stroke: "#fff" };
    const ring = Path({ ...style, d: "M0,0H80V80H0Z M20,20V60H60V20Z" });
    const bevel = Path({ ...style, d: "M-5,0V85H85V5L80,0Z M20,20H55L60,25V60H20Z" });
    const scene = timeline(t => {
      if (time === 2) t.add(Tex("2x+2x=8", fromMath), disk, ring);
      else if (time === 3) t.add(Tex("2x=8-2x", toMath), box, bevel);
      else t.play(parallel(TransformMatchingTex(a, b), Transform(disk, box), Morph(ring, bevel)));
    });
    return <Scene scene={scene} time={time} width={width} height={height} />;
  }`;
  await withRenderer(t, async ({ openSource, frame }) => {
    await openSource(clip);
    const start = (await frame(2)).hash, end = (await frame(3)).hash;
    assert.notEqual(start, end);
    await openSource(clip);
    assert.equal((await frame(1)).hash, end);
    const middle = (await frame(0.5)).hash;
    assert.notEqual(middle, start);
    assert.notEqual(middle, end);
    assert.equal((await frame(0)).hash, start);
    assert.equal((await frame(0.5)).hash, middle);
  }, { offline: true });
});

test("invalid LaTeX reports the MathJax error without writing a frame", { timeout: 120_000 }, async t => {
  await withRenderer(t, async ({ openSource, rejectFrame }) => {
    await openSource(String.raw`import { Tex } from "plastic/motion";
      export default function Graphic({ width, height }) {
        Tex("\\frac{1}");
        return <svg width={width} height={height}/>;
      }`);
    await rejectFrame(/invalid TeX: Missing argument for \\frac/);
  });
});

test("1080p60 export captures 60 distinct frames of an equation derivation", { timeout: 240_000 }, async t => {
  await withRenderer(t, async ({ open, frame }) => {
    await open("derivation", 1920, 1080);
    await frame(1.75);
    const frames = [];
    for (let i = 0; i < 60; i++) frames.push(await frame(1.25 + i / 60));
    assert.equal(new Set(frames.map(({ hash }) => hash)).size, 60);
    const ordered = frames.map(({ ms }) => ms).sort((a, b) => a - b);
    const mean = ordered.reduce((sum, ms) => sum + ms, 0) / ordered.length;
    const retries = frames.reduce((sum, sample) => sum + sample.retries, 0);
    t.diagnostic(`60 frames at 1920x1080: ${mean.toFixed(2)} ms/frame mean, ${ordered[56].toFixed(2)} ms p95, ` +
      `${ordered[0].toFixed(2)}-${ordered.at(-1).toFixed(2)} ms range, ${retries} retries (report only)`);
  });
});
