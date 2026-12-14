import { test } from "node:test";
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { spawn } from "node:child_process";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("capture.mjs", import.meta.url));

function runCapture(args, env = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(process.execPath, [script, ...args], {
      stdio: ["ignore", "pipe", "pipe"],
      env: { ...process.env, ...env },
    });
    let stdout = "";
    let stderr = "";
    let stdoutAt = null;
    child.stdout.on("data", (chunk) => {
      stdout += chunk;
      if (stdoutAt === null && stdout.includes("\n")) stdoutAt = Date.now();
    });
    child.stderr.on("data", (chunk) => { stderr += chunk; });
    child.on("error", reject);
    child.on("exit", (code, signal) => {
      resolve({ code, signal, stdout, stderr, lingerMs: stdoutAt === null ? null : Date.now() - stdoutAt });
    });
  });
}

async function withServer(handler, body) {
  const dir = await mkdtemp(path.join(os.tmpdir(), "plastic-capture-wd-"));
  const server = createServer(handler);
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  try {
    await body(`http://127.0.0.1:${server.address().port}`, dir);
  } finally {
    server.closeAllConnections?.();
    await new Promise((r) => server.close(r));
    await rm(dir, { recursive: true, force: true });
  }
}

test("capture succeeds without unhandled rejection when settle times out", { timeout: 60_000 }, async () => {
  await withServer((req, res) => {
    res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
    res.end('<!doctype html><title>hung settle</title><script>window.setTimeout = () => 0;</script><body style="margin:0;background:red">hi</body>');
  }, async (url, dir) => {
    const out = path.join(dir, "hung.png");
    const res = await runCapture([url, out, "--width", "96", "--height", "80", "--scale", "1"]);
    assert.equal(res.code, 0, `expected exit 0, got ${res.code}: ${res.stderr}`);
    const info = JSON.parse(res.stdout);
    const png = await readFile(out);
    assert.equal(info.width, png.readUInt32BE(16));
    assert.equal(info.height, png.readUInt32BE(20));
  });
});

test("capture exits promptly instead of waiting for settle's fallback timer", { timeout: 60_000 }, async () => {
  await withServer((req, res) => {
    res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
    res.end('<!doctype html><body style="margin:0;background:white">fast</body>');
  }, async (url, dir) => {
    const out = path.join(dir, "fast.png");
    const res = await runCapture([url, out, "--width", "96", "--height", "80", "--scale", "1"]);
    assert.equal(res.code, 0, res.stderr);
    assert.ok(res.lingerMs !== null && res.lingerMs < 2500, `process lingered ${res.lingerMs}ms after output`);
  });
});

test("invalid --wait does not trip the watchdog immediately", { timeout: 60_000 }, async () => {
  await withServer((req, res) => {
    res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
    res.end('<!doctype html><body style="margin:0;background:white">ok</body>');
  }, async (url, dir) => {
    const out = path.join(dir, "badwait.png");
    const res = await runCapture([url, out, "--width", "96", "--height", "80", "--scale", "1", "--wait", "notanumber"]);
    assert.equal(res.code, 0, `expected exit 0, got ${res.code}: ${res.stderr}`);
  });
});

test("watchdog exits with code 3 when a page never responds", { timeout: 30_000 }, async () => {
  await withServer((_req, _res) => {
    // Intentionally never respond so goto hangs until the watchdog fires.
  }, async (url, dir) => {
    const out = path.join(dir, "timeout.png");
    const res = await runCapture([url, out, "--width", "96", "--height", "80", "--scale", "1"], {
      PLASTIC_CAPTURE_TIMEOUT_SECS: "2",
    });
    assert.equal(res.code, 3, `expected exit 3, got ${res.code}: ${res.stderr}`);
    assert.match(res.stderr, /timed out/);
  });
});
