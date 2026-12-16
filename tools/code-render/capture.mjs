import { spawnSync } from "node:child_process";
import { accessSync, closeSync, constants, existsSync, mkdirSync, openSync, readdirSync, readFileSync, statSync, unlinkSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { performance } from "node:perf_hooks";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const REVISION = "1255";
const INSTALL_TIMEOUT = 120_000;
const APP_NAMES = ["Google Chrome", "Chromium", "Microsoft Edge", "Brave Browser", "Dia"];
const here = path.dirname(fileURLToPath(import.meta.url));
const playwright = path.join(here, "node_modules/playwright-core");

function executable(file) {
  if (!file) return false;
  try {
    accessSync(file, constants.X_OK);
    return statSync(file).isFile();
  } catch {
    return false;
  }
}

const installLock = (cache) => path.join(cache, `.plastic-headless-shell-${REVISION}.lock`);

// `discover` (fast export only) also accepts the newest other installed headless-shell revision;
// legacy renders stay pinned to REVISION so they match parity baselines.
export function browserSelection(env = process.env, appDirs, preferInstalled = false, discover = false) {
  const home = path.isAbsolute(env.HOME ?? "") ? env.HOME : null;
  const legacyCache = home && path.join(home, "Library/Caches/ms-playwright");
  const platform = process.platform === "darwin" ? "mac" : "linux";
  const arch = process.arch === "arm64" ? "arm64" : "x64";
  const build = platform === "linux" && arch === "x64" ? "linux64" : `${platform}-${arch}`;
  const relative = path.join(`chromium_headless_shell-${REVISION}`, `chrome-headless-shell-${build}`, "chrome-headless-shell");
  const legacy = legacyCache && path.join(legacyCache, relative);
  const cache = env.PLAYWRIGHT_BROWSERS_PATH === "0" ? path.join(playwright, ".local-browsers")
    : env.PLAYWRIGHT_BROWSERS_PATH ? path.resolve(env.PLAYWRIGHT_BROWSERS_PATH) : legacyCache;
  const managed = cache && path.join(cache, relative);
  const override = env.PLASTIC_CHROME;
  // Older Rust callers pass the default cache path even when it does not exist.
  // Only that missing placeholder means automatic discovery; other overrides are explicit.
  if (override && (override !== legacy || executable(override))) {
    return { path: path.resolve(override), present: executable(override), source: "override", revision: null };
  }
  const pending = { path: managed, present: false, source: "managed", revision: REVISION, cache };
  const discoverInstalledShell = (root) => {
    if (!root) return null;
    try {
      const candidates = [];
      for (const entry of readdirSync(root, { withFileTypes: true })) {
        if (!entry.isDirectory()) continue;
        const m = /^chromium_headless_shell-(\d+)$/.exec(entry.name);
        if (!m) continue;
        const rev = m[1];
        const bin = path.join(root, entry.name, `chrome-headless-shell-${build}`, "chrome-headless-shell");
        if (executable(bin)) candidates.push({ revNum: Number(rev), revision: rev, path: bin });
      }
      candidates.sort((a, b) => b.revNum - a.revNum);
      if (candidates.length > 0) {
        return { path: candidates[0].path, present: true, source: "managed", revision: candidates[0].revision };
      }
    } catch {
      // Cache directory does not exist or is unreadable.
    }
    return null;
  };
  const managedSelection = () => {
    if (cache && existsSync(installLock(cache))) return pending;
    if (executable(managed)) return { path: managed, present: true, source: "managed", revision: REVISION };
    if (!discover) return null;
    const discovered = discoverInstalledShell(cache);
    if (discovered) return discovered;
    if (legacyCache && legacyCache !== cache) {
      const legacyDiscovered = discoverInstalledShell(legacyCache);
      if (legacyDiscovered) return legacyDiscovered;
    }
    return null;
  };
  const pinned = preferInstalled ? null : managedSelection();
  if (pinned) return pinned;
  const dirs = appDirs ?? ["/Applications", home && path.join(home, "Applications")].filter(Boolean);
  for (const name of APP_NAMES) {
    for (const dir of dirs) {
      const file = path.join(dir, `${name}.app`, "Contents/MacOS", name);
      if (executable(file)) return { path: file, present: true, source: "installed", revision: null };
    }
  }
  return (preferInstalled && managedSelection()) || pending;
}

function installShell(cache, env) {
  const manifest = JSON.parse(readFileSync(path.join(playwright, "browsers.json"), "utf8"));
  if (manifest.browsers.find(({ name }) => name === "chromium-headless-shell")?.revision !== REVISION) {
    throw new Error(`Playwright must provide chromium-headless-shell revision ${REVISION}`);
  }
  const child = spawnSync(process.execPath, [path.join(playwright, "cli.js"), "install", "chromium-headless-shell"], {
    env: { ...env, PLAYWRIGHT_BROWSERS_PATH: cache, PLAYWRIGHT_SKIP_BROWSER_GC: "1", CI: "1" },
    encoding: "utf8",
    timeout: INSTALL_TIMEOUT,
    stdio: ["ignore", "pipe", "pipe"],
  });
  if (child.error) throw child.error;
  if (child.status !== 0) throw new Error(child.stderr.trim() || child.stdout.trim() || `installer exited ${child.status}`);
}

function installOnce(selected, env, install, fallback) {
  const { cache, path: binary } = selected;
  mkdirSync(cache, { recursive: true });
  const lock = installLock(cache);
  const deadline = performance.now() + INSTALL_TIMEOUT + 5_000;
  const wait = new Int32Array(new SharedArrayBuffer(4));
  for (;;) {
    try {
      closeSync(openSync(lock, "wx"));
      break;
    } catch (error) {
      if (error.code !== "EEXIST") throw error;
      if (performance.now() >= deadline) {
        throw new Error(`Timed out waiting for ${lock}. If no install is running, remove that lock file and retry`);
      }
      Atomics.wait(wait, 0, 0, 50);
    }
  }
  try {
    // Another process may have installed the browser while we waited.
    if (!executable(binary)) {
      try {
        install(cache, env);
        if (!executable(binary)) throw new Error(`installer did not create ${binary}`);
      } catch (error) {
        const bundled = fallback?.();
        if (bundled) return bundled;
        throw error;
      }
    }
    return { path: binary, present: true, source: "managed", revision: REVISION };
  } finally {
    unlinkSync(lock);
  }
}

export function resolveBrowser({ env = process.env, appDirs, install = installShell, preferInstalled = false, fallback, discover = false } = {}) {
  const selected = browserSelection(env, appDirs, preferInstalled, discover);
  if (selected.present) return selected;
  if (selected.source === "override") {
    throw new Error(`PLASTIC_CHROME is not executable: ${selected.path}. Set it to a Chromium executable or unset it.`);
  }
  if (!selected.cache) throw new Error("Set HOME to an absolute path or set PLASTIC_CHROME to a Chromium executable.");
  try {
    return installOnce(selected, env, install, fallback);
  } catch (error) {
    throw new Error(`Could not install chromium-headless-shell revision ${REVISION}: ${error.message}. Install a local Chromium browser or set PLASTIC_CHROME and retry.`);
  }
}

function timeoutError() {
  return require("playwright-core").errors.TimeoutError;
}

let injectedTimeouts = process.env.NODE_ENV === "test"
  ? Number(process.env.PLASTIC_TEST_CAPTURE_TIMEOUTS ?? 0) : 0;

// Opens the CDP session that captures frames, sized to the frame. Chrome 158 lays a new session's
// captures out at the window's content size, 87 px shorter than the Playwright viewport, so the
// bottom of every frame came out black. Pinning this session's metrics keeps the whole frame.
// The screen fields match Playwright's viewport emulation; without them the page sees an 800x600 screen.
export async function captureSession(page, width, height) {
  const session = await page.context().newCDPSession(page);
  await session.send("Emulation.setDeviceMetricsOverride", {
    width, height, deviceScaleFactor: 1, mobile: false,
    screenWidth: width, screenHeight: height, screenOrientation: { angle: 0, type: "landscapePrimary" },
  });
  return session;
}

export async function captureWithRetry(timeouts, capture, reopen) {
  const { value: bytes, retries } = await retryTimeouts(timeouts, async (timeout, retries) => {
    if (retries === timeouts.length - 1) await reopen();
    if (injectedTimeouts > 0) {
      injectedTimeouts--;
      const TimeoutError = timeoutError();
      throw new TimeoutError("injected screenshot timeout");
    }
    return capture(timeout);
  }, (error, retries) => retries
    ? new Error(`graphic capture failed after ${retries} retries: ${error.message}`, { cause: error })
    : error);
  return { bytes, retries };
}

export async function retryTimeouts(timeouts, attempt, onFailure) {
  for (const [retries, timeout] of timeouts.entries()) {
    try {
      return { value: await attempt(timeout, retries), retries };
    } catch (error) {
      if (error instanceof timeoutError() && retries < timeouts.length - 1) continue;
      throw onFailure(error, retries);
    }
  }
}

export async function captureWithin(operation, timeout, message = "preview screenshot timed out") {
  let timer;
  const TimeoutError = timeoutError();
  try {
    return await Promise.race([
      operation,
      new Promise((_, reject) => {
        timer = setTimeout(() => reject(new TimeoutError(message)), timeout);
      }),
    ]);
  } finally {
    clearTimeout(timer);
  }
}
