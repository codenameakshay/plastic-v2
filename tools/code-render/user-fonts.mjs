// Fonts installed by `plastic fonts install` (~/Library/Fonts/plastic-<Family>-<weight>[italic].ttf).
// A Chromium that was already running does not see fonts installed after it started, so each
// page registers the ones its source names as web fonts. Pages open per graphic, so a font
// installed mid-session reaches the next graphic without restarting the editor.
import { readdirSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";

const FILE = /^plastic-([A-Za-z0-9]+)-(\d{3})(italic)?\.ttf$/;

export function userFontsDir() {
  return path.join(process.env.HOME || homedir(), "Library", "Fonts");
}

function installed(dir) {
  try {
    return readdirSync(dir).map((name) => [name, FILE.exec(name)]).filter(([, m]) => m);
  } catch {
    return [];
  }
}

const squash = (name) => name.replace(/[^A-Za-z0-9]/g, "").toLowerCase();

// @font-face rules for every installed family whose name (ignoring spaces and case) appears
// as a quoted string in `source`.
export function userFontFaces(source, dir = userFontsDir()) {
  const named = new Map();
  for (const [, name] of String(source).matchAll(/["'`]([^"'`\n]{2,80})["'`]/g)) {
    for (const part of name.split(",")) {
      const family = part.trim();
      if (family) named.set(squash(family), family);
    }
  }
  const rules = [];
  for (const [file, [, stem, weight, italic]] of installed(dir)) {
    const family = named.get(stem.toLowerCase());
    if (!family) continue;
    const data = readFileSync(path.join(dir, file)).toString("base64");
    rules.push(`@font-face{font-family:${JSON.stringify(family)};src:url(data:font/ttf;base64,${data}) format("truetype");` +
      `font-weight:${weight};font-style:${italic ? "italic" : "normal"}}`);
  }
  return rules.join("\n");
}

