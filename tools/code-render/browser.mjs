import { realpathSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { browserSelection as selectRenderBrowser, resolveBrowser as resolveRenderBrowser } from "./capture.mjs";

function bundledBrowser() {
  const bundled = selectRenderBrowser({ PLAYWRIGHT_BROWSERS_PATH: "0" }, []);
  if (bundled.present) return { ...bundled, source: "bundled" };
}

export function browserSelection(env, appDirs) {
  const selected = selectRenderBrowser(env, appDirs, true);
  return selected.present || selected.source === "override" ? selected : bundledBrowser() ?? selected;
}

export const resolveBrowser = (options) =>
  resolveRenderBrowser({ ...options, preferInstalled: true, fallback: bundledBrowser });

// Node resolves symlinks in import.meta.url but leaves them in argv[1].
const isMain = (() => {
  try {
    return realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url));
  } catch {
    return false;
  }
})();
if (isMain) {
  try {
    if (process.argv[2] === "--probe") {
      const { cache, ...report } = browserSelection();
      console.log(JSON.stringify(report));
    } else if (process.argv[2] === "--resolve") {
      // Rust hashes the chosen binary into the render cache key.
      console.log(resolveRenderBrowser().path);
    } else {
      throw new Error("usage: node browser.mjs --probe|--resolve");
    }
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
