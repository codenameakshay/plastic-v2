import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import test from "node:test";
import { promisify } from "node:util";
import { fileURLToPath } from "node:url";

const exec = promisify(execFile);
const checker = fileURLToPath(new URL("check-motion-corpus.mjs", import.meta.url));
const repo = fileURLToPath(new URL("../..", import.meta.url));
const bin = process.env.PLASTIC_BIN
  ? path.resolve(process.env.PLASTIC_BIN)
  : ["release", "debug"].map((profile) => path.join(repo, "target", profile, "plastic")).find(existsSync);

test("the corpus checker rejects an empty selection without reserving its run label", {
  skip: !bin && "Build plastic-cli or set PLASTIC_BIN to check the run state",
}, async (t) => {
  const root = await mkdtemp("/tmp/plastic-corpus-test-");
  t.after(() => rm(root, { recursive: true, force: true }));
  await writeFile(path.join(root, "corpus.json"), JSON.stringify({ projects: [], items: [] }));
  await assert.rejects(exec(process.execPath, [checker, root, bin, "try-again", "shaders"]), {
    stderr: /No corpus entries match/,
  });
  assert.equal(existsSync(path.join(root, "try-again")), false);
});

test("the corpus checker preserves file-backed shader defaults", {
  skip: !bin && "Build plastic-cli or set PLASTIC_BIN to check shader defaults",
}, async (t) => {
  const root = await mkdtemp("/tmp/plastic-corpus-test-");
  t.after(() => rm(root, { recursive: true, force: true }));
  const bundle = path.join(root, "fixture.bundle");
  await mkdir(bundle);
  const source = "void main() { fragColor = vec4(strength); }";
  const templateFile = path.join(bundle, "effect.glsl");
  const file = path.join(root, "001.glsl");
  await writeFile(templateFile, source);
  await writeFile(file, source);
  await writeFile(path.join(bundle, "shaders.json"), JSON.stringify({
    effect: { params: { strength: 0.5 } },
  }));
  await writeFile(path.join(root, "corpus.json"), JSON.stringify({
    projects: [],
    items: [{ key: "001", projectKey: "fixture", id: "shader", kind: "shader", bundle, file, templateFile,
      composition: { template: "effect.glsl" }, start: 0, end: 1 }],
  }));
  const env = { ...process.env, PLASTIC_LIBRARY: root, PLASTIC_CORPUS_PROJECTS: "fixture" };
  await exec(process.execPath, [checker, root, bin, "checked", "shaders"], { env });
  const [result] = JSON.parse(await readFile(path.join(root, "checked", "checks.json"), "utf8"));
  assert.equal(result.check.ok, true, result.check.error);
  assert.deepEqual(result.check.data.shaders, []);
});
