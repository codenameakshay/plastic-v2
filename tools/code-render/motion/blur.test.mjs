import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { inflateSync } from "node:zlib";
import { browserSelection } from "../capture.mjs";
import { blurTimes } from "./blur.mjs";
import { lint } from "../lint.mjs";

const W = 96, H = 64;

// Static scene: opaque card, translucent overlay and a gradient. Graphics keep scenes inside the function.
// `radius` adds rounded corners: any group with opacity below 1 antialiases those edges differently
// from the plain render in Chromium (a few edge pixels), whatever the blur does.
const staticScene = (blur, radius = 0) => `import { MotionBlur } from "plastic/motion";
export default function Graphic({ time, width, height }) {
  const scene = () => <div style={{ position: "absolute", inset: 0 }}>
    <div style={{ position: "absolute", left: 6, top: 5, width: 60, height: 40, background: "rgb(100,150,200)", borderRadius: ${radius} }} />
    <div style={{ position: "absolute", left: 30, top: 20, width: 50, height: 36, background: "rgba(220,60,90,0.5)" }} />
    <div style={{ position: "absolute", left: 10, top: 40, width: 70, height: 14, background: "linear-gradient(90deg, #fff, #123)" }} />
  </div>;
  return <div style={{ width, height, position: "relative" }}>
    ${blur ? "<MotionBlur time={time} fps={30} shutter={180} samples={8} render={scene} />" : "{scene()}"}
  </div>;
}`;

// A moving scene with transparency: opaque, translucent and gradient layers sliding at different speeds.
const movingScene = (blur, samples = 8) => `import { MotionBlur } from "plastic/motion";
export default function Graphic({ time, width, height }) {
  const scene = (t) => <div style={{ position: "absolute", inset: 0 }}>
    <div style={{ position: "absolute", left: 4 + 150 * t, top: 5, width: 30, height: 22, background: "rgb(100,150,200)" }} />
    <div style={{ position: "absolute", left: 20 + 90 * t, top: 16, width: 36, height: 30, background: "rgba(220,60,90,0.5)" }} />
    <div style={{ position: "absolute", left: 2 + 210 * t, top: 38, width: 40, height: 14, background: "linear-gradient(90deg, #fff, #123)" }} />
  </div>;
  return <div style={{ width, height, position: "relative" }}>
    ${blur ? `<MotionBlur time={time} fps={30} shutter={180} samples={${samples}} render={scene} />` : "{scene(time)}"}
  </div>;
}`;

// A 20x20 white box moving 600 px/s to the right on a transparent background.
const movingBox = (blur, samples = 8) => `import { MotionBlur } from "plastic/motion";
export default function Graphic({ time, width, height }) {
  const scene = (t) => <div style={{ position: "absolute", left: 10 + 600 * t, top: 20, width: 20, height: 20, background: "#fff" }} />;
  return <div style={{ width, height, position: "relative" }}>
    ${blur ? `<MotionBlur time={time} fps={30} shutter={180} samples={${samples}} render={scene} />` : "{scene(time)}"}
  </div>;
}`;

function decodePng(bytes) {
  assert.equal(bytes.subarray(0, 8).toString("hex"), "89504e470d0a1a0a");
  let at = 8, width = 0, height = 0, depth = 0, type = 0;
  const idat = [];
  while (at < bytes.length) {
    const length = bytes.readUInt32BE(at), kind = bytes.toString("latin1", at + 4, at + 8);
    const body = bytes.subarray(at + 8, at + 8 + length);
    if (kind === "IHDR") [width, height, depth, type] = [body.readUInt32BE(0), body.readUInt32BE(4), body[8], body[9]];
    if (kind === "IDAT") idat.push(body);
    at += 12 + length;
  }
  assert.equal(depth, 8);
  assert.equal(type, 6, "expected RGBA");
  const raw = inflateSync(Buffer.concat(idat)), stride = width * 4, out = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)], row = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    for (let x = 0; x < stride; x++) {
      const a = x >= 4 ? out[y * stride + x - 4] : 0, b = y ? out[(y - 1) * stride + x] : 0, c = x >= 4 && y ? out[(y - 1) * stride + x - 4] : 0;
      const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
      const predictor = [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][filter];
      out[y * stride + x] = (row[x] + predictor) & 255;
    }
  }
  return { width, height, data: out };
}

async function withRenderer(t, body) {
  const browser = browserSelection({ ...process.env, PLASTIC_CHROME: undefined }, []);
  assert(browser.present && browser.revision === "1255",
    "Install the pinned shell first: node node_modules/playwright-core/cli.js install chromium-headless-shell");
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-motion-blur-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const renderer = fileURLToPath(new URL("../render.mjs", import.meta.url));
  const child = spawn(process.execPath, [renderer, "--draw-check"], {
    env: { ...process.env, TMPDIR: dir, PLASTIC_CHROME: browser.path },
    stdio: ["pipe", "pipe", "inherit"],
  });
  const exited = once(child, "exit");
  t.signal.addEventListener("abort", () => child.kill("SIGINT"), { once: true });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  async function ask(request) {
    child.stdin.write(JSON.stringify(request) + "\n");
    const line = await lines.next();
    assert(!line.done, "renderer exited without a reply");
    const response = JSON.parse(line.value);
    assert.equal(response.ok, true, response.error ?? JSON.stringify(response));
    return response;
  }
  try {
    assert.equal((await lines.next().then((l) => JSON.parse(l.value))).ready, true);
    let n = 0;
    await body({
      open: (source, check = false) => ask({ op: "open", source, width: W, height: H, check }),
      async frame(time, check = false) {
        const out = path.join(dir, `f${n++}.png`);
        await ask({ op: "frame", time, out, check });
        return decodePng(await readFile(out));
      },
      ask,
    });
  } finally {
    child.stdin.end();
    assert.deepEqual(await exited, [0, null]);
  }
}

// Premultiplied channel values: what the image adds when it is composited over anything.
const premult = (img) => Array.from(img.data, (v, i) => (i & 3) === 3 ? v : v * img.data[i | 3 ] / 255);
const maxDiff = (a, b) => { const x = Array.isArray(a) ? a : premult(a), y = Array.isArray(b) ? b : premult(b); return x.reduce((m, v, i) => Math.max(m, Math.abs(v - y[i])), 0); };
const px = (img, x, y) => [...img.data.subarray((y * img.width + x) * 4, (y * img.width + x) * 4 + 4)];

test("blur sub-times centre on the frame, stay bounded and ignore history", () => {
  const times = blurTimes(1, 30, 180, 8);
  assert.equal(times.length, 8);
  assert.ok(Math.abs(times.reduce((a, b) => a + b) / 8 - 1) < 1e-12);
  assert.ok(Math.abs(times[7] - times[0] - (7 / 8) * (0.5 / 30)) < 1e-12);
  assert.equal(blurTimes(1, 30, 0, 8).length, 1);
  assert.equal(blurTimes(1, 30, 180, 1000).length, 64);
  assert.equal(blurTimes(1, 30, 180, 0).length, 2);
  assert.deepEqual(blurTimes(0.001, 30, 180, 4).filter((t) => t < 0), []);
  assert.deepEqual(blurTimes(2.5, 30, 180, 8), blurTimes(2.5, 30, 180, 8));
  assert.equal(blurTimes(1, 30, 180, Number.NaN).length, 8);
});

test("MotionBlur handles NaN samples without overflowing the stack", async () => {
  const { MotionBlur } = await import("./blur.mjs");
  const tree = MotionBlur({ time: 1, fps: 30, shutter: 180, samples: Number.NaN, render: (t) => String(t) });
  assert.ok(tree);
});

test("MotionBlur passes the graphic lint", () => {
  assert.deepEqual(lint(movingBox(true)), []);
});

test("static content under MotionBlur matches the plain render", { timeout: 120_000 }, async (t) => {
  await withRenderer(t, async ({ open, frame }) => {
    await open(staticScene(false));
    const plain = await frame(1);
    await open(staticScene(true));
    const blurred = await frame(1);
    t.diagnostic(`static max abs diff ${maxDiff(plain, blurred)}`);
    assert.ok(maxDiff(plain, blurred) <= 2, `max diff ${maxDiff(plain, blurred)}`);
    // Rounded corners: only edge pixels move (Chromium antialiases any opacity group differently).
    await open(staticScene(false, 9));
    const roundedPlain = premult(await frame(1));
    await open(staticScene(true, 9));
    const rounded = premult(await frame(1));
    const off = roundedPlain.filter((v, i) => Math.abs(v - rounded[i]) > 2).length;
    t.diagnostic(`rounded corners: ${off} of ${rounded.length} values differ by more than 2, max ${maxDiff(roundedPlain, rounded)}`);
    assert.ok(off < 40, `${off} values differ`);
  });
});

test("a moving translucent scene equals the float average of plain frames", { timeout: 120_000 }, async (t) => {
  await withRenderer(t, async ({ open, frame }) => {
    for (const samples of [4, 6, 8, 12]) {
      const times = blurTimes(0.2, 30, 180, samples);
      await open(movingScene(false));
      const mean = new Array(W * H * 4).fill(0);
      for (const time of times) premult(await frame(time)).forEach((v, i) => { mean[i] += v / samples; });
      await open(movingScene(true, samples));
      const blurred = premult(await frame(0.2));
      const worst = maxDiff(mean, blurred);
      const mad = mean.reduce((sum, v, i) => sum + Math.abs(v - blurred[i]), 0) / mean.length;
      t.diagnostic(`${samples} samples: max abs diff from the float average ${worst.toFixed(2)}, mean ${mad.toFixed(3)}`);
      // Chromium holds every group in 8 bits: each nesting level can add half a level of rounding.
      assert.ok(worst <= 4 && mad < 0.5, `${samples} samples differ by ${worst} (mean ${mad})`);
    }
  });
});

test("a fast box smears horizontally with a smooth alpha ramp and no vertical spread", { timeout: 120_000 }, async (t) => {
  await withRenderer(t, async ({ open, frame }) => {
    await open(movingBox(true));
    // 600 px/s, 1/60 s of shutter each side: the box centre at t=0.1 is x=80 and it sweeps +-5 px.
    const img = await frame(0.1);
    const alpha = (x, y) => px(img, x, y)[3];
    const row = Array.from({ length: W }, (_, x) => alpha(x, 30));
    t.diagnostic(`alpha row y=30: ${row.slice(60, 112 - 0).join(",")}`);
    // Left of the smear and right of it: clear. Inside the always-covered core: opaque.
    assert.equal(alpha(60, 30), 0);
    assert.equal(alpha(W - 1, 30), 0);
    const left = row.findIndex((a) => a > 0), right = row.length - 1 - [...row].reverse().findIndex((a) => a > 0);
    assert.ok(right - left > 20 + 5, `smear ${left}..${right} must be wider than the box`);
    const ramp = row.slice(left, right + 1);
    assert.ok(ramp.some((a) => a > 10 && a < 245), "alpha ramps instead of stepping");
    // Alpha rises, plateaus, falls: monotone on each side (within rounding).
    const peak = ramp.indexOf(Math.max(...ramp));
    for (let i = 1; i <= peak; i++) assert.ok(ramp[i] >= ramp[i - 1] - 2, `rising at ${i}: ${ramp}`);
    for (let i = peak + 1; i < ramp.length; i++) assert.ok(ramp[i] <= ramp[i - 1] + 2, `falling at ${i}: ${ramp}`);
    assert.ok(Math.max(...ramp) >= 253);
    // Colour stays white where alpha is partial (premultiplied add is exact).
    for (let x = left; x <= right; x++) if (alpha(x, 30)) assert.ok(px(img, x, 30)[0] >= 253, `colour at ${x}`);
    // No vertical spread: rows outside the box are fully clear, rows inside match.
    for (let x = 0; x < W; x++) {
      assert.equal(alpha(x, 19), 0, `row above, x=${x}`);
      assert.equal(alpha(x, 40), 0, `row below, x=${x}`);
      assert.ok(Math.abs(alpha(x, 21) - alpha(x, 38)) <= 1);
    }
  });
});

test("averaging is exact: a one pixel box moving across n pixels gives alpha 255/n", { timeout: 120_000 }, async (t) => {
  // Four samples over 4 px of travel, each sample on its own pixel: alpha 255/4 each.
  const source = `import { MotionBlur } from "plastic/motion";
export default function Graphic({ time, width, height }) {
  const scene = (t) => <div style={{ position: "absolute", left: 20 + Math.round(t * 240), top: 10, width: 1, height: 4, background: "#fff" }} />;
  return <div style={{ width, height, position: "relative" }}>
    <MotionBlur time={time} fps={30} shutter={360} samples={4} render={scene} />
  </div>;
}`;
  await withRenderer(t, async ({ open, frame }) => {
    await open(source);
    // Interval 1/30 s = 8 px at 240 px/s, but Math.round(time*240) over 4 samples at +-4 px: offsets -3,-1,+1,+3 px.
    const img = await frame(1 / 30);
    const alphas = Array.from({ length: 12 }, (_, i) => px(img, 20 + 8 - 5 + i, 11)[3]);
    t.diagnostic(`alpha ${alphas}`);
    const lit = alphas.filter(Boolean);
    assert.equal(lit.length, 4);
    for (const a of lit) assert.ok(Math.abs(a - 64) <= 1, `alpha ${a}`);
  });
});

test("forward and reverse frames are identical and the graphic passes the draw check", { timeout: 180_000 }, async (t) => {
  await withRenderer(t, async ({ open, frame }) => {
    await open(movingBox(true), true);
    const times = [0, 0.05, 0.1, 0.15, 0.2];
    const forward = [];
    for (const time of times) forward.push(await frame(time, true));
    const reverse = [];
    for (const time of [...times].reverse()) reverse.push(await frame(time, true));
    reverse.reverse();
    forward.forEach((img, i) => assert.equal(Buffer.compare(img.data, reverse[i].data), 0, `time ${times[i]}`));
  });
});
