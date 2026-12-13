import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { inflateSync } from "node:zlib";

// Alpha channel of an 8-bit RGBA PNG.
function alpha(bytes) {
  let at = 8, width = 0, height = 0;
  const idat = [];
  while (at < bytes.length) {
    const length = bytes.readUInt32BE(at), kind = bytes.toString("latin1", at + 4, at + 8);
    const body = bytes.subarray(at + 8, at + 8 + length);
    if (kind === "IHDR") [width, height] = [body.readUInt32BE(0), body.readUInt32BE(4)];
    if (kind === "IDAT") idat.push(body);
    at += 12 + length;
  }
  const raw = inflateSync(Buffer.concat(idat)), stride = width * 4, out = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)], row = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    for (let x = 0; x < stride; x++) {
      const a = x >= 4 ? out[y * stride + x - 4] : 0, b = y ? out[(y - 1) * stride + x] : 0, c = x >= 4 && y ? out[(y - 1) * stride + x - 4] : 0;
      const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
      out[y * stride + x] = (row[x] + [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][filter]) & 255;
    }
  }
  return out.filter((_, i) => (i & 3) === 3);
}

// 100 composited full-frame layers need about 400 MB of tiles, more than cc's default tile budget.
// Each layer adds the same alpha everywhere, so a tile cc skipped shows as a patch of lower alpha.
const source = `export default function Graphic({ width }) {
  return <div>{Array.from({ length: 100 }, (_, i) => <div key={i} style={{ position: "absolute", inset: 0,
    willChange: "transform", background: "repeating-linear-gradient(45deg, rgba(233,220,198,0.02) 0 7px, rgba(196,167,125,0.02) 7px 13px)" }} />)}</div>;
}`;

test("a frame with many composited layers draws every tile", { timeout: 120_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-tile-budget-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const root = process.env.PLASTIC_TEST_SIDECAR ?? fileURLToPath(new URL(".", import.meta.url));
  const child = spawn(process.execPath, [path.join(root, "render.mjs")], {
    stdio: ["pipe", "pipe", "inherit"], env: { ...process.env, TMPDIR: dir },
  });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const ask = async (request) => {
    if (request) child.stdin.write(JSON.stringify(request) + "\n");
    const reply = JSON.parse((await lines.next()).value);
    assert.equal(reply.ok, true, reply.error);
  };
  try {
    await ask();
    await ask({ op: "open", source, width: 1024, height: 1024, assets: {} });
    const out = path.join(dir, "frame.png");
    await ask({ op: "frame", time: 0, out });
    const values = alpha(await readFile(out));
    const [min, max] = values.reduce(([lo, hi], v) => [Math.min(lo, v), Math.max(hi, v)], [255, 0]);
    assert.equal(min, max, `alpha ranges ${min}..${max}: some tiles were not drawn`);
  } finally {
    child.stdin.end();
    await once(child, "exit");
  }
});
