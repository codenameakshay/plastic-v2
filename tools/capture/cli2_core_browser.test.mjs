import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import * as capture from "../code-render/browser.mjs";
import * as render from "../code-render/capture.mjs";

test("capture prefers installed apps without replacing the pinned render browser", async () => {
  const home = await mkdtemp(path.join(os.tmpdir(), "cli2-core-browser-"));
  try {
    const env = { HOME: home, PLAYWRIGHT_BROWSERS_PATH: path.join(home, "cache") };
    const apps = path.join(home, "Applications");
    const managed = render.browserSelection(env, []).path;
    const chrome = path.join(apps, "Google Chrome.app", "Contents", "MacOS", "Google Chrome");
    const executable = async (file) => {
      await mkdir(path.dirname(file), { recursive: true });
      await writeFile(file, "#!/bin/sh\nexit 99\n", { mode: 0o700 });
    };
    await executable(managed);
    await executable(chrome);
    const mustNotInstall = () => assert.fail("browser already available");
    const options = { env, appDirs: [apps], install: mustNotInstall };
    assert.equal(capture.browserSelection(env, options.appDirs).path, chrome);
    assert.equal(capture.resolveBrowser(options).path, chrome);
    assert.equal(render.resolveBrowser(options).path, managed);
    const reported = (flag) => execFileSync(process.execPath, [
      fileURLToPath(new URL("../code-render/browser.mjs", import.meta.url)), flag,
    ], { env: { ...env, PLASTIC_LIBRARY: path.join(home, "library") }, encoding: "utf8" }).trim();
    assert.equal(reported("--resolve"), managed);
    assert.equal(JSON.parse(reported("--probe")).source, "installed");

    const lock = path.join(env.PLAYWRIGHT_BROWSERS_PATH, ".plastic-headless-shell-1255.lock");
    await writeFile(lock, "");
    assert.equal(capture.resolveBrowser(options).path, chrome);
    assert.equal(render.browserSelection(env, options.appDirs).present, false);
    await rm(lock);
    assert.equal(capture.resolveBrowser({ ...options, appDirs: [] }).path, managed);

    const override = path.join(home, "my chromium");
    await executable(override);
    options.env = { ...env, PLASTIC_CHROME: override };
    assert.equal(capture.resolveBrowser(options).path, override);
    assert.equal(render.resolveBrowser(options).path, override);
  } finally {
    await rm(home, { recursive: true, force: true });
  }
});
