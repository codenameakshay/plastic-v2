import { parse } from "../../tools/code-render/node_modules/@babel/parser/lib/index.js";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

export function slug(value) {
  return value.toLowerCase().replace(/×/g, "x").replace(/…/g, "").replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
}

export const short = (value) => [...value.replace(/\s+/g, " ").trim()].slice(0, 160).join("");
export const evidence = (kind, ref, quote) => ({ kind, ref, quote: short(quote) });
export const read = (file) => readFileSync(file, "utf8");
export const entries = (path) => readdirSync(path, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name));

export function location(kind, ref, text, index, quote) {
  if (index < 0 || !short(quote) || !short(text.slice(index, index + 4096)).startsWith(short(quote)))
    throw new Error("Evidence quote does not start at its offset: " + ref + ":" + index);
  return evidence(kind, ref + ":" + Buffer.byteLength(text.slice(0, index)), quote);
}

export function literalLocation(kind, ref, text, node) {
  const raw = text.slice(node.start, node.end);
  if (node.type === "StringLiteral" && raw.slice(1, -1) === node.value && node.value.trim())
    return location(kind, ref, text, node.start + 1, node.value);
  return location(kind, ref, text, node.start, raw);
}

export function obligation(id, area, title, owner, refs, { status = "open", notes = "", verifiers = [] } = {}) {
  return { id, area, title: short(title), reference_evidence: refs, plastic_owner: owner, verifiers, status, notes };
}

export function add(rows, item) {
  const existing = rows.get(item.id);
  if (!existing) rows.set(item.id, item);
  else {
    if (existing.title !== item.title || existing.status !== item.status)
      throw new Error("Conflicting obligations: " + item.id);
    for (const ref of item.reference_evidence)
      if (!existing.reference_evidence.some((e) => e.ref === ref.ref && e.quote === ref.quote))
        existing.reference_evidence.push(ref);
  }
}

export function save(output, filename, rows) {
  const file = join(output, filename);
  mkdirSync(dirname(file), { recursive: true });
  const items = [...rows.values()].sort((a, b) => a.id.localeCompare(b.id, "en"));
  writeFileSync(file, JSON.stringify(items, null, 2) + "\n");
  console.log(filename + ": " + items.length);
}

export function ast(text, plugins = []) {
  return parse(text, { sourceType: "unambiguous", plugins });
}

export function walk(node, visit, parents = []) {
  if (!node || typeof node.type !== "string") return;
  visit(node, parents);
  parents.push(node);
  for (const [key, child] of Object.entries(node)) {
    if (key === "loc" || key.endsWith("Comments") || key === "extra" || key === "tokens") continue;
    if (Array.isArray(child)) {
      for (const item of child) walk(item, visit, parents);
    } else {
      walk(child, visit, parents);
    }
  }
  parents.pop();
}
