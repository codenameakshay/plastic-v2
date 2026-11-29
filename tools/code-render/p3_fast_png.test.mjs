import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const source = `export default ({ time }) => <div style={{ width: 256, height: 192, position: "relative" }}>
  <div style={{ position: "absolute", width: 20, height: 20, background: "#f40836" }} />
  <div style={{ position: "absolute", left: 31, top: 28, width: 143, height: 90, borderRadius: 14,
    opacity: 0.67, transform: \`translateX(\${time * 30}px) rotate(\${-4 + time * 10}deg)\`,
    boxShadow: "0 8px 17px rgba(20,90,255,0.52)", background: "radial-gradient(#0855f4, transparent)" }}>
    <span style={{ fontSize: 32, fontWeight: 700, color: "#f2ef5b" }}>Frame</span>
  </div>
</div>`;

test("p3_fast_png_preserves_straight_rgba_across_frame_history", { timeout: 120_000 }, async () => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-p3-png-"));
  try {
    const readFrames = async (suffix, times) => {
      const child = spawn(process.execPath, [fileURLToPath(new URL("render.mjs", import.meta.url))], {
        stdio: ["pipe", "pipe", "inherit"],
        env: { ...process.env, TMPDIR: dir },
      });
      const exited = once(child, "exit");
      const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
      async function reply() {
        const line = await lines.next();
        assert(!line.done, "renderer exited before replying");
        const result = JSON.parse(line.value);
        assert.equal(result.ok, true, result.error);
        return result;
      }
      async function ask(request) {
        child.stdin.write(JSON.stringify(request) + "\n");
        await reply();
      }
      try {
        assert.equal((await reply()).ready, true);
        await ask({ op: "open", source, width: 256, height: 192 });
        const result = [];
        for (const [i, time] of times.entries()) {
          const out = path.join(dir, `${i}${suffix}`);
          await ask({ op: "frame", time, out });
          const rgba = execFileSync("ffmpeg", ["-nostdin", "-v", "error", "-threads", "1", "-i", out,
            "-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "-"], { timeout: 30_000 });
          assert.equal(rgba.length, 256 * 192 * 4);
          assert.deepEqual([...rgba.subarray(0, 4)], [244, 8, 54, 255]);
          assert.equal(rgba.at(-1), 0, "the frame must retain its transparent background");
          result.push(rgba);
        }
        return result;
      } finally {
        child.stdin.end();
        assert.deepEqual(await exited, [0, null]);
      }
    };
    const reference = await readFrames(".png", [0.05, 0.3, 0.8]);
    const fast = await readFrames(".fast.png", [0.15, 0.8, 0.3, 0.05]);
    assert(!reference[1].equals(reference[2]), "different times must produce different frames");
    for (const [frame, expected] of fast.slice(1).entries()) {
      assert(expected.equals(reference[2 - frame]), `decoded RGBA mismatch at fast frame ${frame + 1}`);
    }
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
