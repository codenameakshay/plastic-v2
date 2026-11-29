import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { cp, mkdir, mkdtemp, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import test from "node:test";
import { fileURLToPath } from "node:url";

test("draw retry preserves order-dependent pixels", { timeout: 120_000 }, async (t) => {
  const work = await mkdtemp(path.join(tmpdir(), "plastic-draw-order-"));
  const renderer = fileURLToPath(new URL("../../tools/code-render/", import.meta.url));
  const sidecar = path.join(work, "tools", "code-render");
  const marker = path.join(work, "force-timeout");
  let child;
  let exited;
  let proved = false;
  const stop = () => child.kill("SIGINT");
  try {
    await mkdir(sidecar, { recursive: true });
    await Promise.all([
      cp(path.resolve(renderer, "../../tools/format-ids.mjs"), path.join(work, "tools/format-ids.mjs")),
      ...["render.mjs", "capture.mjs", "lint.mjs", "runtime"].map((name) =>
        cp(path.join(renderer, name), path.join(sidecar, name), { recursive: true })),
      symlink(path.join(renderer, "node_modules"), path.join(sidecar, "node_modules"), "dir"),
      symlink(path.resolve(renderer, "../../assets"), path.join(work, "assets"), "dir"),
    ]);
    const capture = path.join(sidecar, "capture.mjs");
    const code = await readFile(capture, "utf8");
    const start = 'export async function captureWithin(operation, timeout, message = "preview screenshot timed out") {';
    assert(code.includes(start), "update the fault injection for captureWithin");
    // Expire exactly one real deadline. Leave the full retry budget for
    // Chromium startup, replay and capture even under load.
    await writeFile(capture, 'import { existsSync as markerExists, unlinkSync as disarmMarker } from "node:fs";\n' + code.replace(start, `${start}
      if (message.startsWith("code draw check timed out") && markerExists(${JSON.stringify(marker)})) {
        disarmMarker(${JSON.stringify(marker)});
        operation.catch(() => {});
        operation = new Promise(() => {});
        timeout = 5;
      }
    `));
    child = spawn(process.execPath, [path.join(sidecar, "render.mjs"), "--draw-check"], {
      env: { ...process.env, TMPDIR: work, PLASTIC_DRAW_CHECK_MAX_SECS: "60" },
      stdio: ["pipe", "pipe", "inherit"],
    });
    t.signal.addEventListener("abort", stop, { once: true });
    exited = once(child, "exit");
    const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
    async function reply() {
      const line = await lines.next();
      assert(!line.done, "renderer exited before replying");
      const result = JSON.parse(line.value);
      assert.equal(result.ok, true, result.error);
      return result;
    }
    async function ask(request) {
      child.stdin.write(JSON.stringify({ ...request, check: true }) + "\n");
      return reply();
    }
    assert.equal((await reply()).ready, true);
    const source = `
      import { MathUtils } from "three";
      export default ({ time }) => {
        const color = "#" + Math.floor(MathUtils.seededRandom(undefined) * 0xffffff)
          .toString(16).padStart(6, "0");
        return <div data-time={time} style={{width:32,height:24,background:color}} />;
      };
    `;
    const open = { op: "open", source, width: 32, height: 24 };
    await ask(open);
    await ask({ op: "frame", time: 1, out: path.join(work, "first.png") });
    async function retry(name) {
      await writeFile(marker, "");
      const out = path.join(work, name);
      assert.equal((await ask({ op: "frame", time: 2, out })).retries, 1);
      return readFile(out);
    }
    const forward = await retry("forward.png");
    await ask(open);
    const reverse = await retry("reverse.png");
    assert(!forward.equals(reverse), "a fresh page without replay hides order-dependent pixels");
    proved = true;
  } finally {
    try {
      if (child) {
        child.stdin.end();
        const bound = setTimeout(stop, 5_000);
        try {
          const result = await exited;
          if (proved) assert.deepEqual(result, [0, null]);
        } finally {
          clearTimeout(bound);
          t.signal.removeEventListener("abort", stop);
        }
      }
    } finally {
      await rm(work, { recursive: true, force: true });
    }
  }
});
