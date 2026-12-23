#!/usr/bin/env node
// Checks that the inline CONFIG.illustration JSON is byte-identical across the three engraving templates.
// Plastic code graphics forbid local imports (unsupported-import), so the drawing lives inline in all three.
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const dir = process.argv[2] || join(dirname(fileURLToPath(import.meta.url)), "templates");
const files = ["opening-plate.tsx", "anatomy-plate.tsx", "end-card.tsx"];
const extract = (f) => {
  const m = readFileSync(join(dir, f), "utf8").match(/illustration:\s*(\{[^\n]*\}),/);
  if (!m) throw new Error(`Missing single-line illustration in ${f}`);
  return m[1];
};
const [ref, ...rest] = files.map((f) => [f, extract(f)]);
for (const [f, val] of rest) {
  if (val !== ref[1]) {
    console.error(`MISMATCH: ${f} (${val.length} B) != ${ref[0]} (${ref[1].length} B)`);
    process.exit(1);
  }
}
console.log(`OK: illustration identical across ${files.join(", ")} (${ref[1].length} B)`);
