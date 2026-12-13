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
import { lint } from "../lint.mjs";

const W = 520, H = 110;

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
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-write-on-"));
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
      open: (source, check = false, width = W, height = H) => ask({ op: "open", source, width, height, check }),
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


const STYLE = `{ position: "absolute", left: 20, top: 10, fontFamily: "Inter, sans-serif", fontSize: 64, lineHeight: 84, fontWeight: 800, color: "#000" }`;

// WriteOn alone, a plain text div with the same style, or a red 2 px marker standing on the pen.
const graphic = (kind, { text = "HHHHHHHH", start = 0, end = 1, words = "undefined", extra = "" } = {}) => {
  const props = `time={time} text={${JSON.stringify(text)}} start={${start}} end={${end}} style={${STYLE}} words={${words}} ${extra}`;
  const body = kind === "plain"
    ? `<div style={{ ...${STYLE}, lineHeight: "84px", whiteSpace: "pre" }}>{${JSON.stringify(text)}}</div>`
    : kind === "pen"
      ? `{(() => { const pen = writeOnPen({ time, text: ${JSON.stringify(text)}, start: ${start}, end: ${end}, style: ${STYLE}, words: ${words} });
        return <div style={{ position: "absolute", left: 20 + pen.x - 1, top: 10 + pen.y - 30, width: 2, height: 30, background: "#f00" }} />; })()}`
      : `<WriteOn ${props} />`;
  return `import { WriteOn, writeOnPen } from "plastic/motion";
export default function Graphic({ time, width, height }) {
  return <div style={{ width, height, position: "relative" }}>${body}</div>;
}`;
};

const alphaAt = (img, x, y) => img.data[(y * img.width + x) * 4 + 3];
const maxChannelDiff = (a, b) => a.data.reduce((m, v, i) => Math.max(m, Math.abs(v - b.data[i])), 0);
const inkColumns = (img) => Array.from({ length: img.width }, (_, x) => x).filter((x) => Array.from({ length: img.height }, (_, y) => alphaAt(img, x, y)).some((a) => a > 8));

// The marker's centre column and its bottom row: the pen on the baseline.
function penOf(img) {
  let sum = 0, weight = 0, bottom = -1;
  for (let y = 0; y < img.height; y++) for (let x = 0; x < img.width; x++) {
    const i = (y * img.width + x) * 4;
    if (img.data[i] > 200 && img.data[i + 1] < 80 && img.data[i + 3] > 0) { sum += (x + 0.5) * img.data[i + 3]; weight += img.data[i + 3]; bottom = y; }
  }
  assert.ok(weight > 0, "pen marker not drawn");
  return { x: sum / weight, baseline: bottom + 1 };
}

// Where the mask is half on along image row y: mask = revealed alpha / plain alpha on opaque stem pixels.
function crossing(reveal, plain, y) {
  const pts = [];
  for (let x = 0; x < plain.width; x++) {
    if (alphaAt(plain, x, y) < 250) continue;
    const m = alphaAt(reveal, x, y) / 255;
    if (m > 0.04 && m < 0.96) pts.push([m, x + 0.5]);
  }
  assert.ok(pts.length >= 2, `only ${pts.length} points on the soft edge at row ${y}`);
  const n = pts.length, sm = pts.reduce((s, p) => s + p[0], 0), sx = pts.reduce((s, p) => s + p[1], 0);
  const smm = pts.reduce((s, p) => s + p[0] * p[0], 0), smx = pts.reduce((s, p) => s + p[0] * p[1], 0);
  const slope = (n * smx - sm * sx) / (n * smm - sm * sm);
  return (sx - slope * sm) / n + slope * 0.5;
}

test("WriteOn and writeOnPen pass the graphic lint", () => {
  assert.deepEqual(lint(graphic("write")), []);
  assert.deepEqual(lint(graphic("pen")), []);
});

test("nothing before start, and the plain text after end", { timeout: 120_000 }, async (t) => {
  await withRenderer(t, async ({ open, frame }) => {
    await open(graphic("write", { start: 0.5, end: 1.5 }));
    const before = await frame(0.5);
    assert.equal(Math.max(...Array.from(before.data).filter((_, i) => i % 4 === 3)), 0, "ink at start");
    assert.equal(Math.max(...Array.from((await frame(0)).data).filter((_, i) => i % 4 === 3)), 0);
    const after = await frame(1.5);
    const later = await frame(3);
    await open(graphic("plain", { start: 0.5, end: 1.5 }));
    const plain = await frame(1.5);
    assert.ok(inkColumns(plain).length > 200);
    t.diagnostic(`after end vs plain: ${maxChannelDiff(after, plain)}, ${maxChannelDiff(later, plain)}`);
    assert.ok(maxChannelDiff(after, plain) <= 2);
    assert.ok(maxChannelDiff(later, plain) <= 2);
    // hold shows the whole text before start
    await open(graphic("write", { start: 0.5, end: 1.5, extra: "hold={true}" }));
    assert.ok(maxChannelDiff(await frame(0.1), plain) <= 2);
  });
});

test("midway the ink stops at a soft, slanted edge that sits on the pen", { timeout: 120_000 }, async (t) => {
  await withRenderer(t, async ({ open, frame }) => {
    await open(graphic("plain"));
    const plain = await frame(1);
    await open(graphic("pen"));
    const mid = 0.5, pen = penOf(await frame(mid));
    await open(graphic("write"));
    const reveal = await frame(mid);
    const feather = 0.35 * 64, lean = Math.tan(12 * Math.PI / 180);
    t.diagnostic(`pen x ${pen.x.toFixed(2)} baseline ${pen.baseline}`);
    // No ink right of the edge plus half a feather, on every row (the edge leans right going up).
    for (let y = 0; y < reveal.height; y++) {
      const limit = pen.x + (pen.baseline - y) * lean + feather / 2 + 1;
      for (let x = Math.ceil(limit); x < reveal.width; x++) assert.equal(alphaAt(reveal, x, y), 0, `ink at ${x},${y} right of ${limit.toFixed(1)}`);
    }
    // Ink exists on the left, and is fully opaque well left of the edge.
    assert.ok(inkColumns(reveal).length > 40);
    const soft = [];
    for (let x = 0; x < plain.width; x++) if (alphaAt(plain, x, pen.baseline - 3) >= 250) soft.push(alphaAt(reveal, x, pen.baseline - 3));
    assert.ok(soft.filter((a) => a > 20 && a < 235).length >= 4, `soft values ${soft}`);
    assert.ok(soft.includes(255));
    // The half-visible point on the baseline is the pen x (within 1 px) and it leans right going up.
    const base = crossing(reveal, plain, pen.baseline - 2), top = crossing(reveal, plain, pen.baseline - 40);
    t.diagnostic(`edge at baseline ${base.toFixed(2)}, 38 px higher ${top.toFixed(2)}, expected lean ${(38 * lean).toFixed(2)}`);
    assert.ok(Math.abs(base - pen.x) <= 1.2, `edge ${base} vs pen ${pen.x}`);
    assert.ok(Math.abs(top - base - 38 * lean) <= 1.5, `lean ${top - base}`);
  });
});

test("pen moves right and tracks the edge over the whole write", { timeout: 120_000 }, async (t) => {
  await withRenderer(t, async ({ open, frame }) => {
    await open(graphic("plain"));
    const plain = await frame(1);
    const xs = [];
    for (const time of [0.3, 0.45, 0.6, 0.75, 0.9]) {
      await open(graphic("pen"));
      const pen = penOf(await frame(time));
      await open(graphic("write"));
      const base = crossing(await frame(time), plain, pen.baseline - 2);
      assert.ok(Math.abs(base - pen.x) <= 1.2, `t=${time}: edge ${base.toFixed(2)} pen ${pen.x.toFixed(2)}`);
      xs.push(pen.x);
    }
    assert.deepEqual([...xs].sort((a, b) => a - b), xs);
  });
});

test("words timing: a word does not start before its start time", { timeout: 120_000 }, async (t) => {
  const words = "[{ start: 0.2, end: 0.5 }, { start: 1.0, end: 1.4 }]";
  await withRenderer(t, async ({ open, frame }) => {
    const text = "HH HH";
    await open(graphic("plain", { text, end: 2 }));
    const cols = inkColumns(await frame(2));
    const gap = cols.find((x, i) => cols[i + 1] - x > 10);
    const secondStart = cols[cols.findIndex((x) => x === gap) + 1];
    await open(graphic("write", { text, end: 2, words }));
    assert.equal(inkColumns(await frame(0.19)).length, 0, "first word before its start");
    assert.ok(inkColumns(await frame(0.35)).length > 0);
    const between = await frame(0.9);
    assert.ok(Math.max(...inkColumns(between)) <= gap, "first word not finished before the second");
    assert.ok(Math.max(...inkColumns(between)) >= gap - 2, "first word complete");
    const justBefore = inkColumns(await frame(0.99));
    assert.ok(Math.max(...justBefore) < secondStart, `second word showed before 1.0: ${Math.max(...justBefore)} >= ${secondStart}`);
    assert.ok(Math.max(...inkColumns(await frame(1.2))) >= secondStart);
    t.diagnostic(`gap ${gap}, second word starts at column ${secondStart}`);
  });
});

test("lines are written one after the other", { timeout: 120_000 }, async (t) => {
  await withRenderer(t, async ({ open, frame }) => {
    await open(graphic("plain", { text: "HH\nHH", end: 2 }), false, W, 200);
    const plain = await frame(2);
    await open(graphic("write", { text: "HH\nHH", end: 2 }), false, W, 200);
    const early = await frame(0.4);
    const rows = Array.from({ length: early.height }, (_, y) => y).filter((y) => Array.from({ length: early.width }, (_, x) => alphaAt(early, x, y)).some((a) => a > 8));
    assert.ok(rows.length && Math.max(...rows) < 10 + 84, `second line already showing, rows ${rows[0]}..${Math.max(...rows)}`);
    const final = await frame(2);
    assert.ok(maxChannelDiff(final, plain) <= 2);
  });
});

test("forward and reverse frames are identical and the graphic passes the draw check", { timeout: 180_000 }, async (t) => {
  await withRenderer(t, async ({ open, frame }) => {
    const times = [0, 0.2, 0.5, 0.8, 1.1];
    for (const kind of ["write", "pen"]) {
      await open(graphic(kind, { text: "HH HH", words: "[{ start: 0.1, end: 0.4 }, { start: 0.6, end: 0.9 }]" }), true);
      const forward = [];
      for (const time of times) forward.push(await frame(time, true));
      const reverse = [];
      for (const time of [...times].reverse()) reverse.push(await frame(time, true));
      reverse.reverse();
      forward.forEach((img, i) => assert.equal(Buffer.compare(img.data, reverse[i].data), 0, `${kind} time ${times[i]}`));
    }
  });
});

test("empty or whitespace text renders without throwing and never reports writing", { timeout: 120_000 }, async (t) => {
  const probe = (text) => `import { WriteOn, writeOnPen } from "plastic/motion";
export default function Graphic({ time, width, height }) {
  const pen = writeOnPen({ time, text: ${JSON.stringify(text)}, start: 0, end: 1, style: ${STYLE} });
  return <div style={{ width, height, position: "relative" }}>
    <WriteOn time={time} text={${JSON.stringify(text)}} start={0} end={1} style={${STYLE}} />
    {pen.writing ? <div style={{ position: "absolute", inset: 0, background: "#f00" }} /> : null}
  </div>;
}`;
  await withRenderer(t, async ({ open, frame }) => {
    for (const text of ["", "   "]) {
      await open(probe(text));
      const img = await frame(0.5);
      assert.equal(inkColumns(img).length, 0, `unexpected ink or writing=true for ${JSON.stringify(text)}`);
    }
  });
});

test("writeOnPen reports writing=false before the first word, during long pauses, between lines and after the last word", { timeout: 120_000 }, async (t) => {
  const words = "[{ start: 0.3, end: 0.6 }, { start: 1.2, end: 1.5 }, { start: 2.0, end: 2.3 }]";
  const probe = `import { writeOnPen } from "plastic/motion";
export default function Graphic({ time, width, height }) {
  const pen = writeOnPen({ time, text: "HH HH\\nHH", start: 0, end: 3, style: ${STYLE}, words: ${words} });
  return <div style={{ width, height, position: "relative" }}>
    {pen.writing ? <div style={{ position: "absolute", left: 0, top: 0, width: 10, height: 10, background: "#f00" }} /> : null}
  </div>;
}`;
  await withRenderer(t, async ({ open, frame }) => {
    await open(probe);
    const isWriting = async (time) => alphaAt(await frame(time), 5, 5) > 0;
    assert.equal(await isWriting(0.15), false, "before first word start");
    assert.equal(await isWriting(0.45), true, "during first word");
    assert.equal(await isWriting(0.8), false, "paused between words before glide");
    assert.equal(await isWriting(1.15), false, "gliding between words");
    assert.equal(await isWriting(1.35), true, "during second word");
    assert.equal(await isWriting(1.75), false, "between lines");
    assert.equal(await isWriting(2.15), true, "during third word");
    assert.equal(await isWriting(2.6), false, "after last word before end");
  });
});

test("negative slant leans left going up and stays centred on the pen, and feather=0 avoids NaN", { timeout: 120_000 }, async (t) => {
  await withRenderer(t, async ({ open, frame }) => {
    await open(graphic("plain"));
    const plain = await frame(1);
    const penSource = `import { writeOnPen } from "plastic/motion";
export default function Graphic({ time, width, height }) {
  const pen = writeOnPen({ time, text: "HHHHHHHH", start: 0, end: 1, style: ${STYLE}, slant: -12 });
  return <div style={{ width, height, position: "relative" }}>
    <div style={{ position: "absolute", left: 20 + pen.x - 1, top: 10 + pen.y - 30, width: 2, height: 30, background: "#f00" }} />
  </div>;
}`;
    await open(penSource);
    const pen = penOf(await frame(0.5));
    await open(graphic("write", { extra: "slant={-12}" }));
    const reveal = await frame(0.5);
    const lean = Math.tan(-12 * Math.PI / 180);
    const base = crossing(reveal, plain, pen.baseline - 2);
    const top = crossing(reveal, plain, pen.baseline - 40);
    assert.ok(Math.abs(base - pen.x) <= 1.2, `negative slant edge ${base.toFixed(2)} vs pen ${pen.x.toFixed(2)}`);
    assert.ok(Math.abs(top - base - 38 * lean) <= 1.5, `negative slant lean ${(top - base).toFixed(2)} vs ${(38 * lean).toFixed(2)}`);
    // feather=0 should produce a sharp edge with visible ink on the left and none on the right.
    await open(graphic("write", { extra: "feather={0}" }));
    const hard = await frame(0.5);
    const cols = inkColumns(hard);
    assert.ok(cols.length > 40 && Math.max(...cols) < Math.max(...inkColumns(plain)) - 20, `feather=0 cols ${cols.length}`);
  });
});
