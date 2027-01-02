import assert from "node:assert/strict";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { resolveBrowser } from "./capture.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));

// Around a 3D canvas each frame replaces the other elements. All of them had the key "null", so when two
// went away in one frame React kept one: an old shadow or caption stayed, once more with every frame.
test("elements around a canvas that go away together leave nothing behind", { timeout: 60_000 }, async (t) => {
  const { outputFiles: [bundle] } = await build({
    stdin: { contents: `
      import { createRoot } from "react-dom/client";
      import { flushSync } from "react-dom";
      import { createElement as h, Fragment } from "react";
      import { allowed, prepareFrame, warmComponents } from "./runtime/core.js";
      const Canvas = () => h("canvas");
      allowed.add(Canvas);
      warmComponents.add(Canvas);
      const root = createRoot(document.getElementById("stage"));
      const scene = (on) => h("div", { id: "root" }, h("u"), h("div", null, h(Canvas)), on && h("i"), on && h("b"));
      window.frames = [1, 1, 1, 0, 1, 0].map((on, i) => {
        flushSync(() => root.render(prepareFrame(scene(!!on), i + 1)));
        return [...document.getElementById("root").children].map((el) => el.localName).join(" ");
      });
      window.canvases = document.querySelectorAll("canvas").length;

      // Elements inside an array sibling of Canvas must also remount each frame so DOM state (e.g. img.srcset) resets.
      const arrScene = (i) => h("div", { id: "arr" },
        h(Canvas, { key: "c1" }),
        h(Canvas, { key: "c2" }),
        [h("img", { key: "pic", alt: String(i) }), h("span", null, "t" + i)],
        h(Fragment, null, "text-" + i),
      );
      flushSync(() => root.render(prepareFrame(arrScene(1), 10)));
      const firstImg = document.querySelector("#arr img");
      const firstCanvases = [...document.querySelectorAll("#arr canvas")];
      firstImg.srcset = "stale.png 100w";
      flushSync(() => root.render(prepareFrame(arrScene(2), 11)));
      const secondImg = document.querySelector("#arr img");
      const secondCanvases = [...document.querySelectorAll("#arr canvas")];
      window.arrCheck = {
        remounted: firstImg !== secondImg && secondImg.srcset === "",
        sameCanvases: firstCanvases.length === 2 && firstCanvases.every((c, i) => c === secondCanvases[i]),
        text: document.getElementById("arr").textContent,
      };
    `, resolveDir: here, loader: "js" },
    bundle: true, write: false, format: "iife", platform: "browser", logLevel: "silent",
    nodePaths: [path.join(here, "node_modules")], define: { "process.env.NODE_ENV": '"production"' },
  });
  const browser = await chromium.launch({ executablePath: resolveBrowser({ discover: true }).path, headless: true });
  t.after(() => browser.close());
  const page = await browser.newPage();
  await page.setContent('<div id="stage"></div>');
  await page.addScriptTag({ content: bundle.text });
  const on = "u div i b", off = "u div";
  assert.deepEqual(await page.evaluate(() => window.frames), [on, on, on, off, on, off]);
  assert.equal(await page.evaluate(() => window.canvases), 1);
  assert.deepEqual(await page.evaluate(() => window.arrCheck), { remounted: true, sameCanvases: true, text: "t2text-2" });
});
