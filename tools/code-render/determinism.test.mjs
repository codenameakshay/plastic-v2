import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { cp, mkdir, mkdtemp, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import test from "node:test";
import { fileURLToPath } from "node:url";

const source = `
export default function Graphic({ time, width, height }) {
  return <div style={{ width, height, position: 'relative' }}>
    <div style={{ position: 'absolute', left: 90, top: '50%', width: 530, padding: 25,
      transform: 'translateY(-50%)', background: '#162026ed', borderRadius: 20,
      boxShadow: '0 12px 30px #0008', fontFamily: 'Inter, sans-serif', color: 'white' }}>
      <input aria-label="Status" readOnly defaultValue={time < 2 ? 'Ahead' : 'Arrived'}
        style={{ fontFamily: 'Inter, sans-serif', fontSize: 34 }} />
    </div>
  </div>;
}`;

const mixed = `import { Canvas } from "@react-three/fiber";\n` + source
  .replace("<input aria-label", '<Canvas style={{ position: "absolute", width: 32, height: 32 }}><color attach="background" args={["red"]} /></Canvas><input aria-label');
const motion = await readFile(new URL("./motion/example.tsx", import.meta.url), "utf8");

async function withRenderer(t, mode, forcedTimeouts, check, { sidecar, maxSecs, args = [], startupError } = {}) {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-code-order-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const root = sidecar ?? process.env.PLASTIC_TEST_SIDECAR ?? fileURLToPath(new URL(".", import.meta.url));
  const child = spawn(process.execPath, [path.join(root, `${mode}.mjs`), ...args], {
    stdio: ["pipe", "pipe", "inherit"],
    env: { ...process.env, TMPDIR: dir, NODE_ENV: "test", PLASTIC_TEST_CAPTURE_TIMEOUTS: String(forcedTimeouts),
      ...(maxSecs !== undefined && { PLASTIC_DRAW_CHECK_MAX_SECS: String(maxSecs) }) },
  });
  t.signal.addEventListener("abort", () => child.kill("SIGINT"), { once: true });
  const completed = once(child, "exit");
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const reply = async () => JSON.parse((await lines.next()).value);
  const ask = async (request, ok = true) => {
    child.stdin.write(JSON.stringify(request) + "\n");
    const result = await reply();
    assert.equal(result.ok, ok, result.error ?? JSON.stringify(result));
    return result;
  };
  async function frame(time, name) {
    const out = path.join(dir, name + ".png");
    const { retries } = await ask({ op: "frame", time, out });
    return { bytes: await readFile(out), retries };
  }
  try {
    if (startupError) {
      assert.match((await reply()).error ?? "", startupError);
      return;
    }
    assert.deepEqual(await reply(), { ok: true, ready: true });
    return await check(ask, frame, dir);
  } finally {
    child.stdin.end();
    assert.deepEqual(await completed, [startupError ? 1 : 0, null]);
  }
}

const drawCheck = { op: "open", check: true, width: 32, height: 24 };

test("export captures transformed translucent text independently of worker frame history", { timeout: 120_000 }, async (t) => {
  const stat = `
export default function Graphic({ time, width, height }) {
  const progress = Math.min(1, time / 0.38);
  const scale = 1.4 * (0.55 + 0.45 * (1 + 2.70158 * Math.pow(progress - 1, 3) + 1.70158 * Math.pow(progress - 1, 2)));
  return <div style={{ width, height, position: "relative" }}>
    <div style={{ position: "absolute", left: 80, top: 280, minWidth: 460, padding: "34px 44px",
      transform: \`scale(\${scale}) rotate(\${(1 - progress) * -5}deg)\`, transformOrigin: "left center",
      opacity: Math.min(1, progress * 2.5), fontFamily: "Inter, sans-serif", background: "rgba(14,14,18,0.94)",
      border: "1px solid rgba(255,255,255,0.13)", borderRadius: 26, boxShadow: "0 24px 70px rgba(0,0,0,0.5)" }}>
      <div style={{ fontSize: 26, fontWeight: 600, color: "#9a9aa6", letterSpacing: 2 }}>UPLOADS</div>
      <div style={{ fontSize: 150, fontWeight: 800, color: "#ffd23f", letterSpacing: -6, lineHeight: 1.05 }}>
        0B
      </div>
      <div style={{ fontSize: 40, fontWeight: 700, color: "#f5f5f7" }}>this week</div>
    </div>
  </div>;
}`;
  const render = (times) => withRenderer(t, "render", 0, async (ask, frame) => {
    await ask({ op: "open", source: stat, width: 1920, height: 1080 });
    const frames = [];
    for (const [i, flicks] of times.entries()) {
      frames.push((await frame(flicks / 705_600_000, String(i))).bytes);
    }
    return frames;
  });
  const first = await render([35_044_800, 58_564_800, 70_324_800]);
  const second = await render([23_284_800, 70_324_800]);
  assert(!first[0].equals(first.at(-1)), "different times must produce different poses");
  assert(first.at(-1).equals(second.at(-1)), "same frame changed with the worker's preceding frames");
});

test("check startup rejects invalid timeout overrides", { timeout: 60_000 }, async (t) => {
  for (const maxSecs of ["", "nonnumeric", 0, 3600, 10 ** 20]) {
    await withRenderer(t, "render", 0, null, {
      maxSecs, args: ["--draw-check"], startupError: /PLASTIC_DRAW_CHECK_MAX_SECS.*1.*120/,
    });
  }
});

async function withSettleHook(t, hook) {
  const work = await mkdtemp(path.join(tmpdir(), "plastic-slow-draw-"));
  t.after(() => rm(work, { recursive: true, force: true }));
  const real = process.env.PLASTIC_TEST_SIDECAR ?? fileURLToPath(new URL(".", import.meta.url));
  const sidecar = path.join(work, "tools", "code-render");
  await mkdir(sidecar, { recursive: true });
  await Promise.all([
    cp(path.resolve(real, "../format-ids.mjs"), path.join(work, "tools/format-ids.mjs")),
    ...["render.mjs", "capture.mjs", "image-mips.mjs", "user-fonts.mjs", "lint.mjs", "runtime"].map((name) =>
      cp(path.join(real, name), path.join(sidecar, name), { recursive: true })),
    symlink(path.join(real, "node_modules"), path.join(sidecar, "node_modules"), "dir"),
    symlink(path.resolve(real, "../../assets"), path.join(work, "assets"), "dir"),
  ]);
  const core = path.join(sidecar, "runtime", "core.js");
  const original = await readFile(core, "utf8");
  await writeFile(core, original.replace("export async function settle()", "async function settleFrame()") + hook);
  return sidecar;
}

test("draw check recovers a graphic that needs more than ten seconds on a fresh page", { timeout: 90_000 }, async (t) => {
  // Delay the real draw's browser-side settle; keep clocks and DOM access out of graphic source.
  const sidecar = await withSettleHook(t, `
export async function settle() {
  if (document.documentElement.dataset.drew) throw new Error("draw retried on the old page");
  document.documentElement.dataset.drew = "yes";
  if (document.querySelector('[data-slow]')) await new Promise(resolve => setTimeout(resolve, 11_000));
  await settleFrame();
}
`);
  await withRenderer(t, "render", 0, async (ask, _, dir) => {
    await ask({ ...drawCheck, source: 'export default (_input) => <div data-slow="yes" style={{width:32,height:24,background:"red"}} />' });
    const out = path.join(dir, "slow.png");
    assert.deepEqual(await ask({ op: "frame", check: true, time: 0, out }), { ok: true, retries: 1 });
    assert.equal((await readFile(out)).subarray(1, 4).toString(), "PNG");
  }, { sidecar, maxSecs: 90 });
});

test("draw retry preserves the order-dependent pixels the verifier must compare", { timeout: 180_000 }, async (t) => {
  // Exceed the normal 10s first attempt and leave room for the page reload and replay.
  const sidecar = await withSettleHook(t, `
export async function settle() {
  if (document.querySelector('[data-time="2"]')) await new Promise(resolve => setTimeout(resolve, 11_000));
  await settleFrame();
}
`);
  const source = `
import { MathUtils } from "three";
export default ({ time }) => {
  const color = "#" + Math.floor(MathUtils.seededRandom(undefined) * 0xffffff).toString(16).padStart(6, "0");
  return <div data-time={time} style={{width:32,height:24,background:color}} />;
};
`;
  await withRenderer(t, "render", 0, async (ask, _, dir) => {
    const capture = async (time, name) => {
      const out = path.join(dir, name + ".png");
      const { retries } = await ask({ op: "frame", check: true, time, out });
      return { retries, bytes: await readFile(out) };
    };
    await ask({ ...drawCheck, source });
    await capture(1, "forward-first");
    const forward = await capture(2, "forward-slow");
    await ask({ ...drawCheck, source });
    const reverse = await capture(2, "reverse-slow");
    assert(forward.retries > 0 && reverse.retries > 0, "both draws must exercise the retry");
    assert.equal(forward.bytes.equals(reverse.bytes), false, "a retry must not mask draw order dependence");
  }, { sidecar, maxSecs: 90 });
});

test("draw check reports a thrown graphic without retrying", { timeout: 45_000 }, async (t) => {
  await withRenderer(t, "render", 0, async (ask, _, dir) => {
    await ask({ ...drawCheck, source: 'export default (_input) => { throw new Error("broken graphic"); }' });
    const out = path.join(dir, "throw.png");
    const result = await ask({ op: "frame", check: true, time: 0, out }, false);
    assert.match(result.error, /broken graphic/);
    assert.equal(result.retries, 0);
    await assert.rejects(readFile(out), { code: "ENOENT" });
  });
});

test("draw check exhausts the configured deadlines on a hung graphic", { timeout: 90_000 }, async (t) => {
  await withRenderer(t, "render", 0, async (ask, _, dir) => {
    await ask({ ...drawCheck, check: false, source: "export default (_input) => { while (true) {} }" });
    const out = path.join(dir, "hung.png");
    const result = await ask({ op: "frame", check: true, time: 0, out }, false);
    assert.deepEqual(result, { ok: false, error: "code draw check timed out (6s) after 3 attempts", retries: 2 });
    await assert.rejects(readFile(out), { code: "ENOENT" });
    // A hung page must not take down the browser, or publish a late/corrupt frame.
    await ask({ ...drawCheck, check: false, source: "export default (_input) => <div />" });
    await ask({ op: "frame", time: 0, out });
    assert.equal((await readFile(out)).subarray(1, 4).toString(), "PNG");
  }, { maxSecs: 6 });
});

const cases = ["render", "preview"].flatMap((mode) =>
  [["DOM", source], ["DOM and Canvas", mixed]].map(([kind, program]) => ({ mode, kind, program })));
for (const { mode, kind, program } of cases) {
  test(`${mode} draws the current ${kind} frame independently of the previous frame`, { timeout: 120_000 }, async (t) => {
    await withRenderer(t, mode, 0, async (ask, frame) => {
      const open = { op: "open", source: program, width: 640, height: 360, previewKey: "test" };
      await ask(open);
      const early = await frame(1.9003, "early");
      const warm = await frame(7, "late-warm");
      await ask({ op: "close" });
      await ask({ ...open, previewKey: "cold" });
      const cold = await frame(7, "late-cold");
      assert.equal(early.bytes.equals(cold.bytes), false, "the early frame must show a different pose");
      assert.equal(warm.bytes.equals(cold.bytes), true, "the late frame must not depend on the previous pose");
    });
  });
}

for (const mode of ["render", "preview"]) {
  test(`${mode} reproduces motion PNGs on forward, backward, and out-of-order seeks`, { timeout: 180_000 }, async t => {
    const open = { op: "open", source: motion, width: 320, height: 180, previewKey: "motion" };
    const times = [0.35, 0.875, 1.75, 2.75];
    await withRenderer(t, mode, 0, async (ask, frame) => {
      await ask(open);
      const baseline = [];
      for (const [i, time] of times.entries()) baseline.push((await frame(time, `forward-${i}`)).bytes);
      assert.equal(new Set(baseline.map(bytes => bytes.toString("base64"))).size, times.length);
      const [width, height] = mode === "preview" ? [160, 90] : [320, 180];
      for (const png of baseline) {
        assert.equal(png.readUInt32BE(16), width);
        assert.equal(png.readUInt32BE(20), height);
      }
      for (const [i, index] of [2, 0, 3, 1, 0, 2].entries()) {
        assert.deepEqual((await frame(times[index], `seek-${i}`)).bytes, baseline[index], `seek to ${times[index]}s`);
      }
      await ask({ op: "close" });
      await ask({ ...open, previewKey: "motion-cold" });
      assert.deepEqual((await frame(times[0], "cold")).bytes, baseline[0]);
    });
  });

  // Three browser launches and real captures can queue behind parallel renderer tests.
  test(`${mode} retries a screenshot timeout without changing the PNG`, { timeout: 240_000 }, async (t) => {
    const open = { op: "open", source: mixed, width: 640, height: 360, previewKey: "retry" };
    const draw = (forcedTimeouts) => withRenderer(t, mode, forcedTimeouts, async (ask, frame) => {
      await ask(open);
      const result = await frame(7, "late");
      assert.equal(result.retries, forcedTimeouts);
      const next = await frame(1.9003, "early");
      assert.equal(next.retries, 0, "retry count belongs to the current frame");
      assert.equal(next.bytes.equals(result.bytes), false, "the next pose must still draw");
      return result.bytes;
    });
    const baseline = await draw(0);
    for (const forcedTimeouts of [1, 2]) {
      assert.equal((await draw(forcedTimeouts)).equals(baseline), true, `PNG after ${forcedTimeouts} retries`);
    }
  });

  // Leave time for the browser to start, reopen the page twice, and draw the next frame.
  test(`${mode} stops after three screenshot attempts`, { timeout: 90_000 }, async (t) => {
    await withRenderer(t, mode, 3, async (ask, frame, dir) => {
      await ask({ op: "open", source, width: 640, height: 360, previewKey: "capped" });
      const failed = await ask({ op: "frame", time: 7, out: path.join(dir, "capped.png") }, false);
      assert.match(failed.error, /graphic capture failed after 2 retries: injected screenshot timeout/);
      assert.equal((await frame(7, "after-cap")).retries, 0);
    });
  });

  test(`${mode} reports a thrown draw before retrying any screenshots`, { timeout: 30_000 }, async (t) => {
    const throwing = source.replace("return <div", "if (time === 1) throw new Error('broken graphic'); return <div");
    await withRenderer(t, mode, 2, async (ask, frame) => {
      await ask({ op: "open", source: throwing, width: 640, height: 360, previewKey: "throw" });
      const failed = await ask({ op: "frame", time: 1 }, false);
      assert.match(failed.error, /broken graphic/);
      assert.doesNotMatch(failed.error, /retries|injected screenshot timeout/);
      assert.equal((await frame(7, "after-throw")).retries, 2);
    });
  });
}
