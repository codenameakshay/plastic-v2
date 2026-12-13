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
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
