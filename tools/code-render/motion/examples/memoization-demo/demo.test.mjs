import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { browserSelection } from "../../../capture.mjs";
import { lint } from "../../../lint.mjs";

test("the four memoization beats pass graphic lint", async () => {
  for (const name of ["title", "cache", "calls", "work"]) {
    const source = await readFile(new URL(`${name}.tsx`, import.meta.url), "utf8");
    assert.deepEqual(lint(source), [], name);
  }
});

test("the rendered condition sits directly below the recurrence", { timeout: 30_000 }, async t => {
  const shell = browserSelection({ ...process.env, PLASTIC_CHROME: undefined }, []);
  assert(shell.present, "Install the lockfile's chromium-headless-shell first");
  const browser = await chromium.launch({ executablePath: shell.path, headless: true });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 1920, height: 1080 } });
  const { outputFiles: [script] } = await build({
    stdin: {
      contents: `import Work from './work.tsx';
        import { createRoot } from 'react-dom/client';
        createRoot(document.body).render(<Work time={3.2} width={1920} height={1080} />);`,
      resolveDir: fileURLToPath(new URL(".", import.meta.url)),
      loader: "tsx",
    },
    alias: { "plastic/motion": fileURLToPath(new URL("../../index.jsx", import.meta.url)) },
    bundle: true,
    jsx: "automatic",
    write: false,
  });
  await page.addScriptTag({ content: script.text });
  const math = page.locator("svg svg > g > g");
  await math.nth(1).waitFor();
  const boxes = await math.evaluateAll(elements => elements.map(element => {
    const { left, right, top, bottom } = element.getBoundingClientRect();
    return { center: (left + right) / 2, width: right - left, top, bottom };
  }));
  assert.equal(boxes.length, 2, "both equations must be visible before the morph");
  const [recurrence, condition] = boxes.sort((a, b) => b.width - a.width);
  assert(Math.abs(condition.center - recurrence.center) < 10, "center the condition under the recurrence");
  assert(condition.top > recurrence.bottom, "leave a gap beneath the recurrence");
  const caption = await page.getByText("Two recursive branches, plus the current call.").boundingBox();
  assert(condition.bottom < caption.y, "keep the condition above the explanation");
});
