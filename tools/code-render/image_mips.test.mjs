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
