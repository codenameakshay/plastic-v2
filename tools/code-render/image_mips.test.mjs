import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { crc32, deflateSync } from "node:zlib";

// Noise survives downscaling, so a mip level built from a different parent changes pixels.
// Odd sizes matter: power-of-two mip chains compose exactly, whatever the parent.
function noisePng(width, height) {
  const rows = Buffer.alloc(height * (width * 4 + 1));
  let seed = 1;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width * 4; x++) {
      seed = (seed * 1103515245 + 12345) >>> 0;
      rows[y * (width * 4 + 1) + 1 + x] = x % 4 === 3 ? 255 : seed >>> 24;
    }
  }
  const chunk = (type, data) => {
    const out = Buffer.alloc(data.length + 12);
    out.writeUInt32BE(data.length);
    out.write(type, 4, "latin1");
    data.copy(out, 8);
    out.writeUInt32BE(crc32(out.subarray(4, out.length - 4)), out.length - 4);
    return out;
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width);
  header.writeUInt32BE(height, 4);
  header.set([8, 6], 8);
  return Buffer.concat([Buffer.from("89504e470d0a1a0a", "hex"), chunk("IHDR", header),
    chunk("IDAT", deflateSync(rows)), chunk("IEND", Buffer.alloc(0))]);
}

const source = `export default function Graphic({ time, assets }) {
  const A = assets.noise;
  return <img src={A.url} style={{ position: "absolute", left: 0, top: 0, width: A.width * time, height: A.height * time }} />;
}`;

// The draw check renders sample frames forward, then in reverse on a fresh page, and compares them.
// Two images and a video asset (a different PNG each frame) must not make the pixels depend on order.
test("several image assets and a video asset draw the same in either order", { timeout: 240_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-multi-assets-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const files = { a: path.join(dir, "a.png"), b: path.join(dir, "b.png") };
  await writeFile(files.a, noisePng(1001, 777));
  await writeFile(files.b, noisePng(641, 487));
  const videoFrames = [];
  for (const [i, [w, h]] of [[1280, 721], [1280, 721], [1280, 721]].entries()) {
    const file = path.join(dir, `video-${i}.png`);
    await writeFile(file, noisePng(w + i, h));
    videoFrames.push(file);
  }
  const multi = `export default function Graphic({ time, assets }) {
    const { a, b, v } = assets;
    return <div style={{ position: "relative", width: 96, height: 96 }}>
      <img src={a.url} style={{ position: "absolute", left: 0, top: 0, width: a.width * (0.03 + time / 10), height: a.height * (0.03 + time / 10) }} />
      <img src={b.url} style={{ position: "absolute", left: 40, top: 0, width: b.width * 0.05, height: b.height * 0.05 }} />
      <img src={v.url} style={{ position: "absolute", left: 0, top: 48, width: 96, height: 48 }} />
    </div>;
  }`;
  const root = process.env.PLASTIC_TEST_SIDECAR ?? fileURLToPath(new URL(".", import.meta.url));
  const times = [0.1, 0.5, 0.9];
  const pass = async (order) => {
    const child = spawn(process.execPath, [path.join(root, "render.mjs"), "--draw-check"], {
      stdio: ["pipe", "pipe", "inherit"], env: { ...process.env, TMPDIR: dir },
    });
    const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
    const ask = async (request) => {
      if (request) child.stdin.write(JSON.stringify(request) + "\n");
      const reply = JSON.parse((await lines.next()).value);
      assert.equal(reply.ok, true, reply.error);
    };
    const frames = [];
    try {
      await ask();
      await ask({ op: "open", check: true, source: multi, width: 96, height: 96, assets: {
        a: { path: files.a, width: 1001, height: 777 }, b: { path: files.b, width: 641, height: 487 },
        v: { kind: "video", duration: 3, width: 1280, height: 721 } } });
      for (const i of order) {
        const out = path.join(dir, `${order.join("")}-${i}.png`);
        await ask({ op: "frame", check: true, time: times[i], out, assets: { v: videoFrames[i] } });
        frames[i] = await readFile(out);
      }
      return frames;
    } finally {
      child.stdin.end();
      await once(child, "exit");
    }
  };
  const forward = await pass([0, 1, 2]);
  const reverse = await pass([2, 1, 0]);
  for (const i of [0, 1, 2]) assert(forward[i].equals(reverse[i]), `frame ${i} changed with draw order`);
});

test("a downscaled image frame does not depend on the scales drawn before it", { timeout: 120_000 }, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-image-mips-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const image = path.join(dir, "noise.png");
  await writeFile(image, noisePng(1001, 777));
  const root = process.env.PLASTIC_TEST_SIDECAR ?? fileURLToPath(new URL(".", import.meta.url));
  const render = async (times) => {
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
      await ask({ op: "open", source, width: 64, height: 64,
        assets: { noise: { path: image, width: 1001, height: 777 } } });
      const frames = [];
      for (const [i, time] of times.entries()) {
        const out = path.join(dir, `${times.join("-")}-${i}.png`);
        await ask({ op: "frame", time, out });
        frames.push(await readFile(out));
      }
      return frames;
    } finally {
      child.stdin.end();
      await once(child, "exit");
    }
  };
  // 0.03 needs mip level 5. Drawing level 2 first used to make level 5 a scaled copy of level 2.
  const [alone] = await render([0.03]);
  const [, afterLarger] = await render([0.2, 0.03]);
  assert(alone.equals(afterLarger), "frame changed with the image scales drawn before it");
});
