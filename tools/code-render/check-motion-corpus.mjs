// Usage: node tools/code-render/check-motion-corpus.mjs /tmp/plastic-mg ./target/release/plastic before
import { execFile } from "node:child_process";
import { copyFile, mkdir, readFile, realpath, symlink, writeFile } from "node:fs/promises";
import path from "node:path";
import { promisify } from "node:util";
import { fileURLToPath } from "node:url";
import { BUNDLE_FORMAT } from "../format-ids.mjs";

const exec = promisify(execFile);
const [dir, executable, label, only] = process.argv.slice(2);
if (!dir || !executable || !/^[a-z][\w-]*$/i.test(label ?? "")) {
  throw new Error("Pass the corpus directory, Plastic executable, and run label");
}
const root = await realpath(dir);
if (path.dirname(root) !== await realpath("/tmp")) throw new Error("The corpus must be under /tmp");
const out = path.join(root, label);
const plastic = path.resolve(executable);
const home = process.env.PLASTIC_HOME ?? fileURLToPath(new URL("../..", import.meta.url));
const env = { ...process.env, PLASTIC_HOME: home, PLASTIC_CODE_CACHE: path.join(out, "cache") };
const { projects, items: all } = JSON.parse(await readFile(path.join(root, "corpus.json"), "utf8"));
if (only && !["docs", "projects", "shaders"].includes(only)) {
  throw new Error("Pass docs, projects, or shaders to limit a run");
}
const selected = process.env.PLASTIC_CORPUS_PROJECTS?.split(",");
const items = all.filter((item) => (!only || (only === "shaders" ? item.kind === "shader" : Boolean(item.bundle) === (only === "projects")))
  && (!selected || selected.includes(item.projectKey)));
if (!items.length) throw new Error("No corpus entries match; check the run mode and PLASTIC_CORPUS_PROJECTS");
await mkdir(out, { mode: 0o700 });

async function command(args, timeout = 120_000) {
  let stdout;
  try {
    ({ stdout } = await exec(plastic, ["--json", ...args], { env, timeout, maxBuffer: 4 * 1024 * 1024 }));
  } catch (error) {
    let data;
    try { data = JSON.parse(error.stdout); } catch { /* The CLI can fail before it has a report. */ }
    const issue = data?.findings?.length ? data.findings.join("\n")
      : data?.painted === 0 ? "No sampled frame painted"
      : error.killed ? "Command deadline exceeded" : error.stderr?.trim() || error.message;
    return { ok: false, error: issue, data };
  }
  return { ok: true, data: JSON.parse(stdout) };
}

const empty = path.join(out, "empty.bundle");
await mkdir(empty);
await writeFile(path.join(empty, "project.json"), JSON.stringify({
  format: BUNDLE_FORMAT, version: 1, media: [],
  project: { id: "motion-probe", name: "Motion probe", aspectRatio: "16:9", tracks: [], timelineItems: [], media: [] },
}));
const stub = path.join(out, "empty.plastic");
const seed = await command(["import", empty, "--out", stub]);
if (!seed.ok) throw new Error(seed.error);

let sampleAssets;
async function docAssets() {
  sampleAssets ??= (async () => {
    const png = path.join(out, "doc-image.png");
    const mp4 = path.join(out, "doc-video.mp4");
    await exec("ffmpeg", ["-nostdin", "-loglevel", "error", "-f", "lavfi", "-i", "color=skyblue:s=32x24",
      "-frames:v", "1", "-threads", "1", png]);
    await exec("ffmpeg", ["-nostdin", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=32x24:r=2:d=15",
      "-c:v", "libx264", "-threads", "1", mp4]);
    return { png, mp4 };
  })();
  return sampleAssets;
}

function bindingFlags(name, file, binding) {
  const offset = typeof binding === "object" && binding.in != null ? `,in=${binding.in}` : "";
  const loop = typeof binding === "object" && binding.loop ? ",loop" : "";
  return ["--asset", `${name}=${file}${offset}${loop}`];
}

async function check(item) {
  if (item.kind === "excerpt") return { skipped: "Documentation fragment, not a standalone composition" };
  if (!item.file) return { skipped: "No source (placeholder)" };
  const duration = item.end > item.start ? item.end - item.start : 5;
  if (item.kind === "shader") {
    const shader = { ...item.composition };
    if (item.templateFile) {
      shader.template = item.templateFile;
    } else {
      delete shader.template;
      shader.source = await readFile(item.file, "utf8");
    }
    const file = path.join(out, `shader-${item.key}.tsx`);
    await writeFile(file, `export default (<timeline aspect="16:9">
      <track kind="video" name="FX"><shader name=${JSON.stringify(item.name ?? item.id)} start={0} end={${duration}}
        shaderComposition={${JSON.stringify(shader)}} />
      </track>
      <track kind="video" name="Test input">
        <shader start={0} end={${duration}} shaderComposition={{
          source: "void main() { fragColor = vec4(v_uv.x, v_uv.y, 0.5, 1.0); }"
        }} />
      </track>
      </timeline>);\n`);
    const result = await command(["source", "check", stub, file]);
    if (result.ok && (result.data.ok === false || result.data.findings?.some((f) => f.severity === "error"))) {
      return { ok: false, error: JSON.stringify(result.data) };
    }
    if (!result.ok || item.bundle) return result;
    const probe = path.join(out, `shader-${item.key}.plastic`);
    await mkdir(probe);
    await copyFile(path.join(stub, "project.json"), path.join(probe, "project.json"));
    const applied = await command(["source", "apply", probe, file]);
    const render = applied.ok
      ? await command(["look", probe, "--at", [0.25, 0.5, 0.75].map((t) => t * duration).join(","),
        "--out", path.join(out, "look-" + item.key)])
      : applied;
    return { ...result, render };
  }
  const assetArgs = [];
  if (item.bundle) {
    for (const [name, asset] of Object.entries(item.assets ?? {})) {
      if (!asset.file) return { ok: false, error: `Unresolved project asset: ${name}` };
      assetArgs.push(...bindingFlags(name, asset.file, asset.binding));
    }
  } else if (item.composition.assets) {
    const { png, mp4 } = await docAssets();
    for (const [name, binding] of Object.entries(item.composition.assets)) {
      const src = typeof binding === "string" ? binding : binding.src;
      assetArgs.push(...bindingFlags(name, src.endsWith(".mp4") ? mp4 : png, binding));
    }
  }
  return command(["code", "check", item.file, "--width", String(item.composition.width ?? 640),
    "--height", String(item.composition.height ?? 360), "--duration", String(duration), ...assetArgs]);
}

async function parallel(collection, fn) {
  const results = [];
  let cursor = 0;
  await Promise.all(Array.from({ length: 3 }, async () => {
    for (let index; (index = cursor++) < collection.length;) results[index] = await fn(collection[index]);
  }));
  return results;
}

const describe = (item) => ({ key: item.key, project: item.projectKey, id: item.id, name: item.name ?? item.heading, kind: item.kind });
const checks = await parallel(items, async (item) => {
  const result = await check(item);
  const render = result.render ? `, look: ${result.render.ok ? "pass" : "fail"}` : "";
  process.stdout.write(`${item.key} check: ${result.ok ? "pass" : result.skipped ? "skip" : "fail"}${render}\n`);
  return { ...describe(item), check: result };
});
await writeFile(path.join(out, "checks.json"), JSON.stringify(checks, null, 2));
if (only === "docs" || only === "shaders") process.exit(0);

async function legacyFilePaths(bundle, projectKey) {
  const input = JSON.parse(await readFile(path.join(bundle, "project.json"), "utf8"));
  const bundleNames = new Map(input.media.filter((row) => row.ownedByBundle && row.nativePath)
    .map((row) => [row.mediaId, path.basename(row.nativePath)]));
  let repaired = 0;
  for (const { id, data } of input.project.media) {
    if (data.type !== "code" && !data.filePath && bundleNames.has(id)) {
      data.filePath = bundleNames.get(id);
      repaired++;
    }
  }
  const copy = path.join(out, projectKey + "-paths.bundle");
  await mkdir(copy);
  await symlink(path.join(bundle, "media"), path.join(copy, "media"), "dir");
  await writeFile(path.join(copy, "project.json"), JSON.stringify(input));
  return { copy, repaired };
}

const imports = await parallel(projects.filter((p) => !selected || selected.includes(p.projectKey)), async ({ bundle, projectKey }) => {
  if (!items.some((g) => g.projectKey === projectKey) && projectKey !== "fixture") return [projectKey, { skipped: "No graphics" }];
  const project = path.join(out, projectKey + ".plastic");
  let result = await command(["import", bundle, "--out", project], 360_000);
  let fallback;
  if (!result.ok && result.error.includes("missing filePath")) {
    const { copy, repaired } = await legacyFilePaths(bundle, projectKey);
    const originalError = result.error;
    result = await command(["import", copy, "--out", project], 360_000);
    fallback = { originalError, repaired };
  }
  process.stdout.write(`${projectKey} import: ${result.ok ? "pass" : "fail"}\n`);
  return [projectKey, { project, ...result, fallback }];
});
const imported = Object.fromEntries(imports);
await writeFile(path.join(out, "imports.json"), JSON.stringify(imported, null, 2));
const looks = await parallel(items.filter((item) => item.bundle), async (item) => {
  const record = imported[item.projectKey];
  if (!record.ok) return { ...describe(item), look: { skipped: "Import failed" } };
  const at = item.start + (item.end - item.start) / 2;
  const look = await command(["look", record.project, "--at", String(at), "--out", path.join(out, "look-" + item.key)]);
  process.stdout.write(`${item.key} look: ${look.ok ? "pass" : "fail"}\n`);
  return { ...describe(item), look };
});
await writeFile(path.join(out, "looks.json"), JSON.stringify(looks, null, 2));
