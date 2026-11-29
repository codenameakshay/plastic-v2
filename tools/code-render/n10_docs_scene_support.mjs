import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

export const width = 320, height = 180;
const exec = promisify(execFile);

export function edit(source, old, replacement) {
  assert(source.includes(old), `Missing comparison control: ${old}`);
  return source.replace(old, replacement);
}

export async function renderer(t, work) {
  const chrome = process.env.PLASTIC_CHROME;
  assert(chrome?.endsWith("/chrome-headless-shell"), "Set PLASTIC_CHROME to the pinned headless shell");
  const dir = await mkdtemp(join(tmpdir(), "docs-scenes-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  await mkdir(join(dir, "home"));
  await mkdir(join(dir, "library"));
  const env = { ...process.env, HOME: join(dir, "home"), PLASTIC_LIBRARY: join(dir, "library"), TMPDIR: dir };
  const worker = spawn(process.execPath, [fileURLToPath(new URL("render.mjs", import.meta.url))], {
    env, stdio: ["pipe", "pipe", "inherit"],
  });
  const closed = once(worker, "close");
  t.signal.addEventListener("abort", () => worker.kill("SIGINT"), { once: true });
  const lines = createInterface({ input: worker.stdout })[Symbol.asyncIterator]();
  async function reply() {
    const line = await lines.next();
    assert(!line.done, "code renderer exited before replying");
    const result = JSON.parse(line.value);
    assert(result.ok, result.error ?? line.value);
    return result;
  }
  let index = 0;
  try {
    assert((await reply()).ready);
    async function open(source) {
      worker.stdin.write(JSON.stringify({ op: "open", source, width, height }) + "\n");
      await reply();
    }
    async function frameAt(time) {
      const out = join(dir, `scene-${index++}.png`);
      worker.stdin.write(JSON.stringify({ op: "frame", time, out }) + "\n");
      await reply();
      return out;
    }
    async function draw(source, times, repeatable = false) {
      await open(source);
      const paths = [];
      for (const time of times) paths.push(await frameAt(time));
      if (repeatable) {
        const first = await readFile(paths[0]);
        assert((await readFile(await frameAt(times[0]))).equals(first),
          "the first PNG must be byte-identical after seeking backwards");
        await open(source);
        assert((await readFile(await frameAt(times[0]))).equals(first),
          "the first PNG must be byte-identical after reopening the scene");
      }
      const frames = [];
      for (const out of paths) {
        const { stdout } = await exec("ffmpeg", ["-nostdin", "-v", "error", "-i", out, "-frames:v", "1",
          "-threads", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1"], { env, encoding: "buffer" });
        assert.equal(stdout.length, width * height * 3);
        frames.push(stdout);
      }
      return frames;
    }
    await work(
      (source, ...times) => draw(source, times.length ? times : [0]),
      (source, ...times) => draw(source, times.length ? times : [0, 2.5, 5], true),
    );
  } finally {
    worker.stdin.end();
    assert.deepEqual(await closed, [0, null]);
  }
}

export const luma = ([r, g, b]) => 0.21 * r + 0.72 * g + 0.07 * b;
const spread = (a, b) => Math.max(...a.map((c, i) => Math.abs(c - b[i])));
export const full = [0, 0, width, height];
export function count(a, b, rect, matches) {
  let n = 0;
  const [left, top, right, bottom] = rect;
  for (let y = top; y < bottom; ++y) for (let x = left; x < right; ++x) {
    const i = 3 * (x + width * y);
    if (matches(a.subarray(i, i + 3), b.subarray(i, i + 3))) ++n;
  }
  return n;
}

export function changed(a, b, rect, threshold = 16) {
  return count(a, b, rect, (p, q) => spread(p, q) > threshold);
}

export function more(actual, minimum, subject) {
  assert(actual > minimum, `${subject}: expected >${minimum} pixels, got ${actual}`);
}
