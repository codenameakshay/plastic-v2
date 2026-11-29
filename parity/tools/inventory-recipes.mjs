import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { BUNDLE_EXT } from "../../tools/format-ids.mjs";
import { add, entries, location, obligation, read, save, slug } from "./inventory-lib.mjs";

const [resources, accounts, output] = process.argv.slice(2);
if (!output) throw new Error("Usage: node inventory-recipes.mjs RESOURCES ACCOUNTS_DIR OUTPUT_DIR");
const rows = new Map();
for (const account of entries(accounts).filter((entry) => entry.isDirectory())) {
  for (const project of entries(join(accounts, account.name)).filter((entry) => entry.isDirectory() && entry.name.endsWith(BUNDLE_EXT))) {
    const folder = join(accounts, account.name, project.name, "recipe");
    const manifest = join(folder, "recipe.json");
    if (!existsSync(manifest)) continue;
    const text = read(manifest);
    const name = JSON.parse(text).name;
    if (typeof name !== "string" || !slug(name)) throw new Error("Local recipe is missing a name");
    const index = text.indexOf(JSON.stringify(name));
    const digest = createHash("sha256").update(text).digest("hex");
    const ref = "library:recipe/recipe.json@sha256=" + digest;
    add(rows, obligation("recipe." + slug(name), "recipe", name, "skills/plastic",
      [location("doc", ref, text, index + 1, name)], { notes: "Installed project recipe. No matching reusable Plastic workflow verifier." }));
  }
}

for (const [ref, prefix] of [
  ["cli/techniques/color-grading.md", "grade"],
  ["cli/techniques/3d-scene-templates.md", "scene"],
]) {
  const text = read(join(resources, ref));
  const section = text.indexOf("## Recipes");
  const end = text.indexOf("\n## ", section + 1);
  const records = prefix === "scene" ? [...text.matchAll(/^## (.+)$/gm)]
    : [...text.matchAll(/^\|\s*([A-Za-z][^|]*?)\s*\|/gm)]
      .filter((m) => m.index > section && m.index < end && m[1] !== "Request");
  if (!records.length) throw new Error("No documented examples in " + ref);
  for (const match of records) {
    const title = match[1].trim();
    add(rows, obligation("recipe." + prefix + "." + slug(title), "recipe", title,
      "plastic docs " + (prefix === "scene" ? "3d-scene-templates" : "color-grading"),
      [location("doc", ref, text, match.index + match[0].indexOf(title), title)],
      { notes: "Documented local technique example, not a fetched project recipe. No matching end-to-end verifier." }));
  }
}

save(output, "recipes.json", rows);
