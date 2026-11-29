// Rebuild a private compatibility corpus. No source project is edited.
// Usage: node tools/code-render/motion-corpus.mjs /tmp/plastic-mg
import { parse } from "@babel/parser";
import { spawnSync } from "node:child_process";
import { chmod, copyFile, mkdir, readdir, readFile, realpath, stat, writeFile } from "node:fs/promises";
import { constants } from "node:fs";
import { createHash } from "node:crypto";
import { homedir } from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { APP_RESOURCES, BUNDLE_EXT, LIBRARY_DIR } from "../format-ids.mjs";

export const topics = [
  "commands/code", "commands/shader", "techniques/motion-graphics",
  "techniques/3d-scenes", "techniques/3d-scene-templates",
];
const reference = path.join(APP_RESOURCES, "cli");
const read = (file) => readFile(file, "utf8");
const byName = (entries) => entries.sort((a, b) => a.name.localeCompare(b.name, "en"));

async function list(dir) {
  return byName(await readdir(dir, { withFileTypes: true }));
}

// Read literal values from the documented TSX. Never evaluate example source to get its fields.
function literal(node) {
  if (!node) return true;
  switch (node.type) {
    case "JSXExpressionContainer": return literal(node.expression);
    case "StringLiteral":
    case "NumericLiteral":
    case "BooleanLiteral": return node.value;
    case "ArrayExpression": return node.elements.map(literal);
    case "ObjectExpression":
      return Object.fromEntries(node.properties.map((p) => [p.key.name ?? p.key.value, literal(p.value)]));
    default: throw new Error(`Unsupported example value: ${node.type}`);
  }
}

export function examples(markdown) {
  const out = [];
  let heading;
  for (const token of markdown.matchAll(/^#{1,4}\s+(.+)$|^```(tsx|glsl)([^\n]*)\n([\s\S]*?)^```\s*$/gm)) {
    if (token[1]) { heading = token[1]; continue; }
    const [, , language, info, body] = token;
    if (language === "glsl" || /^\s*export default function\b/m.test(body)) {
      out.push({ heading, info: info.trim(), kind: language === "glsl" ? "shader" : "code", source: body });
      continue;
    }
    // Timeline examples can contain sibling JSX elements.
    if (/^\s*<(code|track|shader)\b/.test(body)) {
      const ast = parse(`<>${body}</>`, { plugins: ["jsx", "typescript"] });
      const collect = (node) => {
        if (node.type === "JSXElement") {
          const { name, attributes } = node.openingElement;
          const kind = name.name;
          const attr = kind === "code" ? "codeComposition" : "shaderComposition";
          if (kind === "code" || kind === "shader") {
            const fields = Object.fromEntries(attributes.map((a) => [a.name.name, literal(a.value)]));
            if (fields[attr]) {
              const { source, ...composition } = fields[attr];
              out.push({ heading, kind, name: fields.name, start: fields.start, end: fields.end, source, composition });
            }
          }
        }
        node.children?.forEach(collect);
      };
      collect(ast.program.body[0].expression);
    } else {
      out.push({ heading, kind: "excerpt", source: body });
    }
  }
  return out;
}

async function presets() {
  // The installed CLI re-exports the preset table from a library chunk. Locate its
  // export by the adjacent docs topic, rather than pinning a minified name or chunk hash.
  for (const entry of await list(path.join(reference, "chunks"))) {
    if (!entry.name.endsWith(".mjs")) continue;
    const file = path.join(entry.parentPath, entry.name);
    const js = await read(file);
    const match = js.match(/([\w$]+)=\[[\w$,]+\],[\w$]+=\w+=>\1\.find\([^;]+\);var [\w$]+="shader-presets"/);
    if (!match) continue;
    const exported = [...js.slice(js.lastIndexOf("export{")).matchAll(/([\w$]+) as ([\w$]+)/g)]
      .find(([, local]) => local === match[1]);
    if (!exported) throw new Error("The reference editor preset library no longer exports the documented table");
    const table = (await import(pathToFileURL(file)))[exported[2]];
    if (!Array.isArray(table) || !table.every((p) => p.id && p.composition?.source)) {
      throw new Error("Unrecognized the reference editor preset table");
    }
    return table;
  }
  throw new Error("The reference editor shader presets were not found");
}

async function localizeExternalMedia(root, bundle, project) {
  // Bundle-owned files already moved with cp. Copy external media if available,
  // so no check follows a reference into a live project or source media folder.
  const top = new Map(project.media.map((m) => [m.mediaId, m]));
  let changed = false;
  for (const { id, data } of project.project.media) {
    if (data.type === "code" || top.get(id)?.ownedByBundle) continue;
    const record = top.get(id);
    const nativePath = record?.nativePath ?? data.filePath;
    if (!nativePath) continue;
    const from = path.isAbsolute(nativePath) ? nativePath : path.join(bundle, nativePath);
    const dest = path.join(root, "external-media", createHash("sha256").update(from).digest("hex") + path.extname(from));
    if (from.startsWith(root + path.sep)) continue;
    await mkdir(path.dirname(dest), { recursive: true });
    await copyFile(from, dest, constants.COPYFILE_FICLONE | constants.COPYFILE_EXCL).catch((err) => {
      if (err.code !== "ENOENT" && err.code !== "EEXIST") throw err;
    });
    if (record) record.nativePath = dest;
    else data.filePath = dest;
    changed = true;
  }
  if (changed) await writeFile(path.join(bundle, "project.json"), JSON.stringify(project));
}

function graphics(project, bundle) {
  const media = new Map(project.project.media.map(({ id, data }) => [id, data]));
  const top = new Map(project.media.map((m) => [m.mediaId, m]));
  const assets = (bindings) => Object.fromEntries(Object.entries(bindings ?? {}).map(([key, binding]) => {
    const ref = typeof binding === "string" ? binding : binding.src ?? binding.mediaItemId;
    const byRef = media.has(ref) ? [ref, media.get(ref)] : [...media].find(([, m]) => m.fileName === ref);
    if (!byRef) return [key, { binding, unresolved: true }];
    const [id, row] = byRef;
    const record = top.get(id);
    const filePath = row.filePath ?? record?.nativePath;
    const file = record?.ownedByBundle && filePath
      ? path.join(bundle, "media", path.basename(filePath))
      : record?.nativePath ?? row.filePath;
    return [key, { binding, file, kind: row.type, width: row.width, height: row.height }];
  }));
  return (project.project.timelineItems ?? []).flatMap((item) => {
    const { id, name, type: kind, startTime: start, endTime: end } = item;
    if (kind !== "code" && kind !== "shader") return [];
    const composition = kind === "shader" ? item.shaderComposition
      : { ...media.get(item.mediaItemId)?.code, ...item.codeComposition };
    return [{ id, name, kind, start, end, placement: item, composition, assets: assets(composition?.assets) }];
  });
}

export async function corpus(root, { reuseCopies = false } = {}) {
  const tmp = await realpath("/tmp");
  root = path.resolve(root);
  if (await realpath(path.dirname(root)) !== tmp) throw new Error("Use a fresh direct child of /tmp");
  root = path.join(tmp, path.basename(root));
  if (reuseCopies) {
    if (await realpath(root) !== root || ((await stat(root)).mode & 0o777) !== 0o700) {
      throw new Error("Can only reuse a private, non-symlink corpus directory");
    }
  } else {
    await mkdir(root, { mode: 0o700 });
  }
  const movies = path.join(homedir(), LIBRARY_DIR);
  const sources = [];
  for (const account of await list(movies)) {
    if (!account.isDirectory()) continue;
    const dir = path.join(movies, account.name);
    for (const bundle of await list(dir)) {
      if (bundle.name.endsWith(BUNDLE_EXT) && bundle.isDirectory()) sources.push(path.join(dir, bundle.name));
    }
  }
  sources.push(path.join(path.dirname(fileURLToPath(import.meta.url)), "../../.local/fixtures/My Agents Have Agents" + BUNDLE_EXT));
  const projects = [];
  const items = [];
  const add = async (item) => {
    const key = String(items.length + 1).padStart(3, "0");
    const { source, ...composition } = item.composition ?? {};
    let program = item.source ?? source;
    let templateFile;
    if (program == null && item.bundle && composition.template) {
      const template = path.resolve(item.bundle, composition.template);
      if (template.startsWith(item.bundle + path.sep)) {
        templateFile = template;
        program = await read(template);
      }
    }
    const file = program == null ? null : path.join(root, `${key}.${item.kind === "shader" ? "glsl" : "tsx"}`);
    if (file) await writeFile(file, program, { mode: 0o600 });
    items.push({ ...item, key, file, templateFile, source: undefined, composition });
  };
  for (const [i, original] of sources.entries()) {
    const dir = path.join(root, `bundle-${i + 1}`);
    const bundle = path.join(dir, path.basename(original));
    const copied = reuseCopies && await stat(path.join(bundle, "project.json")).then(() => true, (err) => {
      if (err.code !== "ENOENT") throw err;
      return false;
    });
    if (!copied) {
      await mkdir(dir, { recursive: true });
      // APFS clones avoid duplicating many GB of pixels; cp can fall back to a full copy.
      const cp = spawnSync("/bin/cp", ["-cRpP", original, bundle], { encoding: "utf8" });
      if (cp.status !== 0) throw new Error(cp.stderr || `Could not copy bundle ${i + 1}`);
    }
    const projectPath = path.join(bundle, "project.json");
    const project = JSON.parse(await read(projectPath));
    await chmod(bundle, (await stat(bundle)).mode | 0o700);
    await chmod(projectPath, (await stat(projectPath)).mode | 0o600);
    await localizeExternalMedia(root, bundle, project);
    const projectKey = i === sources.length - 1 ? "fixture" : `project-${i + 1}`;
    projects.push({ projectKey, bundle });
    for (const item of graphics(project, bundle)) await add({ ...item, projectKey, bundle });
  }
  for (const topic of topics) {
    for (const [index, item] of examples(await read(path.join(reference, topic + ".md"))).entries()) {
      await add({ ...item, projectKey: topic, id: String(index + 1) });
    }
  }
  for (const preset of await presets()) {
    await add({ ...preset, projectKey: "shader-presets", kind: "shader" });
  }
  await writeFile(path.join(root, "corpus.json"), JSON.stringify({ projects, items }, null, 2), { mode: 0o600 });
  process.stdout.write(`${projects.length} bundles, ${items.length} entries: ${path.join(root, "corpus.json")}\n`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  await corpus(process.argv[2] ?? "/tmp/plastic-mg", { reuseCopies: process.argv[3] === "--reuse-copies" });
}
