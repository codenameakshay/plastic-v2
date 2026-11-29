import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const width = 24, height = 16;
const pixel = (x) => `<div style={{position:'absolute', left:${x}, top:0, width:1, height:1, background:'#ff0000'}} />`;
const animated = `export default ({time}) => ${pixel("Math.round(time * 60)")}`;
const hold = `export default ({time}) => ${pixel("Math.min(3, Math.round(time * 60))")}`;
const opaqueTime = `export default (input) => ${pixel("Math.min(3, Math.round(input['ti' + 'me'] * 60))")}`;
const unsupportedStyle = `export default ({time}) => <div style={{
  position:'absolute', left: Math.min(3, Math.round(time * 60)), width:1, height:1,
  background:'#ff0000', ['trans' + 'ition']:'none'
}} />`;
const runtimeTypeScript = `export default ({time}) => {
  enum Clock { Sample = Math.round(time * 60) }
  return ${pixel("Math.min(3, Math.round(time * 60))")};
}`;

test("p5_only_reuses_exact_inert_holds", { timeout: 120_000 }, async () => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-p5-duplicates-"));
  let next = 0;
  const capture = async (disable, sources) => {
    const child = spawn(process.execPath, [fileURLToPath(new URL("render.mjs", import.meta.url))], {
      stdio: ["pipe", "pipe", "inherit"],
      env: { ...process.env, TMPDIR: dir, PLASTIC_CODE_SKIP_DUPLICATES: disable ? "0" : "1" },
    });
    const exited = once(child, "exit");
    const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
    async function readReply() {
      const line = await lines.next();
      assert(!line.done, "renderer exited before replying");
      const reply = JSON.parse(line.value);
      assert.equal(reply.ok, true, reply.error);
      return reply;
    }
    async function ask(req) {
      child.stdin.write(JSON.stringify(req) + "\n");
      return readReply();
    }
    try {
      assert.equal((await readReply()).ready, true);
      const runs = [];
      for (const [source, frames] of sources) {
        await ask({ op: "open", source, width, height });
        const images = [];
        for (const frame of frames) {
          const out = path.join(dir, `${next++}.fast.png`);
          const reply = await ask({ op: "frame", time: frame / 60, out });
          images.push({ out, bytes: await readFile(out), reused: reply.reused });
        }
        runs.push(images);
      }
      return runs;
    } finally {
      child.stdin.end();
      assert.deepEqual(await exited, [0, null]);
    }
  };
  try {
    // Include out-of-order requests and an identical first tree after reopening.
    const frames = [0, 1, 2, 3, 4, 5, 2, 7, 6];
    const sources = [[animated, frames], [hold, frames], [hold, [6, 7]],
      [opaqueTime, frames], [unsupportedStyle, frames], [runtimeTypeScript, frames]];
    const reference = await capture(true, sources);
    const optimized = await capture(false, sources);
    const never = frames.map(() => false);
    assert.deepEqual(optimized.map((run) => run.map(({ reused }) => reused)),
      [never, [false, false, false, false, true, true, false, false, true], [false, true], never, never, never]);
    for (const [run, images] of optimized.entries()) {
      for (const [i, { bytes }] of images.entries()) {
        assert.equal(reference[run][i].reused, false);
        assert(bytes.equals(reference[run][i].bytes), `PNG bytes changed in run ${run}, frame ${i}`);
      }
    }
    for (const [i, { out }] of optimized[0].entries()) {
      const pixels = execFileSync("ffmpeg", ["-nostdin", "-v", "error", "-threads", "1", "-i", out,
        "-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "-"], { timeout: 30_000 });
      const expected = Buffer.alloc(width * height * 4);
      expected.set([255, 0, 0, 255], frames[i] * 4);
      assert.deepEqual(pixels, expected, `animation did not move exactly one red pixel to x=${frames[i]}`);
    }
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
