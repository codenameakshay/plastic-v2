import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";

const guide = new URL("../../skills/plastic/techniques/3d-scene-templates.md", import.meta.url);
const scenes = new Map([
  ["studio-product", "Studio product"],
  ["outdoor-golden-hour", "Outdoor golden hour"],
  ["interior", "Interior"],
  ["night-city", "Night city"],
  ["space", "Space"],
]);

export function sceneSnippet(doc, heading) {
  const section = doc.split(`\n## ${heading}\n`)[1]?.split("\n## ")[0];
  const source = section?.match(/```tsx[^\n]*\n([\s\S]*?)\n```/)?.[1];
  if (!source) throw new Error(`Missing runnable scene: ${heading}`);
  return source;
}

export async function sceneTemplate(name) {
  const heading = scenes.get(name);
  if (!heading) throw new Error(`Choose a scene: ${[...scenes.keys()].join(", ")}`);
  return sceneSnippet(await readFile(guide, "utf8"), heading);
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  try {
    process.stdout.write(await sceneTemplate(process.argv[2]) + "\n");
  } catch (error) {
    process.stderr.write(error.message + "\n");
    process.exitCode = 1;
  }
}
