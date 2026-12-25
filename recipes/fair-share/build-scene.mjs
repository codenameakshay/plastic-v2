#!/usr/bin/env node
/**
 * Builds a self-contained runnable TSX graphic by embedding a baked JSON file
 * and optional CONFIG overrides into `templates/fair-share.tsx`.
 * Uses function replacers so `$&`, `` $` ``, `$'` in user text never corrupt output.
 *
 * Usage:
 *   node build-scene.mjs --template templates/fair-share.tsx --baked baked.json --out scene.tsx [--config overrides.json]
 */

import fs from "node:fs";
import path from "node:path";

const args = process.argv.slice(2);
function getArg(name, fallback = null) {
  const i = args.indexOf(name);
  return i >= 0 && i + 1 < args.length ? args[i + 1] : fallback;
}

const templatePath = getArg("--template", "templates/fair-share.tsx");
const bakedPath = getArg("--baked", "baked.json");
const outPath = getArg("--out", "scene.tsx");
const cfgPath = getArg("--config", null);

const template = fs.readFileSync(templatePath, "utf8");
const baked = JSON.parse(fs.readFileSync(bakedPath, "utf8"));
const overrides = cfgPath ? JSON.parse(fs.readFileSync(cfgPath, "utf8")) : {};

const bakedMarker = "/*__BAKED_DATA__*/ null";
if (!template.includes(bakedMarker)) {
  throw new Error(`Template missing placeholder: ${bakedMarker}`);
}
let out = template.replace(bakedMarker, () => JSON.stringify(baked));

if (cfgPath) {
  const cfgMarker = "/*__CONFIG_OVERRIDES__*/ {}";
  if (!out.includes(cfgMarker)) {
    throw new Error(`Template missing placeholder: ${cfgMarker}`);
  }
  out = out.replace(cfgMarker, () => JSON.stringify(overrides));
}

fs.mkdirSync(path.dirname(path.resolve(outPath)), { recursive: true });
fs.writeFileSync(outPath, out);
console.log(`Wrote ${outPath} (${(fs.statSync(outPath).size / 1024 / 1024).toFixed(2)} MB)`);
