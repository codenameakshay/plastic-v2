import assert from "node:assert/strict";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { userFontFaces } from "./user-fonts.mjs";

test("installed fonts named in the source become web fonts", async () => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-user-fonts-"));
  try {
    await writeFile(path.join(dir, "plastic-PlayfairDisplay-700italic.ttf"), "ttf");
    await writeFile(path.join(dir, "plastic-Poppins-600.ttf"), "ttf");
    await writeFile(path.join(dir, "Other.ttf"), "ttf");
    const css = userFontFaces(`<div style={{ fontFamily: "'Playfair Display', serif" }} />`, dir);
    assert.match(css, /font-family:"Playfair Display";src:url\(data:font\/ttf;base64,dHRm\)/);
    assert.match(css, /font-weight:700;font-style:italic/);
    assert.doesNotMatch(css, /Poppins/);
    assert.equal(userFontFaces(`const font = "Inter";`, dir), "");
    assert.equal(userFontFaces(`"Poppins"`, path.join(dir, "missing")), "");
    // Nested quotes inside a font stack must still match the inner family name.
    const nested = userFontFaces(`<div style={{ fontFamily: "Inter, 'Playfair Display', sans-serif" }} />`, dir);
    assert.match(nested, /font-family:"Playfair Display";/);
    // An apostrophe in prose on the same line must not desynchronize quote matching.
    const apostrophe = userFontFaces(`const line = "don't stop", font = "Poppins";`, dir);
    assert.match(apostrophe, /font-family:"Poppins";/);
    // Punctuated text or a slug elsewhere in the file must not overwrite the CSS fontFamily name.
    const punctuated = userFontFaces(`<div style={{ fontFamily: "Poppins, Inter, sans-serif" }}>{"Poppins!"}</div>`, dir);
    assert.match(punctuated, /font-family:"Poppins";/);
    assert.doesNotMatch(punctuated, /font-family:"Poppins!"/);
    const slugged = userFontFaces(`const slug = "playfair-display"; <div style={{ fontFamily: "Playfair Display, Inter" }} />`, dir);
    assert.match(slugged, /font-family:"Playfair Display";/);
    assert.doesNotMatch(slugged, /font-family:"playfair-display"/);
    // URLs and punctuated strings must not cause false positives.
    assert.equal(userFontFaces(`const u = "https://example.com/poppins";`, dir), "");
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
