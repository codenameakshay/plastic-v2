import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { lstat, readFile, readdir, realpath, rm, writeFile } from "node:fs/promises";
import path from "node:path";

const [dir] = process.argv.slice(2);
assert(dir && process.argv.length === 3, "expected one benchmark run directory");
const run = await realpath(dir);
const scratch = path.dirname(run);
assert(/^p5-[a-z-]+\.[A-Za-z0-9]+$/.test(path.basename(scratch)), "expected a P5 scratch root");
assert.equal(path.basename(path.dirname(scratch)), ".local");
assert(/^[a-z0-9-]+$/.test(path.basename(run)), "unexpected benchmark run name");
assert.equal(await realpath(path.dirname(dir)), scratch, "run must be a direct child of scratch");
assert.equal(await realpath(path.join(scratch, path.basename(dir))), path.join(scratch, path.basename(dir)),
  "refusing a symlinked run");

const file = (name) => path.join(run, name);
const info = async (name) => JSON.parse(await readFile(file(name), "utf8"));
const metrics = await info("metrics.json");
assert.equal(metrics.priority, 0);
assert.equal(metrics.frames, 3412);
assert(metrics.wall_seconds > 0);
assert.equal((await info("result.json")).stats.code_frames_rendered, metrics.frames);
assert.equal((await info("probe.json")).streams[0].nb_frames, "3600");
const frames = (await readFile(file("export-video.framemd5"), "utf8")).trimEnd().split("\n");
assert.equal(frames.filter((line) => !line.startsWith("#")).length, 3600);
assert((await readFile(file("export-payload.streamhash"), "utf8")).match(/SHA256=[a-f0-9]{64}/));

const cache = file("cache");
const targets = [["cache", true], ["export.mp4", false], ["home", true], ["tmp", true], ["library", true]];
for (const [name, isDirectory] of targets) {
  const stat = await lstat(file(name));
  assert(isDirectory ? stat.isDirectory() : stat.isFile(), `unexpected artifact type: ${name}`);
}
const manifest = new Map();
for (const clip of await readdir(cache, { withFileTypes: true })) {
  const key = /^(.*)-[a-f0-9]{64}$/.exec(clip.name)?.[1];
  assert(key && clip.isDirectory(), `invalid cache directory: ${clip.name}`);
  for (const png of await readdir(path.join(cache, clip.name), { withFileTypes: true })) {
    assert(png.isFile() && /^(\d+|static)\.png$/.test(png.name));
    const id = `${key}/${png.name}`;
    assert(!manifest.has(id));
    const bytes = await readFile(path.join(cache, clip.name, png.name));
    manifest.set(id, createHash("sha256").update(bytes).digest("hex"));
  }
}
assert.equal(manifest.size, metrics.frames);
const hashes = [...manifest].sort(([a], [b]) => a.localeCompare(b));
await writeFile(file("code-png.sha256"), hashes.map(([key, hash]) => `${hash}  ${key}\n`).join(""), { flag: "wx" });
for (const [name, recursive] of targets) await rm(file(name), { recursive });
console.log(`Saved ${hashes.length} PNG checksums and removed private render artifacts: ${run}`);
