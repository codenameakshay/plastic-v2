import test from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { browserSelection, resolveBrowser } from "../code-render/browser.mjs";

const run = promisify(execFile);

function executable(file) {
  mkdirSync(path.dirname(file), { recursive: true });
  writeFileSync(file, "fixture", { mode: 0o700 });
}

test("browser discovery is read-only and first use installs and reuses revision 1255", async () => {
  const home = await mkdtemp(path.join(os.tmpdir(), "plastic-browser-proof-"));
  try {
    const env = { HOME: home };
    const missing = browserSelection(env, []);
    assert.equal(missing.revision, "1255");
    assert.equal(missing.present, false);
    await assert.rejects(readFile(missing.path), { code: "ENOENT" });
    let installs = 0;
    const install = (cache, receivedEnv) => {
      assert.equal(cache, missing.cache);
      assert.equal(receivedEnv, env);
      installs++;
      executable(missing.path);
    };
    assert.throws(() => resolveBrowser({ env, appDirs: [], install: () => {} }), /installer did not create/);
    const first = resolveBrowser({ env, appDirs: [], install });
    assert.equal(first.path, missing.path);
    assert.equal(first.source, "managed");
    assert.deepEqual(resolveBrowser({ env, appDirs: [], install }), first);
    assert.equal(installs, 1);

    const appDir = path.join(home, "Applications");
    const brave = path.join(appDir, "Brave Browser.app/Contents/MacOS/Brave Browser");
    executable(brave);
    assert.deepEqual(resolveBrowser({ env, appDirs: [appDir], install }), {
      source: "installed", path: brave, present: true, revision: null,
    });
    assert.deepEqual(resolveBrowser({ env, appDirs: [], install }), first);
    assert.equal(installs, 1);
    assert.throws(() => resolveBrowser({ env: { ...env, PLASTIC_CHROME: path.join(home, "bad") },
      appDirs: [appDir], install }), /PLASTIC_CHROME is not executable/);
  } finally {
    await rm(home, { recursive: true, force: true });
  }
});

test("concurrent resolvers wait for one complete browser install", async () => {
  const home = await mkdtemp(path.join(os.tmpdir(), "plastic-browser-race-"));
  const cache = path.join(home, "browser cache");
  const resolver = new URL("../code-render/browser.mjs", import.meta.url).href;
  const child = `
    import { appendFileSync, existsSync, mkdirSync, writeFileSync } from "node:fs";
    import path from "node:path";
    import { browserSelection, resolveBrowser } from ${JSON.stringify(resolver)};
    const [home, cache, role] = process.argv.slice(1);
    const env = { HOME: home, PLAYWRIGHT_BROWSERS_PATH: cache };
    const file = (name) => path.join(home, name);
    const wait = new Int32Array(new SharedArrayBuffer(4));
    const until = (name) => {
      const deadline = Date.now() + 5000;
      while (!existsSync(file(name))) {
        if (Date.now() > deadline) throw new Error("timed out waiting for " + name);
        Atomics.wait(wait, 0, 0, 20);
      }
    };
    const selected = browserSelection(env, []);
    if (role === "early") {
      until("started");
      writeFileSync(file("early-ready"), "");
    }
    if (role === "late") {
      until("extracted");
      writeFileSync(file("late-ready"), "");
    }
    const result = resolveBrowser({ env, appDirs: [], install() {
      appendFileSync(file("installs"), role + "\\n");
      if (role !== "first") throw new Error("duplicate installation");
      writeFileSync(file("started"), "");
      until("early-ready");
      Atomics.wait(wait, 0, 0, 200);
      mkdirSync(path.dirname(selected.path), { recursive: true });
      writeFileSync(selected.path, "extracting", { mode: 0o700 });
      writeFileSync(file("extracted"), "");
      until("late-ready");
      Atomics.wait(wait, 0, 0, 200);
      writeFileSync(selected.path, "complete");
      writeFileSync(file("complete"), "");
    } });
    if (!existsSync(file("complete"))) throw new Error("resolved an incomplete installation");
    console.log(result.path);
  `;
  try {
    const results = await Promise.allSettled(["first", "early", "late"].map((role) =>
      run(process.execPath, ["--input-type=module", "-e", child, home, cache, role], { timeout: 10_000 })));
    const browser = browserSelection({ HOME: home, PLAYWRIGHT_BROWSERS_PATH: cache }, []).path;
    assert.equal(await readFile(path.join(home, "installs"), "utf8"), "first\n");
    for (const result of results) {
      if (result.status === "rejected") throw result.reason;
      assert.equal(result.value.stdout.trim(), browser);
    }
    assert.equal(await readFile(browser, "utf8"), "complete");
  } finally {
    await rm(home, { recursive: true, force: true });
  }
});

test("browser installation reports an offline failure with a recovery step", { timeout: 145_000 }, async () => {
  const home = await mkdtemp(path.join(os.tmpdir(), "plastic-browser-offline-"));
  // Reserve a loopback address without opening a connection to an external host.
  const server = createServer((_, res) => { res.destroy(); });
  try {
    await new Promise((resolve, reject) => {
      server.once("error", reject);
      server.listen(0, "127.0.0.1", resolve);
    });
    const offline = `http://127.0.0.1:${server.address().port}`;
    const env = { HOME: home, PLASTIC_LIBRARY: path.join(home, "library"), NO_PROXY: "127.0.0.1", PLAYWRIGHT_DOWNLOAD_HOST: offline,
      PLAYWRIGHT_DOWNLOAD_CONNECTION_TIMEOUT: "500" };
    const resolver = new URL("../code-render/browser.mjs", import.meta.url).href;
    await assert.rejects(run(process.execPath, ["--input-type=module", "-e",
      `import { resolveBrowser } from ${JSON.stringify(resolver)}; resolveBrowser({ appDirs: [] });`,
    ], { env, timeout: 135_000 }), (error) => {
      assert.equal(error.code, 1);
      assert.match(error.stderr, /Could not install chromium-headless-shell revision 1255/);
      assert.match(error.stderr, /socket hang up|ECONNRESET/);
      assert.match(error.stderr, /set PLASTIC_CHROME and retry/);
      return true;
    });
    assert.equal(browserSelection(env, []).present, false);
  } finally {
    await new Promise((resolve) => server.close(resolve));
    await rm(home, { recursive: true, force: true });
  }
});

test("full-page capture stitches more than 120 short viewport tiles", { timeout: 285_000 }, async () => {
  const dir = await mkdtemp(path.join(os.tmpdir(), "plastic-short-viewport-"));
  const server = createServer((req, res) => {
    res.setHeader("Content-Type", "text/html");
    if (req.url === "/missing-paint") {
      res.end(`<!doctype html><body style="margin:0;height:96px;background:#f00">
        <div id="reveal" style="position:absolute;top:80px;width:32px;height:8px"></div>
        <script>
          requestAnimationFrame = () => 0;
          addEventListener("scroll", () => { if (scrollY >= 64) reveal.style.background = "#0f0"; });
        </script>`);
      return;
    }
    res.end(`<!doctype html><style>
      body { margin:0;height:1952px;background:#f00 }
      footer { position:fixed;bottom:0;height:3px;width:100%;background:#00f }
      #reveal { position:absolute;top:1708px;height:8px;width:100%;background:#0f0;opacity:0 }
      </style><div id="reveal"></div><footer></footer><script>
      addEventListener("scroll", () => { if (scrollY >= 1696) reveal.style.opacity = 1; });
      </script>`);
  });
  try {
    await new Promise((resolve, reject) => {
      server.once("error", reject);
      server.listen(0, "127.0.0.1", resolve);
    });
    const script = fileURLToPath(new URL("capture.mjs", import.meta.url));
    const out = path.join(dir, "short.png");
    const { stdout } = await run(process.execPath, [script, `http://127.0.0.1:${server.address().port}`,
      out, "--width", "32", "--height", "16", "--scale", "1", "--full-page"], { timeout: 265_000 });
    assert.equal(JSON.parse(stdout).height, 1952);
    const { stdout: pixels } = await run("ffmpeg", [
      "-nostdin", "-v", "error", "-i", out, "-pix_fmt", "rgb24", "-f", "rawvideo", "-",
    ], { encoding: "buffer" });
    assert.equal(pixels.length, 32 * 1952 * 3);
    const pixel = (y) => [...pixels.subarray(y * 32 * 3, y * 32 * 3 + 3)];
    assert.deepEqual(pixel(13), [255, 0, 0]);
    assert.deepEqual(pixel(1712), [0, 255, 0]);
    assert.deepEqual(pixel(1951), [0, 0, 255]);

    const noPaint = path.join(dir, "missing-paint.png");
    const result = await run(process.execPath, [script, `http://127.0.0.1:${server.address().port}/missing-paint`,
      noPaint, "--width", "32", "--height", "32", "--scale", "1", "--full-page"], { timeout: 20_000 });
    assert.equal(JSON.parse(result.stdout).height, 96);
    const { stdout: noPaintPixels } = await run("ffmpeg", [
      "-nostdin", "-v", "error", "-i", noPaint, "-pix_fmt", "rgb24", "-f", "rawvideo", "-",
    ], { encoding: "buffer" });
    assert.deepEqual([...noPaintPixels.subarray(82 * 32 * 3, 82 * 32 * 3 + 3)], [0, 255, 0]);
  } finally {
    await new Promise((resolve) => server.close(resolve));
    await rm(dir, { recursive: true, force: true });
  }
});
