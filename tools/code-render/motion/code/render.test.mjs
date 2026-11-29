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
const source = name => readFile(new URL(`golden/${name}.tsx`, import.meta.url), "utf8");
const loadGoldens = async () => JSON.parse(await readFile(new URL("golden/frames.json", import.meta.url), "utf8"));

async function withRenderer(t, run, { offline = false } = {}) {
  const browser = browserSelection({ ...process.env, PLASTIC_CHROME: undefined }, []);
  assert(browser.present && browser.revision === "1255",
    "Install chromium-headless-shell with the lockfile's playwright-core");
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-codeblock-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const proof = process.env.PLASTIC_CODEBLOCK_PROOF_DIR;
  if (proof) assert((await stat(proof)).isDirectory(), "proof directory must already exist");
  const trace = path.join(dir, "offline.jsonl");
  const preload = fileURLToPath(new URL("golden/offline.mjs", import.meta.url));
  const child = spawn(process.execPath, [...(offline ? ["--import", preload] : []), renderer], {
    env: { ...process.env, TMPDIR: dir, PLASTIC_CHROME: browser.path,
      ...(offline && { PLASTIC_OFFLINE_TRACE: trace }) },
    stdio: ["pipe", "pipe", "inherit"],
  });
  const exited = once(child, "exit");
  t.signal.addEventListener("abort", () => child.kill("SIGINT"), { once: true });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  async function reply() {
    const line = await lines.next();
    assert(!line.done, "renderer exited without a reply");
    const result = JSON.parse(line.value);
    assert.equal(result.ok, true, result.error ?? JSON.stringify(result));
    return result;
  }
  async function request(value) {
    child.stdin.write(JSON.stringify(value) + "\n");
    return reply();
  }
  let size, next = 0;
  async function openSource(source, width = 480, height = 270) {
    size = [width, height];
    await request({ op: "open", source, width, height });
  }
  try {
    assert.equal((await reply()).ready, true);
    await run({
      async open(name, width = 480, height = 270) {
        await openSource(await source(name), width, height);
      },
      openSource,
      async frame(time, label) {
        const out = path.join(dir, `${next++}.png`);
        const start = performance.now();
        const result = await request({ op: "frame", out, time });
        const ms = performance.now() - start;
        if (result.retries) t.diagnostic(`${label ?? time}: ${result.retries} capture retries`);
        const bytes = await readFile(out);
        assert.equal(bytes.subarray(0, 8).toString("hex"), "89504e470d0a1a0a");
        assert.deepEqual([bytes.readUInt32BE(16), bytes.readUInt32BE(20)], size);
        if (proof && label) await copyFile(out, path.join(proof, `${label}.png`));
        return { hash: createHash("sha256").update(bytes).digest("hex"), ms, retries: result.retries };
      },
    });
  } finally {
    child.stdin.end();
    assert.deepEqual(await exited, [0, null]);
  }
  if (offline) {
    const events = (await readFile(trace, "utf8")).trim().split("\n").map(line => JSON.parse(line));
    assert.deepEqual(events.filter(event => event.request), [], "offline graphic attempted a network request");
    assert(events.length > 0);
    const fontStatus = fonts => fonts?.["Plastic Code Mono"] ?? fonts?.['"Plastic Code Mono"'];
    for (const { created, registered } of events) {
      assert.equal(fontStatus(created), "loaded", "the font must be ready when created");
      assert.equal(fontStatus(registered), "loaded", "the render must use the bundled font");
    }
    t.diagnostic(`${events.length} captures offline: zero external requests; bundled font loaded at registration`);
  }
}

const snapshots = {
  type: {
    "empty-with-cursors": 0,
    "type-before-line-reveal": 0.61,
    "type-after-line-reveal": 0.72,
    "typing-with-unicode-and-tab": 1.25,
    "typing-complete": 2,
  },
  annotate: {
    "long-line-with-gutter": 0,
    "focus-mid": 0.2,
    "focus-end": 0.5,
    "dim-end": 1,
    "scroll-mid": 1.5,
    "scroll-end": 2,
    "callout-mid": 2.25,
    "callout-end": 2.5,
    "callout-dismiss-mid": 3.25,
  },
  morph: {
    "morph-before": 0.25,
    "morph-quarter": 0.5,
    "morph-half": 0.75,
    "morph-three-quarters": 1,
    "morph-complete": 1.25,
    "second-morph-half": 2,
    "second-morph-complete": 2.5,
  },
};

test("saved v2 Code Diff graphics still render both sides with the original call signature", { timeout: 120_000 }, async t => {
  await withRenderer(t, async ({ openSource, frame }) => {
    const rendered = [];
    for (const call of ["edit", "edit.after, edit.showChanges ? 0.6 : 0"]) {
      await openSource(`
        import { Scene } from "plastic/motion";
        export default function Graphic({ time, width, height }) {
          const e = Scene.editorial;
          const f = e.frame(width, height);
          const params = { language: "ts", before: "const n = 42;\\nreturn n;",
            after: "const n = count();\\nreturn n;" };
          const edit = e.codeDiffPhase(time, 4);
          return <svg width={width} height={height} viewBox={["0", "0", f.w, f.h].join(" ")}>
            {e.code(f, e.codeDiff(f, params, ${call}), { y: f.top }).node}
          </svg>;
        }
      `, 390, 693);
      const hashes = [];
      for (const time of [1.9, 2, 2.367]) hashes.push((await frame(time)).hash);
      assert.equal(new Set(hashes).size, 3, "before, gap, and after must all draw differently");
      rendered.push(hashes);
    }
    assert.deepEqual(rendered[1], rendered[0], "saved calls should render the same syntax at full contrast");
  });
});

test("CodeBlock TSX accepts every public animation import", async () => {
  for (const name of Object.keys(snapshots)) assert.deepEqual(lint(await source(name)), []);
});

test("CodeBlock source changes invalidate the renderer's disk cache", async () => {
  const dir = new URL(".", import.meta.url);
  const files = (await readdir(dir)).filter(name => /\.(jsx|mjs)$/.test(name) && !name.endsWith(".test.mjs"));
  const digest = createHash("sha256");
  for (const file of files.sort()) {
    digest.update(file + "\0").update(await readFile(new URL(file, dir))).update("\0");
  }
  const stamp = "CodeBlock source digest: " + digest.digest("hex");
  const index = await readFile(new URL("../index.jsx", dir), "utf8");
  assert(index.includes("// " + stamp), `Update motion/index.jsx to: // ${stamp}`);
});

test("CodeBlock fixed frames cover every action without network access", { timeout: 240_000 }, async t => {
  const expected = await loadGoldens();
  const actual = {};
  await withRenderer(t, async ({ open, frame }) => {
    for (const [name, poses] of Object.entries(snapshots)) {
      await open(name);
      for (const [key, time] of Object.entries(poses)) actual[key] = (await frame(time, key)).hash;
    }
  }, { offline: true });
  assert.equal(actual["callout-mid"], actual["callout-dismiss-mid"], "half opacity matches in both directions");
  assert.equal(new Set(Object.values(actual)).size, Object.keys(actual).length - 1, "other poses differ");
  assert.deepEqual(actual, expected);
});

test("TypeOn, cursor, Focus, Dim, ScrollTo and Callout match after out-of-order seeks", { timeout: 180_000 }, async t => {
  const expected = await loadGoldens();
  await withRenderer(t, async ({ open, frame }) => {
    for (const [name, seeks] of Object.entries({
      type: ["typing-complete", "empty-with-cursors", "typing-with-unicode-and-tab",
        "type-before-line-reveal", "type-after-line-reveal", "empty-with-cursors"],
      annotate: ["callout-end", "focus-mid", "scroll-end", "dim-end", "callout-dismiss-mid",
        "long-line-with-gutter", "scroll-mid", "callout-mid"],
    })) {
      await open(name);
      for (const key of seeks) assert.equal((await frame(snapshots[name][key])).hash, expected[key], key);
    }
  });
});

test("morph crops and lays out Unicode identically just inside both endpoints", { timeout: 180_000 }, async t => {
  await withRenderer(t, async ({ openSource, frame }) => {
    await openSource(`
import { CodeBlock, codeBlock, MorphCode, ScrollTo, parallel, step, timeline } from "plastic/motion";
export default function Graphic({ time, width, height }) {
  const before = codeBlock("const café = '🧪 test';\\nlog(café);\\n// old line", { lineNumbers: true, visibleLines: 2 });
  const after = codeBlock("log(café);\\nconst café = '🧪 test';\\n// new line", { theme: "github-light" });
  const scene = timeline(t => {
    t.add(before);
    t.wait(0.5);
    t.play(parallel(step(MorphCode(before, after)), step(ScrollTo(before, 2), 2)));
  });
  return <svg width={width} height={height}><CodeBlock block={before} scene={scene} time={time} /></svg>;
}`);
    const before = await frame(0.5);
    const after = await frame(1.5);
    assert.notEqual(before.hash, after.hash);
    assert.equal((await frame(0.5 + 1e-8)).hash, before.hash, "entering the morph changed the start frame");
    assert.equal((await frame(1.5 - 1e-8)).hash, after.hash, "leaving the morph changed the end frame");
  });
});

test("MorphCode repeats exactly across fresh documents and out-of-order seeks", { timeout: 180_000 }, async t => {
  const expected = await loadGoldens();
  await withRenderer(t, async ({ open, frame }) => {
    await open("morph");
    const initial = await frame(snapshots.morph["morph-half"]);
    assert.equal(initial.hash, expected["morph-half"]);
    // Reopen to rebuild the diff in a fresh document, then seek both ways.
    await open("morph");
    const seeks = ["second-morph-half", "morph-half", "morph-complete", "morph-before",
      "morph-half", "morph-quarter", "second-morph-complete", "morph-three-quarters"];
    for (const [index, key] of seeks.entries()) {
      assert.equal((await frame(snapshots.morph[key], `seek-${index}-${key}`)).hash, expected[key], key);
    }
  });
});

test("1080p60 export captures 60 distinct frames of a 30-line code morph", { timeout: 240_000 }, async t => {
  const enforceBudget = process.env.PLASTIC_CHECK_MOTION_BUDGET === "1";
  await withRenderer(t, async ({ open, frame }) => {
    await open("budget", 1920, 1080);
    // Prime the font, grammar, and morph plan outside the measured interval.
    await frame(0.5);
    const frames = [];
    for (let i = 0; i < 60; i++) frames.push(await frame(i / 60));
    assert.equal(new Set(frames.map(({ hash }) => hash)).size, 60);
    const ordered = frames.map(({ ms }) => ms).sort((a, b) => a - b);
    const mean = ordered.reduce((total, ms) => total + ms, 0) / ordered.length;
    const retries = frames.reduce((total, frame) => total + frame.retries, 0);
    t.diagnostic(`60 frames at 1920x1080: ${mean.toFixed(2)} ms/frame mean, ${ordered[56].toFixed(2)} ms p95, ` +
      `${ordered[0].toFixed(2)}-${ordered.at(-1).toFixed(2)} ms range, ${retries} retries; ` +
      `budget 125 ms mean (${enforceBudget ? "enforced" : "not enforced"})`);
    if (enforceBudget) {
      assert.equal(retries, 0, "budget run must capture all frames on the first attempt");
      assert(mean <= 125, `mean ${mean.toFixed(2)} ms/frame exceeds the 125 ms budget`);
    }
  });
});
