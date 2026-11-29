import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { writeFileSync } from "node:fs";
import { copyFile, mkdir, mkdtemp, readFile, realpath, rm, symlink, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import { promisify } from "node:util";
import { browserSelection } from "../code-render/capture.mjs";

const run = promisify(execFile);

test("capture uses its bundled browser after the managed download fails", async () => {
  const engine = browserSelection();
  assert.equal(engine.present, true, "install Chromium or set PLASTIC_CHROME for this proof");
  const root = await realpath(await mkdtemp(path.join(os.tmpdir(), "r5-cli-browser-")));
  const attempt = path.join(root, "download-attempted");
  let downloads = 0;
  const server = createServer((request, response) => {
    if (request.url === "/page") {
      response.writeHead(200, { "Content-Type": "text/html" });
      response.end("<title>Browser fallback proof</title><body style='background:red'>Offline shell</body>");
    } else {
      if (request.url.endsWith(".zip")) {
        downloads++;
        writeFileSync(attempt, "");
      }
      response.writeHead(503).end();
    }
  });
  try {
    await new Promise((resolve, reject) => {
      server.once("error", reject);
      server.listen(0, "127.0.0.1", resolve);
    });
    const base = "http://127.0.0.1:" + server.address().port;
    const renderer = path.join(root, "tools/code-render");
    const playwright = path.join(renderer, "node_modules/playwright-core");
    const capture = path.join(root, "tools/capture");
    await mkdir(playwright, { recursive: true });
    await mkdir(capture);
    for (const name of ["package.json", "browsers.json", "cli.js", "index.js"]) {
      await symlink(fileURLToPath(new URL("../code-render/node_modules/playwright-core/" + name, import.meta.url)),
        path.join(playwright, name));
    }
    for (const name of ["browser.mjs", "capture.mjs"]) {
      await copyFile(new URL("../code-render/" + name, import.meta.url), path.join(renderer, name));
    }
    await copyFile(new URL("./capture.mjs", import.meta.url), path.join(capture, "capture.mjs"));

    const render = await import(pathToFileURL(path.join(renderer, "capture.mjs")));
    const bundle = render.browserSelection({ PLAYWRIGHT_BROWSERS_PATH: "0" }, []).path;
    await mkdir(path.dirname(bundle), { recursive: true });
    await writeFile(bundle, '#!/bin/sh\nset -euo pipefail\ntest -f "$R5_BROWSER_ATTEMPT"\nprintf "launched\\n" >> "$R5_BROWSER_LOG"\nexec "$R5_BROWSER_ENGINE" "$@"\n',
      { mode: 0o700 });

    // Keep the production search order. Hide system browsers only in this child.
    const preload = path.join(root, "no-system-browsers.mjs");
    await writeFile(preload, 'import fs from "node:fs";\nimport { syncBuiltinESMExports } from "node:module";\n'
      + 'const original = fs.accessSync;\n'
      + 'fs.accessSync = (file, mode) => {\n'
      + '  if (typeof file === "string" && file.startsWith("/Applications/")) throw new Error("hidden in fixture");\n'
      + '  return original(file, mode);\n};\n'
      + 'syncBuiltinESMExports();\n');
    const env = {
      HOME: root, TMPDIR: root, PLASTIC_LIBRARY: path.join(root, "library"), PLASTIC_HOME: root,
      PATH: process.env.PATH, NO_PROXY: "127.0.0.1",
      PLAYWRIGHT_DOWNLOAD_HOST: base, PLAYWRIGHT_BROWSERS_PATH: path.join(root, "managed"),
      PLAYWRIGHT_DOWNLOAD_CONNECTION_TIMEOUT: "1000",
      NODE_OPTIONS: "--import=" + pathToFileURL(preload).href,
      R5_BROWSER_ENGINE: engine.path, R5_BROWSER_LOG: path.join(root, "launches"), R5_BROWSER_ATTEMPT: attempt,
    };
    const probe = await run(process.execPath, [path.join(renderer, "browser.mjs"), "--probe"], { env });
    const reported = JSON.parse(probe.stdout);
    assert.equal(reported.path, bundle);
    assert.equal(reported.source, "bundled");
    assert.equal(downloads, 0);

    const captureBrowser = await import(pathToFileURL(path.join(renderer, "browser.mjs")));
    const invalidCache = path.join(root, "not-a-directory");
    await writeFile(invalidCache, "");
    assert.throws(() => captureBrowser.resolveBrowser({
      env: { ...env, PLAYWRIGHT_BROWSERS_PATH: invalidCache }, appDirs: [],
      install: () => assert.fail("cannot download into an invalid cache"),
    }), /Could not install chromium-headless-shell revision 1255/);

    const image = path.join(root, "fallback.png");
    const result = await run(process.env.R5_PLASTIC_BINARY, [
      "capture", base + "/page", "--width", "160", "--height", "120", "--scale", "1", "--out", image, "--json",
    ], { env, cwd: root, timeout: 150_000 });
    const report = JSON.parse(result.stdout);
    assert.deepEqual([report.title, report.status, report.width, report.height],
      ["Browser fallback proof", 200, 160, 120]);
    assert.ok(downloads > 0, "must try the managed download before falling back");
    assert.equal(await readFile(env.R5_BROWSER_LOG, "utf8"), "launched\n");
    const png = await readFile(image);
    assert.equal(png.subarray(0, 8).toString("hex"), "89504e470d0a1a0a");
    assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [160, 120]);
    assert.throws(() => render.resolveBrowser({ env, appDirs: [], install() { throw new Error("offline"); } }),
      /Could not install chromium-headless-shell revision 1255/);
  } finally {
    if (server.listening) await new Promise((resolve) => server.close(resolve));
    await rm(root, { recursive: true, force: true });
  }
});
