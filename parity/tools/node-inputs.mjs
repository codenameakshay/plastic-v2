// Run through node --eval. Parse the dependency graph without loading a test.
import { existsSync, readFileSync, realpathSync, statSync } from "node:fs";
import { createRequire, isBuiltin } from "node:module";
import { dirname, extname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const [entry, renderer] = process.argv.slice(1);
const root = process.cwd();
const parser = createRequire(join(renderer, "package.json")).resolve("@babel/parser");
const { parse } = await import(pathToFileURL(parser));
const files = new Set();
const visited = new Set();

function inCheckout(path) {
  const name = relative(root, path);
  if (name === ".." || name.startsWith(".." + sep) || isAbsolute(name)) {
    throw new Error("Node input outside the checkout");
  }
  return name;
}

function visit(path) {
  const file = realpathSync(path);
  files.add(inCheckout(path));
  const name = inCheckout(file);
  files.add(name);
  if (visited.has(name)) return;
  visited.add(name);
  for (let dir = dirname(file); ; dir = dirname(dir)) {
    const manifest = join(dir, "package.json");
    // A new package boundary changes how Node loads .js files.
    files.add(inCheckout(manifest));
    if (dir === root || existsSync(manifest)) break;
  }
  if (extname(file) === ".json" || extname(file) === ".node") return;
  const source = parse(readFileSync(file, "utf8"), {
    sourceType: "unambiguous",
    createImportExpressions: true,
  });
  const imports = [];
  function record(spec, commonJS = false) {
    imports.push([spec, commonJS]);
  }
  const readers = /^(?:readFile|readlink|exists|stat|lstat|readdir)(?:Sync)?$/;
  function walk(node) {
    if (!node || typeof node !== "object") return;
    if (node.type === "ImportDeclaration" ||
        node.type === "ExportNamedDeclaration" || node.type === "ExportAllDeclaration") {
      if (node.source) record(node.source.value);
    } else if (node.type === "ImportExpression" ||
        (node.type === "CallExpression" && node.callee.name === "require")) {
      const spec = node.source ?? node.arguments[0];
      if (spec?.type === "StringLiteral") record(spec.value, node.type === "CallExpression");
      // Motion corpus loads example inputs from skills/plastic at runtime.
      else if (name !== "tools/code-render/motion-corpus.mjs") {
        throw new Error("Declare inputs for a computed Node import");
      }
    } else if (node.type === "CallExpression" &&
               readers.test(node.callee?.name ?? node.callee?.property?.name) &&
               node.arguments[0]?.type === "StringLiteral") {
      const path = resolve(root, node.arguments[0].value);
      if (!existsSync(path) || statSync(path).isFile() || /readdir/.test(node.callee.name ?? node.callee.property.name)) {
        files.add(inCheckout(path));
      }
    } else if (node.type === "NewExpression" && node.callee.name === "URL" &&
               node.arguments[0]?.type === "StringLiteral" &&
               node.arguments[1]?.object?.type === "MetaProperty" &&
               node.arguments[1]?.property?.name === "url") {
      const url = new URL(node.arguments[0].value, pathToFileURL(file));
      if (url.protocol === "file:") {
        const path = fileURLToPath(url);
        // Relative URL fixtures are not necessarily imported as modules.
        if (!existsSync(path) || statSync(path).isFile()) files.add(inCheckout(path));
      }
    }
    for (const value of Object.values(node)) {
      if (Array.isArray(value)) value.forEach(walk);
      else if (value?.type) walk(value);
    }
  }
  walk(source);
  for (const [spec, commonJS] of imports) {
    if (isBuiltin(spec)) continue;
    if (!spec.startsWith("./") && !spec.startsWith("../")) {
      if (name.startsWith("tools/code-render/")) {
        // The renderer runtime profile hashes the installed packages.
        continue;
      }
      throw new Error("Declare inputs for this Node package");
    }
    const next = commonJS
      ? createRequire(file).resolve(spec)
      : fileURLToPath(new URL(spec, pathToFileURL(file)));
    visit(next);
  }
}

visit(resolve(entry));
console.log(JSON.stringify([...files].sort()));
