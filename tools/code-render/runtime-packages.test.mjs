import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { LEGACY_SCOPE } from "../format-ids.mjs";

const directory = path.dirname(fileURLToPath(import.meta.url));

function centerPixel(file, mode) {
  const decoded = spawnSync("ffmpeg", ["-nostdin", "-v", "error", "-i", file,
    "-f", "rawvideo", "-pix_fmt", "rgba", "-frames:v", "1", "pipe:1"]);
  assert.equal(decoded.status, 0, decoded.stderr.toString());
  const size = mode === "preview" ? 16 : 32;
  assert.equal(decoded.stdout.length, size * size * 4);
  return [...decoded.stdout.subarray((size / 2 * size + size / 2) * 4, (size / 2 * size + size / 2) * 4 + 4)];
}

async function verify(mode, t) {
  const work = await mkdtemp(path.join(tmpdir(), "plastic-runtime-packages-"));
  t.after(() => rm(work, { recursive: true, force: true }));
  const child = spawn(process.execPath, [path.join(directory, `${mode}.mjs`)], {
    stdio: ["pipe", "pipe", "inherit"],
  });
  const exited = once(child, "exit");
  t.signal.addEventListener("abort", () => child.kill("SIGINT"), { once: true });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  async function reply() {
    const line = await lines.next();
    assert(!line.done, `${mode} renderer exited without replying`);
    return JSON.parse(line.value);
  }
  async function ask(request) {
    child.stdin.write(JSON.stringify(request) + "\n");
    const result = await reply();
    assert.equal(result.ok, true, result.error ?? JSON.stringify(result));
  }

  try {
    assert.deepEqual(await reply(), { ok: true, ready: true });
    const frames = new Map();
    for (const scope of ["@plastic", LEGACY_SCOPE]) {
      for (const [name, source] of [
        ["p5", `import { Sketch } from "${scope}/p5";
          export default function Graphic({ time }) {
            return <Sketch draw={(p) => { p.background(15); p.fill(220); p.circle(12 + time * 8, 16, 8); }}/>;
          }`],
        ["lottie", `import { Lottie } from "${scope}/lottie";
          export default function Graphic({ time }) {
            const position = { a: 0, k: [16, 16, 0] };
            const layer = { ty: 1, ind: 1, nm: "red", sw: 12, sh: 12, sc: "#ff0000", ip: 0, op: 30, st: 0, sr: 1,
              ks: { o: { a: 0, k: 100 }, r: { a: 0, k: 0 }, p: position, a: { a: 0, k: [6, 6, 0] }, s: { a: 0, k: [100, 100, 100] } } };
            return <Lottie time={time} animationData={{ v: "5.7.0", fr: 30, ip: 0, op: 30, w: 32, h: 32, assets: [], layers: [layer] }}/>;
          }`],
      ]) {
        const previewKey = `${scope}-${name}`;
        await ask({ op: "open", source, width: 32, height: 32, previewKey });
        const out = path.join(work, `${previewKey.replaceAll("/", "-")}.png`);
        await ask({ op: "frame", time: 0.5, out });
        assert.equal((await readFile(out)).subarray(0, 8).toString("hex"), "89504e470d0a1a0a");
        const pixel = centerPixel(out, mode);
        assert.deepEqual(pixel, name === "p5" ? [220, 220, 220, 255] : [255, 0, 0, 255], `${mode} ${scope}/${name}`);
        const prior = frames.get(name);
        if (prior) assert.deepEqual(await readFile(out), prior, `${mode} ${scope}/${name} changed pixels`);
        else frames.set(name, await readFile(out));
      }
    }
  } finally {
    child.stdin.end();
    assert.deepEqual(await exited, [0, null]);
  }
}

for (const mode of ["render", "preview"]) {
  test(`${mode} resolves and draws new and legacy Lottie/p5 imports`, { timeout: 180_000 }, async (t) => {
    await verify(mode, t);
  });
}
