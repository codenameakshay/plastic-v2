// Fonts installed by `plastic fonts install` (~/Library/Fonts/plastic-<Family>-<weight>[italic].ttf).
// A Chromium that was already running does not see fonts installed after it started, so each
// page registers the ones its source names as web fonts. Pages open per graphic, so a font
// installed mid-session reaches the next graphic without restarting the editor.
import { readdirSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";

const FILE = /^plastic-([A-Za-z0-9]+)-(\d{3})(italic)?\.ttf$/;
const FAMILY_NAME = /^[A-Za-z0-9][A-Za-z0-9 +\-]*$/;
const QUOTED = /(["'`])((?:\\.|(?!\1)[^\\\n]){1,200})\1/g;
const FONT_PROP = /(?:fontFamily|["']?font-family["']?)\s*[:=]\s*(?:\{\s*)?(["'`])((?:\\.|(?!\1)[^\\\n]){1,200})\1/g;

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

function collectFamilies(text, pattern, target) {
  for (const [, , raw] of text.matchAll(pattern)) {
    const unescaped = raw.replace(/\\(["'`\\])/g, "$1");
    for (const part of unescaped.split(",")) {
      const family = part.trim().replace(/^(['"])(.*)\1$/, "$2").trim();
      if (!family || !FAMILY_NAME.test(family)) continue;
      const key = squash(family);
      if (key && !target.has(key)) target.set(key, family);
    }
  }
}

// @font-face rules for every installed family whose name (ignoring spaces and case) appears
// as a quoted string in `source`. Explicit fontFamily properties take precedence over other strings.
export function userFontFaces(source, dir = userFontsDir()) {
  const text = String(source);
  const preferred = new Map();
  const fallback = new Map();
  collectFamilies(text, FONT_PROP, preferred);
  collectFamilies(text, QUOTED, fallback);
  const rules = [];
  for (const [file, [, stem, weight, italic]] of installed(dir)) {
    const key = stem.toLowerCase();
    const family = preferred.get(key) ?? fallback.get(key);
    if (!family) continue;
    let bytes;
    try {
      bytes = readFileSync(path.join(dir, file));
    } catch {
      continue;
    }
    const opentype = bytes.subarray(0, 4).toString("latin1") === "OTTO";
    const mime = opentype ? "font/otf" : "font/ttf";
    const format = opentype ? "opentype" : "truetype";
    rules.push(`@font-face{font-family:${JSON.stringify(family)};src:url(data:${mime};base64,${bytes.toString("base64")}) format("${format}");` +
      `font-weight:${weight};font-style:${italic ? "italic" : "normal"}}`);
  }
  return rules.join("\n");
}

